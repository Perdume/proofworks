//! Canonical text encodings shared with the hashicorp/hcl oracle
//! (`research/hclguard/oracle/oracle.go.txt`). Byte-identical output on both
//! sides is what the differential gates compare.
//!
//! Each document produces one line of three tab-separated fields:
//!
//! * `LEX`   – `<token type>@<start>-<end>` for every token;
//! * `PARSE` – `R` (rejected) or `A` + an s-expression of the syntax tree;
//! * `EVAL`  – `E` (error) or the JSON-like encoding of every attribute value.
//!
//! A field is `U` when the document holds a number whose exact decimal
//! expansion exceeds the rendering budget (the Go oracle needs seconds for
//! these; callers skip the comparison).

use crate::ast::*;
use crate::eval::{self, Value};
use crate::lexer::lex;
use crate::num::BigFloat;
use crate::parser::parse;
use alloc::string::String;
use core::fmt::Write;

/// Largest binary exponent rendered exactly (`1e19000` is still fine).
pub const MAX_RENDER_BITS: u64 = 1 << 16;

/// Rendering budget exceeded.
#[derive(Debug)]
pub struct TooBig;

/// The LEX field: `<type>@<start>-<end>` for every token, space separated.
pub fn lex_field(src: &[u8]) -> String {
    let mut s = String::new();
    for (i, t) in lex(src).iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        let _ = write!(s, "{}@{}-{}", t.ty.code(), t.start, t.end);
    }
    s
}

/// `encStr`: quoted, `"`/`\` escaped, bytes outside 0x20..0x7e as `\xHH`.
pub fn enc_str(b: &mut String, s: &[u8]) {
    b.push('"');
    for &c in s {
        match c {
            b'"' | b'\\' => {
                b.push('\\');
                b.push(c as char);
            }
            c if !(0x20..0x7f).contains(&c) => {
                let _ = write!(b, "\\x{:02x}", c);
            }
            c => b.push(c as char),
        }
    }
    b.push('"');
}

/// `encNum`: `#` + `Text('f', -1)`.
pub fn enc_num(b: &mut String, f: &BigFloat) -> Result<(), TooBig> {
    let t = f.text_f_shortest(MAX_RENDER_BITS).ok_or(TooBig)?;
    b.push('#');
    b.push_str(core::str::from_utf8(&t).unwrap_or("?"));
    Ok(())
}

fn enc_lit(b: &mut String, l: &Lit) -> Result<(), TooBig> {
    match l {
        Lit::Null => b.push('N'),
        Lit::Bool(true) => b.push('T'),
        Lit::Bool(false) => b.push('F'),
        Lit::Number(f) => enc_num(b, f)?,
        Lit::String(s) => enc_str(b, s),
    }
    Ok(())
}

fn enc_trav(b: &mut String, t: &[Traverser]) -> Result<(), TooBig> {
    for s in t {
        match s {
            Traverser::Root(n) => {
                b.push(' ');
                enc_str(b, n.as_slice());
            }
            Traverser::Attr(n) => {
                b.push_str(" .");
                enc_str(b, n.as_slice());
            }
            Traverser::Index(l) => {
                b.push_str(" [");
                enc_lit(b, l)?;
                b.push(']');
            }
        }
    }
    Ok(())
}

fn enc_opt(b: &mut String, e: &Option<alloc::boxed::Box<Expr>>) -> Result<(), TooBig> {
    match e {
        None => {
            b.push('-');
            Ok(())
        }
        Some(e) => enc_expr(b, e),
    }
}

/// `encExpr`.
pub fn enc_expr(b: &mut String, e: &Expr) -> Result<(), TooBig> {
    match &e.kind {
        ExprKind::Literal(l) => {
            b.push_str("(lit ");
            enc_lit(b, l)?;
            b.push(')');
        }
        ExprKind::Template(parts) => {
            b.push_str("(tmpl");
            for p in parts {
                b.push(' ');
                enc_expr(b, p)?;
            }
            b.push(')');
        }
        ExprKind::TemplateWrap(x) => {
            b.push_str("(wrap ");
            enc_expr(b, x)?;
            b.push(')');
        }
        ExprKind::TemplateJoin(x) => {
            b.push_str("(join ");
            enc_expr(b, x)?;
            b.push(')');
        }
        ExprKind::ScopeTraversal(t) => {
            b.push_str("(var");
            enc_trav(b, t)?;
            b.push(')');
        }
        ExprKind::RelativeTraversal(src, t) => {
            b.push_str("(rel ");
            enc_expr(b, src)?;
            enc_trav(b, t)?;
            b.push(')');
        }
        ExprKind::FunctionCall {
            name,
            args,
            expand_final,
        } => {
            b.push_str("(call ");
            enc_str(b, name.as_slice());
            for a in args {
                b.push(' ');
                enc_expr(b, a)?;
            }
            if *expand_final {
                b.push_str(" ...");
            }
            b.push(')');
        }
        ExprKind::Conditional(c, t, f) => {
            b.push_str("(cond ");
            enc_expr(b, c)?;
            b.push(' ');
            enc_expr(b, t)?;
            b.push(' ');
            enc_expr(b, f)?;
            b.push(')');
        }
        ExprKind::Binary(op, l, r) => {
            b.push('(');
            b.push_str(op.symbol());
            b.push(' ');
            enc_expr(b, l)?;
            b.push(' ');
            enc_expr(b, r)?;
            b.push(')');
        }
        ExprKind::Unary(op, x) => {
            b.push_str(match op {
                UnOp::Neg => "(neg ",
                UnOp::Not => "(! ",
            });
            enc_expr(b, x)?;
            b.push(')');
        }
        ExprKind::Tuple(xs) => {
            b.push_str("(tuple");
            for x in xs {
                b.push(' ');
                enc_expr(b, x)?;
            }
            b.push(')');
        }
        ExprKind::Object(items) => {
            b.push_str("(object");
            for (k, v) in items {
                b.push_str(" (");
                enc_expr(b, k)?;
                b.push(' ');
                enc_expr(b, v)?;
                b.push(')');
            }
            b.push(')');
        }
        ExprKind::ObjectKey {
            wrapped,
            force_non_literal,
        } => {
            b.push_str(if *force_non_literal {
                "(key! "
            } else {
                "(key "
            });
            enc_expr(b, wrapped)?;
            b.push(')');
        }
        ExprKind::For {
            key_var,
            val_var,
            coll,
            key,
            val,
            cond,
            group,
        } => {
            b.push_str("(for ");
            enc_str(b, key_var.as_slice());
            b.push(' ');
            enc_str(b, val_var.as_slice());
            b.push(' ');
            enc_expr(b, coll)?;
            b.push(' ');
            enc_opt(b, key)?;
            b.push(' ');
            enc_expr(b, val)?;
            b.push(' ');
            enc_opt(b, cond)?;
            if *group {
                b.push_str(" ...");
            }
            b.push(')');
        }
        ExprKind::Index(c, k) => {
            b.push_str("(index ");
            enc_expr(b, c)?;
            b.push(' ');
            enc_expr(b, k)?;
            b.push(')');
        }
        ExprKind::Splat(s, each) => {
            b.push_str("(splat ");
            enc_expr(b, s)?;
            b.push(' ');
            enc_expr(b, each)?;
            b.push(')');
        }
        ExprKind::AnonSymbol => b.push_str("(anon)"),
        ExprKind::Paren(x) => {
            b.push_str("(paren ");
            enc_expr(b, x)?;
            b.push(')');
        }
    }
    Ok(())
}

