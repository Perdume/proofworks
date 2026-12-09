//! The document model as JSON, for the command line tool and for callers in
//! other languages. The same JSON as `hwpxwrite` reads, so one model file
//! makes both a Word and a Hangul document.
//!
//! ```json
//! {"title": "보고서",
//!  "blocks": [
//!   {"type": "heading", "level": 1, "content": "제목"},
//!   {"type": "paragraph", "content": ["보통 ", {"text": "굵게", "bold": true},
//!                                     {"text": "링크", "link": "https://example.com"}, {"type": "break"}]},
//!   {"type": "list", "ordered": true, "start": 1,
//!    "items": [{"blocks": [{"type": "paragraph", "content": "항목"}]}, {"checked": true, "blocks": []}]},
//!   {"type": "table", "align": ["left", "center", "right", null],
//!    "header": ["가", "나", "다", "라"], "rows": [["1", [{"text": "2", "italic": true}], "3", "4"]]},
//!   {"type": "quote", "blocks": [...]},
//!   {"type": "code", "lang": "rust", "text": "fn main() {}\n"},
//!   {"type": "rule"}, {"type": "pagebreak"}]}
//! ```
//!
//! Inline flags: `bold`, `italic`, `underline`, `strike`, `code`, `sup`, `sub`,
//! `link`, and `size` (hundredths of a point) and `font`. Anywhere inline
//! content is expected a plain string is accepted.
//!
//! A paragraph with `"align"` (`left`, `center`, `right`, `justify`,
//! `distribute`) is an aligned paragraph. A picture is
//! `{"type": "image", "data": "<base64>", "width": 7200, "height": 3600, "alt": "…"}`
//! (sizes in hundredths of a point, 0 or absent for the picture's own size).
//! A table may have `"spans": [{"row": 0, "col": 0, "rows": 2, "cols": 1}]`
//! (rows counted with the header first) and
//! `"cells": [{"row": 1, "col": 0, "blocks": [...]}]` (cells holding blocks).
//!
//! Unknown keys are ignored; unknown block or inline types are errors.

use crate::model::{Align, Block, BlockCell, Doc, Image, Inline, List, ListItem, ParaAlign, Span, Style, Table};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

/// Nesting cap for arrays and objects.
pub const MAX_DEPTH: usize = 128;

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(kv) => kv.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }
    fn truthy(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Value::Bool(true)))
    }
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("JSON: {what} at byte {}", self.i))
    }
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn lit(&mut self, w: &[u8], v: Value) -> Result<Value, String> {
        if self.s[self.i..].starts_with(w) {
            self.i += w.len();
            Ok(v)
        } else {
            self.err("unexpected token")
        }
    }
    fn hex4(&mut self) -> Result<u32, String> {
        let h = self.s.get(self.i..self.i + 4).ok_or_else(|| "JSON: short \\u escape".to_string())?;
        let h = core::str::from_utf8(h).map_err(|_| "JSON: bad \\u escape".to_string())?;
        let v = u32::from_str_radix(h, 16).map_err(|_| "JSON: bad \\u escape".to_string())?;
        self.i += 4;
        Ok(v)
    }
    fn string(&mut self) -> Result<String, String> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let st = self.i;
            while self.i < self.s.len() && self.s[self.i] != b'"' && self.s[self.i] != b'\\' && self.s[self.i] >= 0x20 {
                self.i += 1;
            }
            out.push_str(core::str::from_utf8(&self.s[st..self.i]).map_err(|_| "JSON: string not UTF-8".to_string())?);
            match self.s.get(self.i) {
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.i += 1;
                    let c = *self.s.get(self.i).ok_or_else(|| "JSON: unterminated string".to_string())?;
                    self.i += 1;
                    match c {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let mut v = self.hex4()?;
                            if (0xD800..0xDC00).contains(&v) && self.s[self.i..].starts_with(b"\\u") {
                                // a low surrogate must follow; anything else starts afresh
                                let save = self.i;
                                self.i += 2;
                                let lo = self.hex4()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    v = 0x10000 + ((v - 0xD800) << 10) + (lo - 0xDC00);
                                } else {
                                    self.i = save;
                                }
                            }
                            // a lone surrogate becomes U+FFFD
                            out.push(char::from_u32(v).unwrap_or('\u{FFFD}'));
                        }
                        _ => return self.err("bad escape"),
                    }
                }
                Some(_) => return self.err("control character in string"),
                None => return self.err("unterminated string"),
            }
        }
    }
    fn value(&mut self, depth: usize) -> Result<Value, String> {
        self.ws();
        let c = match self.s.get(self.i) {
            Some(&c) => c,
            None => return self.err("unexpected end"),
        };
        match c {
            b'n' => self.lit(b"null", Value::Null),
            b't' => self.lit(b"true", Value::Bool(true)),
            b'f' => self.lit(b"false", Value::Bool(false)),
            b'"' => Ok(Value::String(self.string()?)),
            b'[' | b'{' => {
                if depth >= MAX_DEPTH {
                    return self.err("nested too deep");
                }
                self.i += 1;
                let obj = c == b'{';
                let mut arr = Vec::new();
                let mut kv = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(if obj { &b'}' } else { &b']' }) {
                    self.i += 1;
                } else {
                    loop {
                        self.ws();
                        if obj {
                            if self.s.get(self.i) != Some(&b'"') {
                                return self.err("expected a key");
                            }
                            let k = self.string()?;
                            self.ws();
                            if self.s.get(self.i) != Some(&b':') {
                                return self.err("expected :");
                            }
                            self.i += 1;
                            kv.push((k, self.value(depth + 1)?));
                        } else {
                            arr.push(self.value(depth + 1)?);
                        }
                        self.ws();
                        match self.s.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b'}') if obj => {
                                self.i += 1;
                                break;
                            }
                            Some(b']') if !obj => {
                                self.i += 1;
                                break;
                            }
                            _ => return self.err("expected , or end"),
                        }
                    }
                }
                Ok(if obj { Value::Object(kv) } else { Value::Array(arr) })
            }
            b'-' | b'0'..=b'9' => {
                let st = self.i;
                while self.i < self.s.len() && matches!(self.s[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    self.i += 1;
                }
                let t = core::str::from_utf8(&self.s[st..self.i]).unwrap_or("");
                t.parse::<f64>().map(Value::Number).or_else(|_| self.err("bad number"))
            }
            _ => self.err("unexpected character"),
        }
    }
}

