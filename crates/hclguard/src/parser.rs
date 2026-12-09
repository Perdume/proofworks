//! Parser for the HCL native syntax with the acceptance set of
//! `hclsyntax.ParseConfig` (hashicorp/hcl v2.25.0).
//!
//! Recursive descent mirroring the reference grammar: the same newline
//! sensitivity stack, the same operator table, the same template
//! post-processing (strip markers, flush heredocs, literal melding). A
//! document is accepted exactly when the reference reports no error; the
//! first error stops parsing here, since every reference error makes the
//! file invalid for Terraform.

use crate::ast::*;
use crate::lexer::{Token, TokenType as T, lex};
use crate::nfc::nfc;
use crate::num::BigFloat;
use crate::unicode::{decode_last, decode_strict, is_control_space, is_go_space, joins_grapheme};
use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;

/// The first error the reference parser would report (summary text follows
/// hashicorp/hcl's diagnostic summaries).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// Byte range of the offending token.
    pub span: Span,
    /// Diagnostic summary.
    pub summary: &'static str,
}

type PResult<T> = Result<T, ParseError>;

/// Deepest recursion the parser enters: expressions nested in expressions,
/// blocks in blocks, template directives in directives.
pub const MAX_NESTING: usize = 128;

/// Tallest expression tree the parser builds. Operator and traversal chains
/// (`a + b + c`, `x[0][1]`) grow the tree without recursing in the parser,
/// so their height is checked separately.
pub const MAX_HEIGHT: u32 = 512;

/// Summary of the error past [`MAX_NESTING`] or [`MAX_HEIGHT`]. hashicorp/hcl
/// has no such limit (Go stacks grow), so this is the one place where
/// hclguard rejects a file Terraform may accept; the limits are far above
/// anything written by hand, and they keep every tree walk (parse,
/// evaluation, canonical dump, drop) within a small, fixed stack.
pub const NESTING_LIMIT: &str = "Nesting limit exceeded (hclguard)";

impl ParseError {
    /// True when the error is hclguard's nesting limit, not a syntax error.
    pub fn is_limit(&self) -> bool {
        self.summary == NESTING_LIMIT
    }
}

fn err<X>(tok: &Token, summary: &'static str) -> PResult<X> {
    Err(ParseError {
        span: (tok.start, tok.end),
        summary,
    })
}

/// Parse a configuration file.
pub fn parse(src: &[u8]) -> PResult<Body> {
    let toks = lex(src);
    if let Some(bad) = toks.iter().find(|t| t.ty.is_always_invalid()) {
        let summary = match bad.ty {
            T::BitwiseAnd | T::BitwiseOr | T::BitwiseXor | T::BitwiseNot => "Unsupported operator",
            T::BadUtf8 => "Invalid character encoding",
            T::QuotedNewline => "Invalid multi-line string",
            _ => "Invalid character",
        };
        return err(bad, summary);
    }
    let mut p = Parser {
        src,
        toks,
        pos: 0,
        nl: vec![true],
        depth: 0,
    };
    p.parse_body(T::Eof)
}

struct Parser<'a> {
    src: &'a [u8],
    toks: Vec<Token>,
    pos: usize,
    nl: Vec<bool>,
    depth: usize,
}

/// One element of a template before the template parser runs.
enum Part {
    Lit(Vec<u8>, Span),
    Interp(Expr),
    If(Expr, Span),
    For(Name, Name, Expr, Span),
    EndCtrl(Ctrl, Span),
    End(Span),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctrl {
    EndIf,
    Else,
    EndFor,
}

impl<'a> Parser<'a> {
    fn bytes(&self, t: &Token) -> &'a [u8] {
        &self.src[t.start..t.end]
    }

    fn including_newlines(&self) -> bool {
        *self.nl.last().unwrap()
    }

    fn next_token(&self) -> (Token, usize) {
        let inc = self.including_newlines();
        let mut i = self.pos;
        while i < self.toks.len() {
            let t = self.toks[i];
            match t.ty {
                T::Comment => {
                    if inc && self.src[t.end - 1] == b'\n' {
                        return (
                            Token {
                                ty: T::Newline,
                                start: t.start,
                                end: t.end,
                            },
                            i + 1,
                        );
                    }
                    i += 1;
                    continue;
                }
                T::Newline if !inc => {
                    i += 1;
                    continue;
                }
                _ => return (t, i + 1),
            }
        }
        (*self.toks.last().unwrap(), self.toks.len())
    }

    fn peek(&self) -> Token {
        self.next_token().0
    }

    fn read(&mut self) -> Token {
        let (t, n) = self.next_token();
        self.pos = n;
        t
    }

    fn enter(&mut self) -> PResult<()> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return err(&self.peek(), NESTING_LIMIT);
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn check_height(&self, e: &Expr) -> PResult<()> {
        if e.height > MAX_HEIGHT {
            return err(&self.peek(), NESTING_LIMIT);
        }
        Ok(())
    }

    fn is_kw(&self, t: &Token, kw: &[u8]) -> bool {
        t.ty == T::Ident && self.bytes(t) == kw
    }

    fn ident_string(&self, t: &Token) -> Name {
        // identifiers may contain the malformed UTF-8 the Ragel classes admit
        self.bytes(t).to_vec()
    }

