//! The document tree as JSON (no recursion, so any depth works).

use alloc::string::String;

use crate::node::*;

fn string(out: &mut String, s: &str) {
    out.push('"');
    let mut last = 0;
    for (i, b) in s.bytes().enumerate() {
        let rep: &str = match b {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            b'\n' => "\\n",
            b'\r' => "\\r",
            b'\t' => "\\t",
            0..=0x1F => "",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        last = i + 1;
        if rep.is_empty() {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            out.push_str("\\u00");
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        } else {
            out.push_str(rep);
        }
    }
    out.push_str(&s[last..]);
    out.push('"');
}

fn num(out: &mut String, n: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    let mut n = n;
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for &c in &buf[i..] {
        out.push(c as char);
    }
}

fn key(out: &mut String, k: &str) {
    out.push_str(",\"");
    out.push_str(k);
    out.push_str("\":");
}

fn kv_str(out: &mut String, k: &str, v: &str) {
    key(out, k);
    string(out, v);
}

fn kv_num(out: &mut String, k: &str, v: u64) {
    key(out, k);
    num(out, v);
}

fn kv_bool(out: &mut String, k: &str, v: bool) {
    key(out, k);
    out.push_str(if v { "true" } else { "false" });
}

fn align(a: Align) -> &'static str {
    match a {
        Align::None => "none",
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
    }
}

fn attrs(out: &mut String, kind: &NodeKind) {
    match kind {
        NodeKind::List(l) => {
            kv_bool(out, "ordered", l.ordered());
            match l.kind {
                ListKind::Bullet(c) => kv_str(out, "bullet", core::str::from_utf8(&[c]).unwrap_or("-")),
                ListKind::Ordered { start, delimiter } => {
                    kv_num(out, "start", start as u64);
                    kv_str(out, "delimiter", if delimiter == b')' { ")" } else { "." });
                }
            }
            kv_bool(out, "tight", l.tight);
        }
        NodeKind::Item(it) => {
            if let Some(t) = it.task {
                kv_bool(out, "task_checked", t);
            }
        }
        NodeKind::CodeBlock(c) => {
            kv_bool(out, "fenced", c.fenced);
            kv_str(out, "info", &c.info);
            kv_str(out, "literal", &c.literal);
        }
        NodeKind::HtmlBlock(s) | NodeKind::Text(s) | NodeKind::Code(s) | NodeKind::HtmlInline(s) => {
            kv_str(out, "literal", s)
        }
        NodeKind::Heading(h) => {
            kv_num(out, "level", h.level as u64);
            kv_bool(out, "setext", h.setext);
        }
        NodeKind::Table(t) => {
            key(out, "alignments");
            out.push('[');
            for (i, a) in t.alignments.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                string(out, align(*a));
            }
            out.push(']');
        }
        NodeKind::TableRow(r) => kv_bool(out, "header", r.header),
        NodeKind::TableCell(c) => {
            kv_num(out, "column", c.column as u64);
            kv_str(out, "align", align(c.align));
        }
        NodeKind::FootnoteDefinition(f) => {
            kv_str(out, "label", &f.label);
            kv_num(out, "number", f.number as u64);
            kv_num(out, "references", f.references as u64);
        }
        NodeKind::Link(l) | NodeKind::Image(l) => {
            kv_str(out, "url", &l.url);
            kv_str(out, "title", &l.title);
            kv_bool(out, "autolink", l.autolink);
        }
        NodeKind::FootnoteReference(r) => {
            kv_str(out, "label", &r.label);
            kv_num(out, "number", r.number as u64);
            kv_num(out, "index", r.index as u64);
        }
        NodeKind::Math(m) => {
            kv_bool(out, "display", m.display);
            let d = match m.delimiter {
                MathDelimiter::Dollar => "$",
                MathDelimiter::DoubleDollar => "$$",
                MathDelimiter::Paren => "\\(",
                MathDelimiter::Bracket => "\\[",
            };
            kv_str(out, "delimiter", d);
            kv_str(out, "tex", &m.tex);
        }
        _ => {}
    }
}

/// The tree as one line of JSON: every node is `{"type": ..., attributes..., "children": [...]}`
/// (`children` only when it has some). Attribute names follow the fields of [`NodeKind`].
pub fn to_json(doc: &Document) -> String {
    let mut out = String::new();
    for ev in doc.walk() {
        match ev {
            Event::Enter(id) => {
                if doc.prev_sibling(id).is_some() {
                    out.push(',');
                }
                out.push_str("{\"type\":\"");
                out.push_str(doc.kind(id).name());
                out.push('"');
                attrs(&mut out, doc.kind(id));
                if doc.first_child(id).is_some() {
                    out.push_str(",\"children\":[");
                }
            }
            Event::Exit(id) => {
                if doc.first_child(id).is_some() {
                    out.push(']');
                }
                out.push('}');
            }
        }
    }
    out.push('\n');
    out
}