/// `encBody`: attributes sorted by name, then blocks in source order.
pub fn enc_body(b: &mut String, body: &Body) -> Result<(), TooBig> {
    b.push_str("(body");
    let mut attrs: alloc::vec::Vec<&Attribute> = body.attributes.iter().collect();
    attrs.sort_by(|a, c| a.name.as_slice().cmp(c.name.as_slice()));
    for a in attrs {
        b.push_str(" (attr ");
        enc_str(b, a.name.as_slice());
        b.push(' ');
        enc_expr(b, &a.expr)?;
        b.push(')');
    }
    for blk in &body.blocks {
        b.push_str(" (block ");
        enc_str(b, blk.ty.as_slice());
        for (l, _) in &blk.labels {
            b.push(' ');
            enc_str(b, l);
        }
        b.push(' ');
        enc_body(b, &blk.body)?;
        b.push(')');
    }
    b.push(')');
    Ok(())
}

/// `encVal`.
pub fn enc_val(b: &mut String, v: &Value) -> Result<(), TooBig> {
    match v {
        Value::Unknown(..) => b.push('?'),
        Value::Null(_) => b.push('N'),
        Value::Bool(true) => b.push('T'),
        Value::Bool(false) => b.push('F'),
        Value::Number(f) => enc_num(b, f)?,
        Value::String(s) => enc_str(b, s),
        Value::List(_, xs) | Value::Set(_, xs) | Value::Tuple(xs) => {
            b.push('[');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    b.push(',');
                }
                enc_val(b, x)?;
            }
            b.push(']');
        }
        Value::Map(_, kv) | Value::Object(kv) => {
            // Maps and objects are kept sorted by key bytes.
            b.push('{');
            for (i, (k, x)) in kv.iter().enumerate() {
                if i > 0 {
                    b.push(',');
                }
                enc_str(b, k);
                b.push(':');
                enc_val(b, x)?;
            }
            b.push('}');
        }
    }
    Ok(())
}

/// The PARSE field.
pub fn parse_field(src: &[u8]) -> (String, Option<Body>) {
    match parse(src) {
        Err(e) if e.is_limit() => (String::from("U"), None),
        Err(_) => (String::from("R"), None),
        Ok(body) => {
            let mut s = String::from("A");
            match enc_body(&mut s, &body) {
                Ok(()) => (s, Some(body)),
                Err(TooBig) => (String::from("U"), Some(body)),
            }
        }
    }
}

/// The EVAL field (`JustAttributes` + `Value(nil)` + JSON marshal check).
pub fn eval_field(body: &Body) -> String {
    match eval::eval_body_attrs(body) {
        Err(eval::EvalError::TooBig) => String::from("U"),
        Err(eval::EvalError::Panic) => String::from("P"),
        Err(eval::EvalError::Error) => String::from("E"),
        Ok(attrs) => {
            let mut s = String::from("{");
            for (i, (k, v)) in attrs.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                enc_str(&mut s, k.as_slice());
                s.push(':');
                if enc_val(&mut s, v).is_err() {
                    return String::from("U");
                }
            }
            s.push('}');
            s
        }
    }
}

/// All oracle fields for one document, tab separated.
pub fn oracle_line(src: &[u8]) -> String {
    let mut s = lex_field(src);
    s.push('\t');
    let (p, body) = parse_field(src);
    s.push_str(&p);
    s.push('\t');
    match body {
        None if p == "U" => s.push('U'),
        None => s.push('E'),
        Some(b) => s.push_str(&eval_field(&b)),
    }
    s
}