    // ------------------------------------------------------------------ body

    fn parse_body(&mut self, end: T) -> PResult<Body> {
        let mut body = Body {
            attributes: Vec::new(),
            blocks: Vec::new(),
        };
        let mut names: BTreeSet<&'a [u8]> = BTreeSet::new();
        loop {
            let next = self.peek();
            if next.ty == end {
                self.read();
                return Ok(body);
            }
            match next.ty {
                T::Newline => {
                    self.read();
                }
                T::Ident => {
                    let ident = self.read();
                    let after = self.peek();
                    match after.ty {
                        T::Equal => {
                            let attr = self.finish_attribute(ident, false)?;
                            if !names.insert(self.bytes(&ident)) {
                                return err(&ident, "Attribute redefined");
                            }
                            body.attributes.push(attr);
                        }
                        T::OQuote | T::OBrace | T::Ident => {
                            let blk = self.finish_block(ident)?;
                            body.blocks.push(blk);
                        }
                        _ => return err(&ident, "Argument or block definition required"),
                    }
                }
                _ => {
                    let bad = self.read();
                    return match bad.ty {
                        T::OQuote => err(&bad, "Invalid argument name"),
                        T::Eof if end == T::CBrace => err(&bad, "Unclosed configuration block"),
                        T::Eof => err(&bad, "Unclosed configuration body"),
                        _ => err(&bad, "Argument or block definition required"),
                    };
                }
            }
        }
    }

    fn finish_attribute(&mut self, ident: Token, single_line: bool) -> PResult<Attribute> {
        self.read(); // '='
        let expr = self.parse_expression()?;
        if !single_line {
            let end = self.peek();
            if end.ty != T::Newline && end.ty != T::Eof {
                return err(
                    &end,
                    if end.ty == T::Comma {
                        "Unexpected comma after argument"
                    } else {
                        "Missing newline after argument"
                    },
                );
            }
            self.read();
        }
        Ok(Attribute {
            name: self.ident_string(&ident),
            name_span: (ident.start, ident.end),
            expr,
        })
    }

    #[inline(never)]
    fn finish_block(&mut self, ident: Token) -> PResult<Block> {
        let mut labels = Vec::new();
        loop {
            let tok = self.peek();
            match tok.ty {
                T::OBrace => {
                    self.read();
                    break;
                }
                T::OQuote => {
                    let (s, span) = self.parse_quoted_string_literal()?;
                    labels.push((s, span));
                }
                T::Ident => {
                    let t = self.read();
                    labels.push((self.bytes(&t).to_vec(), (t.start, t.end)));
                }
                _ => return err(&tok, "Invalid block definition"),
            }
        }
        let body = match self.peek().ty {
            T::Newline | T::Eof | T::CBrace => {
                self.enter()?;
                let b = self.parse_body(T::CBrace)?;
                self.leave();
                b
            }
            _ => {
                let b = self.parse_single_attr_body()?;
                let next = self.peek();
                match next.ty {
                    T::CBrace => {
                        self.read();
                    }
                    T::Eof => return err(&next, "Unclosed configuration block"),
                    _ => return err(&next, "Invalid single-argument block definition"),
                }
                b
            }
        };
        let eol = self.peek();
        if eol.ty == T::Newline || eol.ty == T::Eof {
            self.read();
        } else {
            return err(&eol, "Missing newline after block definition");
        }
        Ok(Block {
            ty: self.ident_string(&ident),
            ty_span: (ident.start, ident.end),
            labels,
            body,
        })
    }

    fn parse_single_attr_body(&mut self) -> PResult<Body> {
        let ident = self.read();
        if ident.ty != T::Ident {
            return err(&ident, "Argument or block definition required");
        }
        let next = self.peek();
        match next.ty {
            T::Equal => {
                let attr = self.finish_attribute(ident, true)?;
                Ok(Body {
                    attributes: vec![attr],
                    blocks: Vec::new(),
                })
            }
            T::OQuote | T::OBrace | T::Ident => err(&next, "Argument definition required"),
            _ => err(&ident, "Argument or block definition required"),
        }
    }

    fn parse_quoted_string_literal(&mut self) -> PResult<(Vec<u8>, Span)> {
        let open = self.read();
        let mut out = Vec::new();
        loop {
            let tok = self.read();
            match tok.ty {
                T::CQuote => return Ok((out, (open.start, tok.end))),
                T::QuotedLit => {
                    out.extend_from_slice(&decode_string_lit(self.bytes(&tok), true, &tok)?)
                }
                T::TemplateControl | T::TemplateInterp => {
                    return err(&tok, "Invalid string literal");
                }
                T::Eof => return err(&tok, "Unterminated string literal"),
                _ => return err(&tok, "Invalid string literal"),
            }
        }
    }

    // ----------------------------------------------------------- expressions

    fn parse_expression(&mut self) -> PResult<Expr> {
        self.enter()?;
        let e = self.parse_conditional()?;
        self.check_height(&e)?;
        self.leave();
        Ok(e)
    }

