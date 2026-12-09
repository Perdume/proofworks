//! YAML 1.2 core schema (§10.3) and conversion to JSON.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Limits;
use crate::compose::{Document, NodeId, NodeKind};
use crate::error::{Error, ErrorKind, Result};
use crate::event::ScalarStyle;

/// What a scalar means under the YAML 1.2 core schema.
#[derive(Clone, Debug, PartialEq)]
pub enum CoreValue {
    Null,
    Bool(bool),
    /// An integer as normalized decimal digits with an optional leading `-`
    /// (arbitrary size: `0x` and `0o` forms are converted exactly).
    Int(String),
    /// A finite float in JSON number syntax (`.5` becomes `0.5`).
    Float(String),
    Inf {
        negative: bool,
    },
    NaN,
    Str(String),
}

const NULL: &str = "tag:yaml.org,2002:null";
const BOOL: &str = "tag:yaml.org,2002:bool";
const INT: &str = "tag:yaml.org,2002:int";
const FLOAT: &str = "tag:yaml.org,2002:float";

fn is_null(s: &str) -> bool {
    matches!(s, "" | "~" | "null" | "Null" | "NULL")
}

fn as_bool(s: &str) -> Option<bool> {
    match s {
        "true" | "True" | "TRUE" => Some(true),
        "false" | "False" | "FALSE" => Some(false),
        _ => None,
    }
}

/// Decimal digits of `digits` in `radix` (exact, any length).
fn to_decimal(digits: &str, radix: u32) -> String {
    // little-endian base-10^9 limbs
    let mut limbs: Vec<u32> = Vec::new();
    for c in digits.chars() {
        let mut carry = c.to_digit(radix).expect("digit") as u64;
        for l in limbs.iter_mut() {
            let v = *l as u64 * radix as u64 + carry;
            *l = (v % 1_000_000_000) as u32;
            carry = v / 1_000_000_000;
        }
        while carry > 0 {
            limbs.push((carry % 1_000_000_000) as u32);
            carry /= 1_000_000_000;
        }
    }
    if limbs.is_empty() {
        return String::from("0");
    }
    let mut s = format!("{}", limbs[limbs.len() - 1]);
    for l in limbs.iter().rev().skip(1) {
        s.push_str(&format!("{l:09}"));
    }
    s
}

fn as_int(s: &str) -> Option<String> {
    let (neg, body) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    if body.is_empty() {
        return None;
    }
    let mag = if body.bytes().all(|b| b.is_ascii_digit()) {
        let t = body.trim_start_matches('0');
        String::from(if t.is_empty() { "0" } else { t })
    } else if s == body && body.len() > 2 && body.starts_with("0o") && body[2..].bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        to_decimal(&body[2..], 8)
    } else if s == body && body.len() > 2 && body.starts_with("0x") && body[2..].bytes().all(|b| b.is_ascii_hexdigit()) {
        to_decimal(&body[2..], 16)
    } else {
        return None;
    };
    Some(if neg && mag != "0" { format!("-{mag}") } else { mag })
}

/// `[-+]? ( \. [0-9]+ | [0-9]+ ( \. [0-9]* )? ) ( [eE] [-+]? [0-9]+ )?` in
/// JSON number syntax.
fn as_float(s: &str) -> Option<CoreValue> {
    match s {
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => return Some(CoreValue::Inf { negative: false }),
        "-.inf" | "-.Inf" | "-.INF" => return Some(CoreValue::Inf { negative: true }),
        ".nan" | ".NaN" | ".NAN" => return Some(CoreValue::NaN),
        _ => {}
    }
    let b = s.as_bytes();
    let mut i = 0;
    let neg = match b.first() {
        Some(b'-') => {
            i = 1;
            true
        }
        Some(b'+') => {
            i = 1;
            false
        }
        _ => false,
    };
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int = &s[int_start..i];
    let mut frac = "";
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let f = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        frac = &s[f..i];
        if int.is_empty() && frac.is_empty() {
            return None;
        }
    } else if int.is_empty() {
        return None;
    }
    let mut exp = String::new();
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        let e = i;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let d = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if d == i {
            return None;
        }
        exp.push('e');
        exp.push_str(&s[e..i]);
    }
    if i != b.len() {
        return None;
    }
    let t = int.trim_start_matches('0');
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(if t.is_empty() { "0" } else { t });
    if !frac.is_empty() {
        out.push('.');
        out.push_str(frac);
    }
    out.push_str(&exp);
    Some(CoreValue::Float(out))
}

/// Resolve a scalar under the core schema. `tag` is the node's resolved tag
/// (`None` if it had none); plain untagged scalars go through the core
/// schema's regular expressions, every other untagged or `!`-tagged scalar is
/// a string. `Err` holds a message for a value that does not fit its
/// explicit `!!null`/`!!bool`/`!!int`/`!!float` tag. Tags outside the core
/// schema leave the value a string.
pub fn resolve_scalar(value: &str, style: ScalarStyle, tag: Option<&str>) -> core::result::Result<CoreValue, String> {
    match tag {
        None if style == ScalarStyle::Plain => {
            if is_null(value) {
                return Ok(CoreValue::Null);
            }
            if let Some(b) = as_bool(value) {
                return Ok(CoreValue::Bool(b));
            }
            if let Some(i) = as_int(value) {
                return Ok(CoreValue::Int(i));
            }
            if let Some(f) = as_float(value) {
                return Ok(f);
            }
            Ok(CoreValue::Str(String::from(value)))
        }
        Some(NULL) => {
            if is_null(value) {
                Ok(CoreValue::Null)
            } else {
                Err(format!("{value:?} is not a !!null value"))
            }
        }
        Some(BOOL) => as_bool(value).map(CoreValue::Bool).ok_or_else(|| format!("{value:?} is not a !!bool value")),
        Some(INT) => as_int(value).map(CoreValue::Int).ok_or_else(|| format!("{value:?} is not a !!int value")),
        Some(FLOAT) => match (as_float(value), as_int(value)) {
            (Some(f), _) => Ok(f),
            (None, Some(i)) => Ok(CoreValue::Float(i)),
            _ => Err(format!("{value:?} is not a !!float value")),
        },
        _ => Ok(CoreValue::Str(String::from(value))),
    }
}