/// Parse JSON text.
pub fn parse(text: &[u8]) -> Result<Value, String> {
    let mut p = P { s: text, i: 0 };
    if p.s.starts_with(b"\xEF\xBB\xBF") {
        p.i = 3;
    }
    let v = p.value(0)?;
    p.ws();
    if p.i != p.s.len() {
        return p.err("trailing content");
    }
    Ok(v)
}

fn array<'a>(v: Option<&'a Value>, what: &str) -> Result<&'a [Value], String> {
    match v {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        _ => Err(format!("{what} must be an array")),
    }
}

fn inline(v: &Value) -> Result<Inline, String> {
    if let Value::String(s) = v {
        return Ok(Inline::text(s));
    }
    if !matches!(v, Value::Object(_)) {
        return Err("inline must be a string or an object".to_string());
    }
    match v.get("type").and_then(Value::as_str) {
        Some("break") => return Ok(Inline::Break),
        None | Some("text") => {}
        Some(t) => return Err(format!("unknown inline type {t:?}")),
    }
    let text = v.get("text").and_then(Value::as_str).unwrap_or("");
    let style = Style {
        bold: v.truthy("bold"),
        italic: v.truthy("italic"),
        underline: v.truthy("underline"),
        strike: v.truthy("strike"),
        code: v.truthy("code"),
        superscript: v.truthy("sup"),
        subscript: v.truthy("sub"),
        link: v.get("link").and_then(Value::as_str).map(String::from),
        size: num(v.get("size"), 0),
        font: v.get("font").and_then(Value::as_str).unwrap_or("").to_string(),
    };
    Ok(Inline::styled(text, style))
}

fn inlines(v: Option<&Value>) -> Result<Vec<Inline>, String> {
    match v {
        Some(Value::String(s)) => Ok(alloc::vec![Inline::text(s)]),
        other => array(other, "content")?.iter().map(inline).collect(),
    }
}

fn blocks(v: Option<&Value>) -> Result<Vec<Block>, String> {
    array(v, "blocks")?.iter().map(block).collect()
}

fn num(v: Option<&Value>, default: u32) -> u32 {
    match v {
        Some(Value::Number(n)) if *n >= 0.0 && *n <= u32::MAX as f64 => *n as u32,
        _ => default,
    }
}