    fn parse_conditional(&mut self) -> PResult<Expr> {
        let cond = self.parse_binary(0)?;
        if self.peek().ty != T::Question {
            return Ok(cond);
        }
        self.read();
        let t = self.parse_expression()?;
        let colon = self.peek();
        if colon.ty != T::Colon {
            return err(&colon, "Missing false expression in conditional");
        }
        self.read();
        let f = self.parse_expression()?;
        let span = (cond.span.0, f.span.1);
        Ok(Expr::new(
            ExprKind::Conditional(Box::new(cond), Box::new(t), Box::new(f)),
            span,
        ))
    }

    /// Binary operator and its precedence level (hclsyntax `binaryOps`,
    /// 0 binds loosest).
    fn binary_op(ty: T) -> Option<(usize, BinOp)> {
        use BinOp::*;
        Some(match ty {
            T::Or => (0, Or),
            T::And => (1, And),
            T::EqualOp => (2, Eq),
            T::NotEqual => (2, Ne),
            T::GreaterThan => (3, Gt),
            T::GreaterThanEq => (3, Ge),
            T::LessThan => (3, Lt),
            T::LessThanEq => (3, Le),
            T::Plus => (4, Add),
            T::Minus => (4, Sub),
            T::Star => (5, Mul),
            T::Slash => (5, Div),
            T::Percent => (5, Mod),
            _ => return None,
        })
    }

    /// Operators of level `min` and tighter. hclsyntax recurses once per
    /// precedence level (`parseBinaryOps`); precedence climbing reads the
    /// same tokens in the same order and builds the same left-associative
    /// tree with one frame per operand instead of seven.
    fn parse_binary(&mut self, min: usize) -> PResult<Expr> {
        let term = self.parse_term()?;
        let mut lhs = self.parse_traversals(term)?;
        while let Some((level, op)) = Self::binary_op(self.peek().ty) {
            if level < min {
                break;
            }
            self.check_height(&lhs)?;
            self.read();
            let rhs = self.parse_binary(level + 1)?;
            let span = (lhs.span.0, rhs.span.1);
            lhs = Expr::new(ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span);
        }
        Ok(lhs)
    }

    fn number(&self, tok: &Token) -> PResult<BigFloat> {
        match BigFloat::parse(self.bytes(tok), 512) {
            Some(n) => Ok(n),
            None => err(tok, "Invalid number literal"),
        }
    }

    fn push_step(ret: Expr, step: Traverser, end: usize) -> Expr {
        let span = (ret.span.0, end);
        match ret.kind {
            ExprKind::ScopeTraversal(mut t) => {
                t.push(step);
                Expr::new(ExprKind::ScopeTraversal(t), span)
            }
            ExprKind::RelativeTraversal(src, mut t) => {
                t.push(step);
                Expr::new(ExprKind::RelativeTraversal(src, t), span)
            }
            k => Expr::new(
                ExprKind::RelativeTraversal(Box::new(Expr::new(k, ret.span)), vec![step]),
                span,
            ),
        }
    }

    #[inline(never)]
    fn parse_traversals(&mut self, from: Expr) -> PResult<Expr> {
        let mut ret = from;
        loop {
            self.check_height(&ret)?;
            let next = self.peek();
            match next.ty {
                T::Dot => {
                    let dot = self.read();
                    let at = self.peek();
                    match at.ty {
                        T::Ident => {
                            let t = self.read();
                            ret =
                                Self::push_step(ret, Traverser::Attr(self.ident_string(&t)), t.end);
                        }
                        T::NumberLit => {
                            let t = self.read();
                            if self.bytes(&t).contains(&b'.') {
                                return err(&t, "Invalid legacy index syntax");
                            }
                            let n = self.number(&t)?;
                            ret = Self::push_step(ret, Traverser::Index(Lit::Number(n)), t.end);
                        }
                        T::Star => {
                            let star = self.read();
                            let mut trav = Vec::new();
                            let mut end = star.end;
                            while self.peek().ty == T::Dot {
                                self.read();
                                let nt = self.peek();
                                if nt.ty == T::NumberLit {
                                    let t = self.read();
                                    if self.bytes(&t).contains(&b'.') {
                                        return err(&t, "Invalid legacy index syntax");
                                    }
                                    trav.push(Traverser::Index(Lit::Number(self.number(&t)?)));
                                    end = t.end;
                                    continue;
                                }
                                if nt.ty != T::Ident {
                                    return err(
                                        &nt,
                                        if nt.ty == T::Star {
                                            "Nested splat expression not allowed"
                                        } else {
                                            "Invalid attribute name"
                                        },
                                    );
                                }
                                let t = self.read();
                                trav.push(Traverser::Attr(self.ident_string(&t)));
                                end = t.end;
                            }
                            let item = Expr::new(ExprKind::AnonSymbol, (dot.start, star.end));
                            let each = if trav.is_empty() {
                                item
                            } else {
                                Expr::new(
                                    ExprKind::RelativeTraversal(Box::new(item), trav),
                                    (dot.start, end),
                                )
                            };
                            let span = (ret.span.0, end);
                            ret = Expr::new(ExprKind::Splat(Box::new(ret), Box::new(each)), span);
                        }
                        _ => return err(&at, "Invalid attribute name"),
                    }
                }
                T::OBrack => {
                    let open = self.read();
                    if self.peek().ty == T::Star {
                        self.read();
                        let close = self.read();
                        if close.ty != T::CBrack {
                            return err(&close, "Missing close bracket on splat index");
                        }
                        let item = Expr::new(ExprKind::AnonSymbol, (open.start, close.end));
                        self.enter()?;
                        let each = self.parse_traversals(item)?;
                        self.leave();
                        let span = (ret.span.0, each.span.1);
                        ret = Expr::new(ExprKind::Splat(Box::new(ret), Box::new(each)), span);
                    } else {
                        self.nl.push(false);
                        let key = self.parse_expression()?;
                        let close = self.read();
                        if close.ty != T::CBrack {
                            return err(&close, "Missing close bracket on index");
                        }
                        self.nl.pop();
                        match key.kind {
                            ExprKind::Literal(l) => {
                                ret = Self::push_step(ret, Traverser::Index(l), close.end);
                            }
                            ExprKind::Template(ref parts)
                                if parts.len() == 1
                                    && matches!(parts[0].kind, ExprKind::Literal(_)) =>
                            {
                                let ExprKind::Literal(l) = &parts[0].kind else {
                                    unreachable!()
                                };
                                ret = Self::push_step(ret, Traverser::Index(l.clone()), close.end);
                            }
                            _ => {
                                let span = (ret.span.0, close.end);
                                ret =
                                    Expr::new(ExprKind::Index(Box::new(ret), Box::new(key)), span);
                            }
                        }
                    }
                }
                _ => return Ok(ret),
            }
        }
    }