/// JSON string literal.
pub fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0C' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || c == '\u{7F}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn scalar_json(doc: &Document, id: NodeId, key: bool) -> Result<String> {
    let n = &doc.nodes[id];
    let NodeKind::Scalar { value, style } = &n.kind else { unreachable!() };
    let v = resolve_scalar(value, *style, n.tag.as_deref()).map_err(|m| Error::new(ErrorKind::NotJson, n.start, m))?;
    let mut out = String::new();
    match v {
        CoreValue::Null if key => quote("null", &mut out),
        CoreValue::Null => out.push_str("null"),
        CoreValue::Bool(b) if key => quote(if b { "true" } else { "false" }, &mut out),
        CoreValue::Bool(b) => out.push_str(if b { "true" } else { "false" }),
        CoreValue::Int(s) | CoreValue::Float(s) if key => quote(&s, &mut out),
        CoreValue::Int(s) | CoreValue::Float(s) => out.push_str(&s),
        CoreValue::Inf { .. } | CoreValue::NaN => {
            return Err(Error::new(ErrorKind::NotJson, n.start, format!("{value:?} is a non-finite float, which JSON cannot represent")));
        }
        CoreValue::Str(s) => quote(&s, &mut out),
    }
    Ok(out)
}

enum Frame {
    Seq { items: Vec<NodeId>, next: usize },
    Map { entries: Vec<(NodeId, NodeId)>, next: usize, keys: BTreeSet<String> },
}

fn newline(out: &mut String, indent: usize, depth: usize) {
    if indent > 0 {
        out.push('\n');
        for _ in 0..depth * indent {
            out.push(' ');
        }
    }
}

/// Emit the value `id`; a collection pushes a frame for its members.
fn open(doc: &Document, id: NodeId, out: &mut String, stack: &mut Vec<Frame>) -> Result<()> {
    let id = doc.resolve(id);
    match &doc.nodes[id].kind {
        NodeKind::Scalar { .. } => out.push_str(&scalar_json(doc, id, false)?),
        NodeKind::Sequence { items, .. } => {
            out.push('[');
            stack.push(Frame::Seq { items: items.clone(), next: 0 });
        }
        NodeKind::Mapping { entries, .. } => {
            out.push('{');
            stack.push(Frame::Map { entries: entries.clone(), next: 0, keys: BTreeSet::new() });
        }
        NodeKind::Alias { .. } => unreachable!("aliases are resolved"),
    }
    Ok(())
}

/// One document as JSON under the core schema. `indent` 0 gives one line,
/// otherwise that many spaces per level. Mapping keys become strings (`null`,
/// `true`, numbers in the normalized form below). Fails on a collection or
/// duplicate key, `.inf`/`.nan`, a value that does not fit its `!!` tag, a
/// recursive alias, or an alias expansion above `limits.max_alias_expansion`.
pub fn to_json(doc: &Document, indent: usize, limits: &Limits) -> Result<String> {
    doc.check_expansion(limits)?;
    let mut out = String::new();
    let mut stack: Vec<Frame> = Vec::new();
    open(doc, doc.root, &mut out, &mut stack)?;
    loop {
        let depth = stack.len();
        let Some(top) = stack.last_mut() else { break };
        let child = match top {
            Frame::Seq { items, next } => {
                if *next == items.len() {
                    None
                } else {
                    if *next > 0 {
                        out.push(',');
                    }
                    let id = items[*next];
                    *next += 1;
                    newline(&mut out, indent, depth);
                    Some(id)
                }
            }
            Frame::Map { entries, next, keys } => {
                if *next == entries.len() {
                    None
                } else {
                    if *next > 0 {
                        out.push(',');
                    }
                    let (k, v) = entries[*next];
                    *next += 1;
                    let kid = doc.resolve(k);
                    if !matches!(doc.nodes[kid].kind, NodeKind::Scalar { .. }) {
                        return Err(Error::new(ErrorKind::NotJson, doc.nodes[k].start, "a mapping key is a collection, which a JSON object key cannot be"));
                    }
                    let key = scalar_json(doc, kid, true)?;
                    if !keys.insert(key.clone()) {
                        return Err(Error::new(ErrorKind::NotJson, doc.nodes[k].start, format!("duplicate mapping key {key}")));
                    }
                    newline(&mut out, indent, depth);
                    out.push_str(&key);
                    out.push(':');
                    if indent > 0 {
                        out.push(' ');
                    }
                    Some(v)
                }
            }
        };
        match child {
            Some(id) => open(doc, id, &mut out, &mut stack)?,
            None => {
                let (empty, close) = match stack.pop().expect("frame") {
                    Frame::Seq { items, .. } => (items.is_empty(), ']'),
                    Frame::Map { entries, .. } => (entries.is_empty(), '}'),
                };
                if !empty {
                    newline(&mut out, indent, depth - 1);
                }
                out.push(close);
            }
        }
    }
    Ok(out)
}