fn block(v: &Value) -> Result<Block, String> {
    let t = v.get("type").and_then(Value::as_str).ok_or("block without a type")?;
    Ok(match t {
        "heading" => {
            Block::Heading { level: num(v.get("level"), 1).min(255) as u8, content: inlines(v.get("content"))? }
        }
        "paragraph" => match v.get("align").and_then(Value::as_str) {
            None => Block::Paragraph(inlines(v.get("content"))?),
            Some(a) => Block::Aligned {
                align: ParaAlign::from_name(a).ok_or_else(|| format!("unknown paragraph alignment {a:?}"))?,
                content: inlines(v.get("content"))?,
            },
        },
        "image" => Block::Image(Image {
            data: match v.get("data") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::String(b)) => base64_decode(b).ok_or("image data is not base64")?,
                Some(_) => return Err("image data must be a base64 string".to_string()),
            },
            width: num(v.get("width"), 0),
            height: num(v.get("height"), 0),
            alt: v.get("alt").and_then(Value::as_str).unwrap_or("").to_string(),
        }),
        "list" => {
            let items = array(v.get("items"), "items")?
                .iter()
                .map(|it| {
                    Ok(ListItem {
                        checked: match it.get("checked") {
                            Some(Value::Bool(b)) => Some(*b),
                            _ => None,
                        },
                        blocks: blocks(it.get("blocks"))?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Block::List(List { ordered: v.truthy("ordered"), start: num(v.get("start"), 1), items })
        }
        "table" => {
            let align = array(v.get("align"), "align")?
                .iter()
                .map(|a| match a.as_str() {
                    Some("left") => Align::Left,
                    Some("center") => Align::Center,
                    Some("right") => Align::Right,
                    _ => Align::None,
                })
                .collect();
            let row = |r: &Value| -> Result<Vec<Vec<Inline>>, String> {
                array(Some(r), "row")?.iter().map(|c| inlines(Some(c))).collect()
            };
            let header = match v.get("header") {
                None | Some(Value::Null) => None,
                Some(h) => Some(row(h)?),
            };
            let rows = array(v.get("rows"), "rows")?.iter().map(row).collect::<Result<_, _>>()?;
            let spans = array(v.get("spans"), "spans")?
                .iter()
                .map(|s| Span {
                    row: num(s.get("row"), 0),
                    col: num(s.get("col"), 0),
                    rows: num(s.get("rows"), 1),
                    cols: num(s.get("cols"), 1),
                })
                .collect();
            let cells = array(v.get("cells"), "cells")?
                .iter()
                .map(|c| Ok(BlockCell { row: num(c.get("row"), 0), col: num(c.get("col"), 0), blocks: blocks(c.get("blocks"))? }))
                .collect::<Result<Vec<_>, String>>()?;
            Block::Table(Table { align, header, rows, spans, cells })
        }
        "quote" => Block::Quote(blocks(v.get("blocks"))?),
        "code" => Block::Code {
            lang: v.get("lang").and_then(Value::as_str).unwrap_or("").to_string(),
            text: v.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
        },
        "rule" => Block::Rule,
        "pagebreak" => Block::PageBreak,
        t => return Err(format!("unknown block type {t:?}")),
    })
}

/// A document from JSON (see the module documentation).
pub fn doc_from_json(text: &[u8]) -> Result<Doc, String> {
    let v = parse(text)?;
    let blocks = match &v {
        Value::Array(_) => blocks(Some(&v))?,
        Value::Object(_) => blocks(v.get("blocks"))?,
        _ => return Err("the document must be an object or an array of blocks".to_string()),
    };
    let title = v.get("title").and_then(Value::as_str).unwrap_or("").to_string();
    Ok(Doc { title, blocks })
}

// ---------------------------------------------------------------- writing

fn push_str(o: &mut String, s: &str) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            c if (c as u32) < 0x20 => {
                let _ = core::fmt::Write::write_fmt(o, format_args!("\\u{:04x}", c as u32));
            }
            c => o.push(c),
        }
    }
    o.push('"');
}