    fn parse_term(&mut self) -> PResult<Expr> {
        let start = self.peek();
        match start.ty {
            T::OParen => {
                let open = self.read();
                self.nl.push(false);
                let e = self.parse_expression()?;
                let close = self.peek();
                if close.ty != T::CParen {
                    return err(&close, "Unbalanced parentheses");
                }
                let close = self.read();
                self.nl.pop();
                Ok(Expr::new(
                    ExprKind::Paren(Box::new(e)),
                    (open.start, close.end),
                ))
            }
            T::NumberLit => {
                let t = self.read();
                let n = self.number(&t)?;
                Ok(Expr::new(
                    ExprKind::Literal(Lit::Number(n)),
                    (t.start, t.end),
                ))
            }
            T::Ident => {
                let t = self.read();
                let nt = self.peek().ty;
                if nt == T::OParen || nt == T::DoubleColon {
                    return self.finish_call(t);
                }
                let span = (t.start, t.end);
                Ok(match self.bytes(&t) {
                    b"true" => Expr::new(ExprKind::Literal(Lit::Bool(true)), span),
                    b"false" => Expr::new(ExprKind::Literal(Lit::Bool(false)), span),
                    b"null" => Expr::new(ExprKind::Literal(Lit::Null), span),
                    _ => Expr::new(
                        ExprKind::ScopeTraversal(vec![Traverser::Root(self.ident_string(&t))]),
                        span,
                    ),
                })
            }
            T::OQuote | T::OHeredoc => {
                let open = self.read();
                let closer = if open.ty == T::OQuote {
                    T::CQuote
                } else {
                    T::CHeredoc
                };
                let flush = open.ty == T::OHeredoc && self.bytes(&open).starts_with(b"<<-");
                let (exprs, passthru, end) = self.parse_template_inner(closer, flush)?;
                let span = (open.start, end);
                if passthru {
                    let e = exprs.into_iter().next().unwrap();
                    return Ok(Expr::new(ExprKind::TemplateWrap(Box::new(e)), span));
                }
                Ok(Expr::new(ExprKind::Template(exprs), span))
            }
            T::Minus | T::Bang => {
                let t = self.read();
                self.enter()?;
                let operand = self.parse_term()?;
                let operand = self.parse_traversals(operand)?;
                self.leave();
                let span = (t.start, operand.span.1);
                let op = if t.ty == T::Minus {
                    UnOp::Neg
                } else {
                    UnOp::Not
                };
                Ok(Expr::new(ExprKind::Unary(op, Box::new(operand)), span))
            }
            T::OBrack => self.parse_tuple(),
            T::OBrace => self.parse_object(),
            T::Eof => err(&start, "Missing expression"),
            _ => err(&start, "Invalid expression"),
        }
    }

    #[inline(never)]
    fn finish_call(&mut self, name_tok: Token) -> PResult<Expr> {
        let mut name = self.ident_string(&name_tok);
        let mut open = self.read();
        while open.ty == T::DoubleColon {
            let nn = self.read();
            if nn.ty != T::Ident {
                return err(&nn, "Missing function name");
            }
            name.extend_from_slice(b"::");
            name.extend_from_slice(self.bytes(&nn));
            open = self.read();
        }
        if open.ty != T::OParen {
            return err(&open, "Missing open parenthesis");
        }
        let mut args = Vec::new();
        let mut expand_final = false;
        self.nl.push(false);
        let close;
        loop {
            if self.peek().ty == T::CParen {
                close = self.read();
                break;
            }
            args.push(self.parse_expression()?);
            let sep = self.read();
            if sep.ty == T::CParen {
                close = sep;
                break;
            }
            if sep.ty == T::Ellipsis {
                expand_final = true;
                if self.peek().ty != T::CParen {
                    return err(&sep, "Missing closing parenthesis");
                }
                close = self.read();
                break;
            }
            if sep.ty != T::Comma {
                return err(
                    &sep,
                    if sep.ty == T::Eof {
                        "Unterminated function call"
                    } else {
                        "Missing argument separator"
                    },
                );
            }
            if self.peek().ty == T::CParen {
                close = self.read();
                break;
            }
        }
        self.nl.pop();
        Ok(Expr::new(
            ExprKind::FunctionCall {
                name,
                args,
                expand_final,
            },
            (name_tok.start, close.end),
        ))
    }

