//! Syntax tree of the HCL native syntax, node for node the tree that
//! `hclsyntax.ParseConfig` builds (`tests/differential.rs` compares the
//! canonical dumps).

use crate::num::BigFloat;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// Byte range `[start, end)` in the source.
pub type Span = (usize, usize);

/// An identifier, as raw source bytes: the scanner's identifier classes
/// admit some malformed UTF-8, which hashicorp/hcl keeps byte for byte.
pub type Name = Vec<u8>;

/// A configuration body: attributes (in source order) and blocks.
#[derive(Clone, Debug)]
pub struct Body {
    /// Attributes in source order (names are unique).
    pub attributes: Vec<Attribute>,
    /// Nested blocks in source order.
    pub blocks: Vec<Block>,
}

/// `name = expr`
#[derive(Clone, Debug)]
pub struct Attribute {
    /// Attribute name.
    pub name: Name,
    /// Span of the name.
    pub name_span: Span,
    /// Value expression.
    pub expr: Expr,
}

/// `type "label" ident { body }`
#[derive(Clone, Debug)]
pub struct Block {
    /// Block type.
    pub ty: Name,
    /// Span of the type name.
    pub ty_span: Span,
    /// Labels (quoted labels are unescaped, not normalised).
    pub labels: Vec<(Vec<u8>, Span)>,
    /// Block body.
    pub body: Body,
}

/// A literal value (`LiteralValueExpr.Val`).
#[derive(Clone, Debug)]
pub enum Lit {
    /// `null` (of dynamic type)
    Null,
    /// `true` / `false`
    Bool(bool),
    /// A number literal (512-bit big float).
    Number(BigFloat),
    /// A template literal part (already NFC-normalised, as `cty.StringVal`).
    String(Vec<u8>),
}

/// One traversal step.
#[derive(Clone, Debug)]
pub enum Traverser {
    /// The root variable name.
    Root(Name),
    /// `.name`
    Attr(Name),
    /// `[literal]` or legacy `.0`
    Index(Lit),
}

/// Binary operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

impl BinOp {
    /// Operator symbol.
    pub fn symbol(self) -> &'static str {
        use BinOp::*;
        match self {
            Or => "||",
            And => "&&",
            Eq => "==",
            Ne => "!=",
            Gt => ">",
            Ge => ">=",
            Lt => "<",
            Le => "<=",
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            Mod => "%",
        }
    }
}

/// Unary operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    /// `-x`
    Neg,
    /// `!x`
    Not,
}

/// An expression with its source span.
#[derive(Clone, Debug)]
pub struct Expr {
    /// The node.
    pub kind: ExprKind,
    /// Source span (approximate for synthesised nodes).
    pub span: Span,
    /// Height of this subtree (a leaf is 1). The parser keeps it at most
    /// [`crate::parser::MAX_HEIGHT`] plus a few levels, which bounds the
    /// recursion of everything that walks the tree.
    pub height: u32,
}

/// Expression nodes (one per hclsyntax expression type).
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub enum ExprKind {
    Literal(Lit),
    Template(Vec<Expr>),
    TemplateWrap(Box<Expr>),
    /// `%{ for }` directive: wraps a [`ExprKind::For`].
    TemplateJoin(Box<Expr>),
    ScopeTraversal(Vec<Traverser>),
    RelativeTraversal(Box<Expr>, Vec<Traverser>),
    FunctionCall {
        name: Name,
        args: Vec<Expr>,
        expand_final: bool,
    },
    Conditional(Box<Expr>, Box<Expr>, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    Tuple(Vec<Expr>),
    /// items are `(ObjectKey, value)`
    Object(Vec<(Expr, Expr)>),
    ObjectKey {
        wrapped: Box<Expr>,
        force_non_literal: bool,
    },
    For {
        key_var: Name,
        val_var: Name,
        coll: Box<Expr>,
        key: Option<Box<Expr>>,
        val: Box<Expr>,
        cond: Option<Box<Expr>>,
        group: bool,
    },
    Index(Box<Expr>, Box<Expr>),
    Splat(Box<Expr>, Box<Expr>),
    AnonSymbol,
    Paren(Box<Expr>),
}

impl Expr {
    pub(crate) fn new(kind: ExprKind, span: Span) -> Self {
        let h = |e: &Expr| e.height;
        let max = |v: &[Expr]| v.iter().map(h).max().unwrap_or(0);
        let below = match &kind {
            ExprKind::Literal(_) | ExprKind::ScopeTraversal(_) | ExprKind::AnonSymbol => 0,
            ExprKind::Template(v) | ExprKind::Tuple(v) => max(v),
            ExprKind::FunctionCall { args, .. } => max(args),
            ExprKind::TemplateWrap(e)
            | ExprKind::TemplateJoin(e)
            | ExprKind::Unary(_, e)
            | ExprKind::Paren(e)
            | ExprKind::RelativeTraversal(e, _)
            | ExprKind::ObjectKey { wrapped: e, .. } => h(e),
            ExprKind::Conditional(a, b, c) => h(a).max(h(b)).max(h(c)),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::Splat(a, b) => {
                h(a).max(h(b))
            }
            ExprKind::Object(items) => items.iter().map(|(k, v)| h(k).max(h(v))).max().unwrap_or(0),
            ExprKind::For {
                coll,
                key,
                val,
                cond,
                ..
            } => {
                let o = |x: &Option<Box<Expr>>| x.as_deref().map_or(0, h);
                h(coll).max(o(key)).max(h(val)).max(o(cond))
            }
        };
        Expr {
            kind,
            span,
            height: below.saturating_add(1),
        }
    }
}