fn push_inlines(o: &mut String, inl: &[Inline]) {
    o.push('[');
    for (i, x) in inl.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        match x {
            Inline::Break => o.push_str(r#"{"type":"break"}"#),
            Inline::Text { text, style } => {
                o.push_str(r#"{"text":"#);
                push_str(o, text);
                for (k, on) in [
                    ("bold", style.bold),
                    ("italic", style.italic),
                    ("underline", style.underline),
                    ("strike", style.strike),
                    ("code", style.code),
                    ("sup", style.superscript),
                    ("sub", style.subscript),
                ] {
                    if on {
                        o.push_str(",\"");
                        o.push_str(k);
                        o.push_str("\":true");
                    }
                }
                if let Some(l) = &style.link {
                    o.push_str(r#","link":"#);
                    push_str(o, l);
                }
                if style.size > 0 {
                    let _ = core::fmt::Write::write_fmt(o, format_args!(r#","size":{}"#, style.size));
                }
                if !style.font.is_empty() {
                    o.push_str(r#","font":"#);
                    push_str(o, &style.font);
                }
                o.push('}');
            }
        }
    }
    o.push(']');
}

fn push_blocks(o: &mut String, bs: &[Block]) {
    o.push('[');
    for (i, b) in bs.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        match b {
            Block::Heading { level, content } => {
                let _ =
                    core::fmt::Write::write_fmt(o, format_args!(r#"{{"type":"heading","level":{level},"content":"#));
                push_inlines(o, content);
                o.push('}');
            }
            Block::Paragraph(c) => {
                o.push_str(r#"{"type":"paragraph","content":"#);
                push_inlines(o, c);
                o.push('}');
            }
            Block::Aligned { align, content } => {
                let _ = core::fmt::Write::write_fmt(
                    o,
                    format_args!(r#"{{"type":"paragraph","align":"{}","content":"#, align.name()),
                );
                push_inlines(o, content);
                o.push('}');
            }
            Block::Image(im) => {
                o.push_str(r#"{"type":"image","data":""#);
                base64_encode(o, &im.data);
                let _ = core::fmt::Write::write_fmt(
                    o,
                    format_args!(r#"","width":{},"height":{},"alt":"#, im.width, im.height),
                );
                push_str(o, &im.alt);
                o.push('}');
            }
            Block::List(l) => {
                let _ = core::fmt::Write::write_fmt(
                    o,
                    format_args!(r#"{{"type":"list","ordered":{},"start":{},"items":["#, l.ordered, l.start),
                );
                for (j, it) in l.items.iter().enumerate() {
                    if j > 0 {
                        o.push(',');
                    }
                    o.push('{');
                    if let Some(c) = it.checked {
                        let _ = core::fmt::Write::write_fmt(o, format_args!(r#""checked":{c},"#));
                    }
                    o.push_str(r#""blocks":"#);
                    push_blocks(o, &it.blocks);
                    o.push('}');
                }
                o.push_str("]}");
            }
            Block::Table(t) => {
                o.push_str(r#"{"type":"table","align":["#);
                for (j, a) in t.align.iter().enumerate() {
                    if j > 0 {
                        o.push(',');
                    }
                    o.push_str(match a {
                        Align::None => "null",
                        Align::Left => r#""left""#,
                        Align::Center => r#""center""#,
                        Align::Right => r#""right""#,
                    });
                }
                o.push(']');
                let row = |o: &mut String, r: &[Vec<Inline>]| {
                    o.push('[');
                    for (j, c) in r.iter().enumerate() {
                        if j > 0 {
                            o.push(',');
                        }
                        push_inlines(o, c);
                    }
                    o.push(']');
                };
                if let Some(h) = &t.header {
                    o.push_str(r#","header":"#);
                    row(o, h);
                }
                o.push_str(r#","rows":["#);
                for (j, r) in t.rows.iter().enumerate() {
                    if j > 0 {
                        o.push(',');
                    }
                    row(o, r);
                }
                o.push(']');
                if !t.spans.is_empty() {
                    o.push_str(r#","spans":["#);
                    for (j, s) in t.spans.iter().enumerate() {
                        if j > 0 {
                            o.push(',');
                        }
                        let _ = core::fmt::Write::write_fmt(
                            o,
                            format_args!(r#"{{"row":{},"col":{},"rows":{},"cols":{}}}"#, s.row, s.col, s.rows, s.cols),
                        );
                    }
                    o.push(']');
                }
                if !t.cells.is_empty() {
                    o.push_str(r#","cells":["#);
                    for (j, c) in t.cells.iter().enumerate() {
                        if j > 0 {
                            o.push(',');
                        }
                        let _ = core::fmt::Write::write_fmt(o, format_args!(r#"{{"row":{},"col":{},"blocks":"#, c.row, c.col));
                        push_blocks(o, &c.blocks);
                        o.push('}');
                    }
                    o.push(']');
                }
                o.push('}');
            }
            Block::Quote(inner) => {
                o.push_str(r#"{"type":"quote","blocks":"#);
                push_blocks(o, inner);
                o.push('}');
            }
            Block::Code { lang, text } => {
                o.push_str(r#"{"type":"code","lang":"#);
                push_str(o, lang);
                o.push_str(r#","text":"#);
                push_str(o, text);
                o.push('}');
            }
            Block::Rule => o.push_str(r#"{"type":"rule"}"#),
            Block::PageBreak => o.push_str(r#"{"type":"pagebreak"}"#),
        }
    }
    o.push(']');
}

/// A document as JSON ([`doc_from_json`] reads it back to the same document).
pub fn to_json(doc: &Doc) -> String {
    let mut o = String::from(r#"{"title":"#);
    push_str(&mut o, &doc.title);
    o.push_str(r#","blocks":"#);
    push_blocks(&mut o, &doc.blocks);
    o.push('}');
    o
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn base64_encode(o: &mut String, data: &[u8]) {
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                o.push(B64[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                o.push('=');
            }
        }
    }
}

/// Standard or URL-safe base64, padding optional, white space ignored.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut pad = false;
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                pad = true;
                continue;
            }
            b' ' | b'\t' | b'\n' | b'\r' => continue,
            _ => return None,
        };
        if pad {
            return None;
        }
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}