    fn parse_tuple(&mut self) -> PResult<Expr> {
        let open = self.read();
        self.nl.push(false);
        let r = self.parse_tuple_inner(open);
        self.nl.pop();
        r
    }

    #[inline(never)]
    fn parse_tuple_inner(&mut self, open: Token) -> PResult<Expr> {
        if self.is_kw(&self.peek(), b"for") {
            return self.finish_for(open);
        }
        let mut items = Vec::new();
        loop {
            if self.peek().ty == T::CBrack {
                let close = self.read();
                return Ok(Expr::new(ExprKind::Tuple(items), (open.start, close.end)));
            }
            items.push(self.parse_expression()?);
            let next = self.peek();
            if next.ty == T::CBrack {
                let close = self.read();
                return Ok(Expr::new(ExprKind::Tuple(items), (open.start, close.end)));
            }
            if next.ty != T::Comma {
                return err(
                    &next,
                    if next.ty == T::Eof {
                        "Unterminated tuple constructor expression"
                    } else {
                        "Missing item separator"
                    },
                );
            }
            self.read();
        }
    }

    fn parse_object(&mut self) -> PResult<Expr> {
        let open = self.read();
        self.nl.push(false);
        let is_for = self.is_kw(&self.peek(), b"for");
        self.nl.pop();
        if is_for {
            return self.finish_for(open);
        }
        self.nl.push(true);
        let r = self.parse_object_inner(open);
        self.nl.pop();
        r
    }

    #[inline(never)]
    fn parse_object_inner(&mut self, open: Token) -> PResult<Expr> {
        let mut items = Vec::new();
        loop {
            let next = self.peek();
            if next.ty == T::Newline {
                self.read();
                continue;
            }
            if next.ty == T::CBrace {
                let close = self.read();
                return Ok(Expr::new(ExprKind::Object(items), (open.start, close.end)));
            }
            let force = next.ty == T::OParen;
            let key = self.parse_expression()?;
            let kspan = key.span;
            let key = Expr::new(
                ExprKind::ObjectKey {
                    wrapped: Box::new(key),
                    force_non_literal: force,
                },
                kspan,
            );
            let next = self.peek();
            if next.ty != T::Equal && next.ty != T::Colon {
                return err(
                    &next,
                    match next.ty {
                        T::Newline | T::Comma => "Missing attribute value",
                        T::Eof => "Unterminated object constructor expression",
                        _ => "Missing key/value separator",
                    },
                );
            }
            self.read();
            let value = self.parse_expression()?;
            items.push((key, value));
            let next = self.peek();
            if next.ty == T::CBrace {
                let close = self.read();
                return Ok(Expr::new(ExprKind::Object(items), (open.start, close.end)));
            }
            if next.ty != T::Comma && next.ty != T::Newline {
                return err(
                    &next,
                    if next.ty == T::Eof {
                        "Unterminated object constructor expression"
                    } else {
                        "Missing attribute separator"
                    },
                );
            }
            self.read();
        }
    }

    fn finish_for(&mut self, open: Token) -> PResult<Expr> {
        self.nl.push(false);
        let r = self.finish_for_inner(open);
        self.nl.pop();
        r
    }

    #[inline(never)]
    fn finish_for_inner(&mut self, open: Token) -> PResult<Expr> {
        self.read(); // 'for'
        let make_obj = open.ty == T::OBrace;
        let close_ty = if make_obj { T::CBrace } else { T::CBrack };
        let t = self.peek();
        if t.ty != T::Ident {
            return err(&t, "Invalid 'for' expression");
        }
        let first = self.read();
        let mut key_var = Name::new();
        let mut val_var = self.ident_string(&first);
        if self.peek().ty == T::Comma {
            self.read();
            let t = self.peek();
            if t.ty != T::Ident {
                return err(&t, "Invalid 'for' expression");
            }
            let second = self.read();
            key_var = val_var;
            val_var = self.ident_string(&second);
        }
        let t = self.peek();
        if !self.is_kw(&t, b"in") {
            return err(&t, "Invalid 'for' expression");
        }
        self.read();
        let coll = self.parse_expression()?;
        let t = self.peek();
        if t.ty != T::Colon {
            return err(&t, "Invalid 'for' expression");
        }
        self.read();
        let mut val = self.parse_expression()?;
        let mut key = None;
        if self.peek().ty == T::FatArrow {
            self.read();
            key = Some(Box::new(val));
            val = self.parse_expression()?;
        }
        let mut group = None;
        if self.peek().ty == T::Ellipsis {
            group = Some(self.read());
        }
        let mut cond = None;
        if self.is_kw(&self.peek(), b"if") {
            self.read();
            cond = Some(Box::new(self.parse_expression()?));
        }
        let close = self.peek();
        if close.ty != close_ty {
            return err(&close, "Invalid 'for' expression");
        }
        let close = self.read();
        if !make_obj {
            if let Some(k) = &key {
                return Err(ParseError {
                    span: k.span,
                    summary: "Invalid 'for' expression",
                });
            }
            if let Some(g) = &group {
                return err(g, "Invalid 'for' expression");
            }
        } else if key.is_none() {
            return Err(ParseError {
                span: val.span,
                summary: "Invalid 'for' expression",
            });
        }
        Ok(Expr::new(
            ExprKind::For {
                key_var,
                val_var,
                coll: Box::new(coll),
                key,
                val: Box::new(val),
                cond,
                group: group.is_some(),
            },
            (open.start, close.end),
        ))
    }

