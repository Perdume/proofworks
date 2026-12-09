//! The document as JSON (what the command line and the WASM glue print).
//!
//! ```json
//! {"has_revisions":false,"has_hidden":false,"blocks":[
//!   {"type":"para","style_level":1,"list_level":0,"list_label":"1.","text":"목적","marks":[]},
//!   {"type":"table","rows":[["항목","금액"],["계약금","9,400,000원"]]},
//!   {"type":"note","kind":"footnote","label":"1","blocks":[...]}]}
//! ```
//!
//! Mark offsets (`start`, `end`) count UTF-16 code units, as JavaScript strings do.

use alloc::string::String;
use core::fmt::Write;

use crate::{Block, Doc, Para};

/// Appends `s` as a JSON string (quotes, backslash, control characters, DEL,
/// U+2028 and U+2029 escaped).
pub fn push_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn utf16_offset(s: &str, byte: usize) -> usize {
    s.get(..byte).map_or(0, |p| p.encode_utf16().count())
}

fn para(out: &mut String, p: &Para) {
    let _ = write!(
        out,
        "{{\"type\":\"para\",\"style_level\":{},\"list_level\":{},\"list_label\":",
        p.style_level, p.list_level
    );
    push_str(out, &p.list_label);
    out.push_str(",\"text\":");
    push_str(out, &p.text);
    out.push_str(",\"marks\":[");
    for (i, m) in p.marks.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"kind\":\"{}\",\"start\":{},\"end\":{}}}",
            m.kind.name(),
            utf16_offset(&p.text, m.start),
            utf16_offset(&p.text, m.end)
        );
    }
    out.push_str("]}");
}

fn blocks(out: &mut String, bs: &[Block]) {
    out.push('[');
    for (i, b) in bs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match b {
            Block::Para(p) => para(out, p),
            Block::Table(t) => {
                out.push_str("{\"type\":\"table\",\"rows\":[");
                for (r, row) in t.rows.iter().enumerate() {
                    if r > 0 {
                        out.push(',');
                    }
                    out.push('[');
                    for (c, cell) in row.iter().enumerate() {
                        if c > 0 {
                            out.push(',');
                        }
                        push_str(out, cell);
                    }
                    out.push(']');
                }
                out.push_str("]}");
            }
            Block::Note(n) => {
                let _ = write!(out, "{{\"type\":\"note\",\"kind\":\"{}\",\"label\":", n.kind.name());
                push_str(out, &n.label);
                out.push_str(",\"blocks\":");
                blocks(out, &n.blocks);
                out.push('}');
            }
        }
    }
    out.push(']');
}

/// The document as one line of JSON.
pub fn to_json(doc: &Doc) -> String {
    let mut out = String::new();
    let _ = write!(out, "{{\"has_revisions\":{},\"has_hidden\":{},\"blocks\":", doc.has_revisions, doc.has_hidden);
    blocks(&mut out, &doc.blocks);
    out.push('}');
    out
}