    // ------------------------------------------------------------- templates

    /// Returns (expressions, passthrough, end offset).
    #[inline(never)]
    fn parse_template_inner(&mut self, end: T, flush: bool) -> PResult<(Vec<Expr>, bool, usize)> {
        let mut parts = self.parse_template_parts(end)?;
        if flush {
            flush_heredoc(&mut parts);
        }
        // meld consecutive literals
        let mut melded: Vec<Part> = Vec::with_capacity(parts.len());
        for p in parts {
            if let (Part::Lit(v, sp), Some(Part::Lit(pv, psp))) = (&p, melded.last_mut()) {
                pv.extend_from_slice(v);
                psp.1 = sp.1;
                continue;
            }
            melded.push(p);
        }
        let end_off = match melded.last() {
            Some(Part::End(sp)) => sp.1,
            _ => 0,
        };
        let passthru = melded.len() == 2 && matches!(melded[0], Part::Interp(_));
        let mut tp = TemplateParser {
            parts: melded.into_iter().map(Some).collect(),
            pos: 0,
            depth: 0,
        };
        let exprs = tp.parse_root()?;
        Ok((exprs, passthru, end_off))
    }

    fn parse_template_parts(&mut self, end: T) -> PResult<Vec<Part>> {
        let mut parts: Vec<Part> = Vec::new();
        let start = self.peek();
        let mut ltrim_next = false;
        let mut next_can_trim_prev = false;
        loop {
            let next = self.read();
            if next.ty == end {
                if parts.is_empty() {
                    parts.push(Part::Lit(Vec::new(), (start.start, start.start)));
                }
                parts.push(Part::End((next.start, next.end)));
                return Ok(parts);
            }
            let ltrim = ltrim_next;
            ltrim_next = false;
            let can_trim_prev = next_can_trim_prev;
            next_can_trim_prev = false;
            match next.ty {
                T::StringLit | T::QuotedLit => {
                    let mut s =
                        decode_string_lit(self.bytes(&next), next.ty == T::QuotedLit, &next)?;
                    if ltrim {
                        let n = space_prefix_len(&s);
                        s.drain(..n);
                    }
                    parts.push(Part::Lit(s, (next.start, next.end)));
                    next_can_trim_prev = true;
                }
                T::TemplateInterp | T::TemplateControl => {
                    let b = self.bytes(&next);
                    if can_trim_prev && b.len() == 3 && b[2] == b'~' {
                        if let Some(Part::Lit(v, _)) = parts.last_mut() {
                            let n = space_suffix_len(v);
                            v.truncate(v.len() - n);
                        }
                    }
                    self.nl.push(false);
                    if next.ty == T::TemplateInterp {
                        let e = self.parse_expression()?;
                        let close = self.peek();
                        if close.ty != T::TemplateSeqEnd {
                            return err(
                                &close,
                                match close.ty {
                                    T::Eof => "Unclosed template interpolation sequence",
                                    T::CQuote | T::OQuote if end == T::CQuote => {
                                        "Unclosed template interpolation sequence"
                                    }
                                    _ => "Extra characters after interpolation expression",
                                },
                            );
                        }
                        self.read();
                        if self.bytes(&close) == b"~}" {
                            ltrim_next = true;
                        }
                        parts.push(Part::Interp(e));
                    } else {
                        let kw = self.peek();
                        if kw.ty != T::Ident {
                            return err(&kw, "Invalid template directive");
                        }
                        self.read();
                        let kwb = self.bytes(&kw);
                        let sp = (next.start, kw.end);
                        match kwb {
                            b"if" => {
                                let c = self.parse_expression()?;
                                parts.push(Part::If(c, sp));
                            }
                            b"else" => parts.push(Part::EndCtrl(Ctrl::Else, sp)),
                            b"endif" => parts.push(Part::EndCtrl(Ctrl::EndIf, sp)),
                            b"endfor" => parts.push(Part::EndCtrl(Ctrl::EndFor, sp)),
                            b"for" => {
                                let t = self.peek();
                                if t.ty != T::Ident {
                                    return err(&t, "Invalid 'for' directive");
                                }
                                let first = self.read();
                                let mut key_var = Name::new();
                                let mut val_var = self.ident_string(&first);
                                if self.peek().ty == T::Comma {
                                    self.read();
                                    let t = self.peek();
                                    if t.ty != T::Ident {
                                        return err(&t, "Invalid 'for' directive");
                                    }
                                    let second = self.read();
                                    key_var = val_var;
                                    val_var = self.ident_string(&second);
                                }
                                let t = self.peek();
                                if !self.is_kw(&t, b"in") {
                                    return err(&t, "Invalid 'for' directive");
                                }
                                self.read();
                                let coll = self.parse_expression()?;
                                parts.push(Part::For(key_var, val_var, coll, sp));
                            }
                            _ => return err(&kw, "Invalid template control keyword"),
                        }
                        let close = self.peek();
                        if close.ty != T::TemplateSeqEnd {
                            return err(&close, "Extra characters in template directive");
                        }
                        self.read();
                        if self.bytes(&close) == b"~}" {
                            ltrim_next = true;
                        }
                    }
                    self.nl.pop();
                }
                _ => return err(&next, "Unterminated template string"),
            }
        }
    }
}

struct TemplateParser {
    parts: Vec<Option<Part>>,
    pos: usize,
    depth: usize,
}

fn lit_expr(v: Vec<u8>, span: Span) -> Expr {
    Expr::new(ExprKind::Literal(Lit::String(nfc(&v))), span)
}

fn empty_lit(at: usize) -> Expr {
    Expr::new(ExprKind::Literal(Lit::String(Vec::new())), (at, at))
}

impl TemplateParser {
    fn peek_is_end(&self) -> bool {
        matches!(self.parts[self.pos], Some(Part::End(_)))
    }

    fn take(&mut self) -> Part {
        let p = self.parts[self.pos].take().unwrap();
        self.pos += 1;
        p
    }

    fn enter(&mut self, sp: Span) -> PResult<()> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return Err(ParseError {
                span: sp,
                summary: NESTING_LIMIT,
            });
        }
        Ok(())
    }

    fn parse_root(&mut self) -> PResult<Vec<Expr>> {
        let mut out = Vec::new();
        while !self.peek_is_end() {
            out.push(self.parse_expr()?);
        }
        Ok(out)
    }

    fn parse_expr(&mut self) -> PResult<Expr> {
        match self.take() {
            Part::Lit(v, sp) => Ok(lit_expr(v, sp)),
            Part::Interp(e) => Ok(e),
            Part::If(c, sp) => {
                self.enter(sp)?;
                let e = self.parse_if(c, sp)?;
                self.depth -= 1;
                Ok(e)
            }
            Part::For(k, v, coll, sp) => {
                self.enter(sp)?;
                let e = self.parse_for(k, v, coll, sp)?;
                self.depth -= 1;
                Ok(e)
            }
            Part::EndCtrl(_, sp) => Err(ParseError {
                span: sp,
                summary: "Unexpected template directive",
            }),
            Part::End(sp) => Err(ParseError {
                span: sp,
                summary: "Unexpected end of template",
            }),
        }
    }

    #[inline(never)]
    fn parse_if(&mut self, cond: Expr, sp: Span) -> PResult<Expr> {
        let mut if_exprs = Vec::new();
        let mut else_exprs = Vec::new();
        let mut in_else = false;
        let end_at;
        loop {
            match &self.parts[self.pos] {
                Some(Part::End(esp)) => {
                    return Err(ParseError {
                        span: *esp,
                        summary: "Unexpected end of template",
                    });
                }
                Some(Part::EndCtrl(c, csp)) => {
                    let (c, csp) = (*c, *csp);
                    self.pos += 1;
                    match c {
                        Ctrl::Else if !in_else => {
                            in_else = true;
                            continue;
                        }
                        Ctrl::EndIf => {
                            end_at = csp.0;
                            break;
                        }
                        _ => {
                            return Err(ParseError {
                                span: csp,
                                summary: "Unexpected template directive",
                            });
                        }
                    }
                }
                _ => {
                    let e = self.parse_expr()?;
                    if in_else {
                        else_exprs.push(e)
                    } else {
                        if_exprs.push(e)
                    }
                }
            }
        }
        if if_exprs.is_empty() {
            if_exprs.push(empty_lit(sp.1));
        }
        if else_exprs.is_empty() {
            else_exprs.push(empty_lit(end_at));
        }
        let t = Expr::new(ExprKind::Template(if_exprs), sp);
        let f = Expr::new(ExprKind::Template(else_exprs), sp);
        Ok(Expr::new(
            ExprKind::Conditional(Box::new(cond), Box::new(t), Box::new(f)),
            (sp.0, end_at),
        ))
    }

    #[inline(never)]
    fn parse_for(&mut self, key_var: Name, val_var: Name, coll: Expr, sp: Span) -> PResult<Expr> {
        let mut content = Vec::new();
        let end_at;
        loop {
            match &self.parts[self.pos] {
                Some(Part::End(esp)) => {
                    return Err(ParseError {
                        span: *esp,
                        summary: "Unexpected end of template",
                    });
                }
                Some(Part::EndCtrl(c, csp)) => {
                    let (c, csp) = (*c, *csp);
                    self.pos += 1;
                    if c == Ctrl::EndFor {
                        end_at = csp.1;
                        break;
                    }
                    return Err(ParseError {
                        span: csp,
                        summary: "Unexpected template directive",
                    });
                }
                _ => content.push(self.parse_expr()?),
            }
        }
        if content.is_empty() {
            content.push(empty_lit(sp.1));
        }
        let val = Expr::new(ExprKind::Template(content), sp);
        let f = Expr::new(
            ExprKind::For {
                key_var,
                val_var,
                coll: Box::new(coll),
                key: None,
                val: Box::new(val),
                cond: None,
                group: false,
            },
            (sp.0, end_at),
        );
        Ok(Expr::new(
            ExprKind::TemplateJoin(Box::new(f)),
            (sp.0, end_at),
        ))
    }
}

/// Bytes of the `unicode.IsSpace` prefix (Go `strings.TrimLeftFunc`).
pub(crate) fn space_prefix_len(s: &[u8]) -> usize {
    let mut i = 0;
    while let Some((cp, n)) = decode_strict(s, i) {
        if !is_go_space(cp) {
            break;
        }
        i += n;
    }
    i
}

/// Bytes of the `unicode.IsSpace` suffix (Go `strings.TrimRightFunc`).
pub(crate) fn space_suffix_len(s: &[u8]) -> usize {
    let mut end = s.len();
    while let Some((cp, n)) = decode_last(&s[..end]) {
        if !is_go_space(cp) {
            break;
        }
        end -= n;
    }
    s.len() - end
}

/// `flushHeredocTemplateParts`: remove the common leading whitespace,
/// counted in grapheme clusters, from every line of a `<<-` heredoc.
fn flush_heredoc(parts: &mut [Part]) {
    let mut min_spaces = usize::MAX;
    let mut newline = true;
    let mut adjust: Vec<usize> = Vec::new();
    for (idx, part) in parts.iter().enumerate() {
        if newline {
            newline = false;
            let mut spaces = 0;
            match part {
                Part::Lit(v, _) => {
                    let pre = space_prefix_len(v);
                    if pre == v.len() && v.ends_with(b"\n") {
                        spaces = usize::MAX;
                    } else {
                        spaces = grapheme_count_spaces(&v[..pre]);
                        adjust.push(idx);
                    }
                }
                Part::End(_) => break,
                _ => {}
            }
            if spaces < min_spaces {
                min_spaces = spaces;
            }
        }
        if let Part::Lit(v, _) = part {
            if v.ends_with(b"\n") {
                newline = true;
            }
        }
    }
    for idx in adjust {
        if let Part::Lit(v, _) = &mut parts[idx] {
            let mut cut = 0;
            for _ in 0..min_spaces {
                let adv = grapheme_advance(&v[cut..]);
                if adv == 0 {
                    break;
                }
                cut += adv;
            }
            v.drain(..cut);
        }
    }
}

/// Grapheme clusters in a run of whitespace (only CR LF pairs join).
fn grapheme_count_spaces(s: &[u8]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\r' && s.get(i + 1) == Some(&b'\n') {
            i += 2;
        } else {
            i += decode_strict(s, i).map(|(_, l)| l).unwrap_or(1);
        }
        n += 1;
    }
    n
}

/// Length of the first grapheme cluster of `s` when it starts with
/// whitespace (go-textseg v15 rules restricted to that case).
fn grapheme_advance(s: &[u8]) -> usize {
    let Some((cp, n)) = decode_strict(s, 0) else {
        return if s.is_empty() { 0 } else { 1 };
    };
    if cp == '\r' as u32 && s.get(1) == Some(&b'\n') {
        return 2;
    }
    if is_control_space(cp) || cp == '\n' as u32 {
        return n;
    }
    let mut i = n;
    while let Some((c, l)) = decode_strict(s, i) {
        if !joins_grapheme(c) {
            break;
        }
        i += l;
    }
    i
}

/// `ParseStringLiteralToken`: decode escapes of a quoted literal token, or the
/// `$${` / `%%{` escapes of a heredoc literal token.
fn decode_string_lit(b: &[u8], quoted: bool, tok: &Token) -> PResult<Vec<u8>> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if quoted && c == b'\\' {
            let Some(&sel) = b.get(i + 1) else {
                return err(tok, "Invalid escape sequence");
            };
            match sel {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'"' => out.push(b'"'),
                b'\\' => out.push(b'\\'),
                b'u' | b'U' => {
                    let max = if sel == b'u' { 4 } else { 8 };
                    let mut j = i + 2;
                    while j < b.len() && j - (i + 2) < max && b[j].is_ascii_hexdigit() {
                        j += 1;
                    }
                    if j - (i + 2) != max {
                        return err(tok, "Invalid escape sequence");
                    }
                    let mut v: u32 = 0;
                    for &h in &b[i + 2..j] {
                        v = (v << 4) | (h as char).to_digit(16).unwrap();
                    }
                    let Some(ch) = char::from_u32(v) else {
                        return err(tok, "Invalid escape sequence");
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    i = j;
                    continue;
                }
                _ => return err(tok, "Invalid escape sequence"),
            }
            i += 2;
            continue;
        }
        if (c == b'$' || c == b'%') && b.get(i + 1) == Some(&c) && b.get(i + 2) == Some(&b'{') {
            out.push(c);
            out.push(b'{');
            i += 3;
            continue;
        }
        out.push(c);
        i += 1;
    }
    Ok(out)
}
