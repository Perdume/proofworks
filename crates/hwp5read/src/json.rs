//! JSON output (hand-written, no dependencies).

use alloc::string::String;
use core::fmt::Write;

use crate::{Block, Document, MarginKind, NoteKind, Pages, Para, Run, Side};

fn esc(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn run(out: &mut String, r: &Run) {
    out.push_str("{\"text\":");
    esc(out, &r.text);
    for (k, v) in [
        ("bold", r.bold),
        ("italic", r.italic),
        ("underline", r.underline),
        ("strike", r.strike),
        ("superscript", r.superscript),
        ("subscript", r.subscript),
    ] {
        if v {
            let _ = write!(out, ",\"{k}\":true");
        }
    }
    let _ = write!(out, ",\"size\":{}", r.size);
    if !r.font.is_empty() {
        out.push_str(",\"font\":");
        esc(out, &r.font);
    }
    out.push('}');
}

fn para(out: &mut String, p: &Para) {
    let _ = write!(out, "{{\"type\":\"para\",\"style_level\":{},\"list_label\":", p.style_level);
    esc(out, &p.list_label);
    out.push_str(",\"text\":");
    esc(out, &p.text);
    let _ = write!(out, ",\"align\":\"{}\",\"style\":", p.align.name());
    esc(out, &p.style);
    out.push_str(",\"runs\":[");
    for (k, r) in p.runs.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        run(out, r);
    }
    out.push_str("]}");
}

fn blocks(out: &mut String, bs: &[Block]) {
    out.push('[');
    for (k, b) in bs.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        block(out, b);
    }
    out.push(']');
}

fn block(out: &mut String, b: &Block) {
    match b {
        Block::Para(p) => para(out, p),
        Block::Table(t) => {
            out.push_str("{\"type\":\"table\",\"rows\":[");
            for (k, row) in t.rows.iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                out.push('[');
                for (j, c) in row.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    esc(out, c);
                }
                out.push(']');
            }
            out.push_str("],\"cells\":[");
            for (k, c) in t.cells.iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                let _ = write!(
                    out,
                    "{{\"row\":{},\"col\":{},\"row_span\":{},\"col_span\":{},\"blocks\":",
                    c.row, c.col, c.row_span, c.col_span
                );
                blocks(out, &c.blocks);
                out.push('}');
            }
            out.push_str("],\"caption\":");
            blocks(out, &t.caption);
            let side = match t.caption_side {
                Side::Left => "left",
                Side::Right => "right",
                Side::Top => "top",
                Side::Bottom => "bottom",
            };
            let _ = write!(out, ",\"caption_side\":\"{side}\"}}");
        }
        Block::Note(n) => {
            let kind = match n.kind {
                NoteKind::Footnote => "footnote",
                NoteKind::Endnote => "endnote",
            };
            let _ = write!(out, "{{\"type\":\"note\",\"kind\":\"{kind}\",\"label\":");
            esc(out, &n.label);
            out.push_str(",\"text\":");
            esc(out, &n.text);
            out.push_str(",\"blocks\":");
            blocks(out, &n.blocks);
            out.push('}');
        }
        Block::HeaderFooter(h) => {
            let kind = match h.kind {
                MarginKind::Header => "header",
                MarginKind::Footer => "footer",
            };
            let pages = match h.pages {
                Pages::Both => "both",
                Pages::Even => "even",
                Pages::Odd => "odd",
            };
            let _ = write!(out, "{{\"type\":\"{kind}\",\"pages\":\"{pages}\",\"blocks\":");
            blocks(out, &h.blocks);
            out.push('}');
        }
        Block::Image(i) => {
            let _ = write!(out, "{{\"type\":\"image\",\"bin_id\":{},\"name\":", i.bin_id);
            esc(out, &i.name);
            let _ = write!(out, ",\"linked\":{},\"width\":{},\"height\":{},\"alt\":", i.linked, i.width, i.height);
            esc(out, &i.alt);
            out.push('}');
        }
    }
}

pub fn document(d: &Document) -> String {
    let mut out = String::new();
    let v = d.info.version;
    let _ = write!(
        out,
        "{{\"version\":\"{}.{}.{}.{}\",\"compressed\":{},\"sections\":{},\"bin_data\":[",
        v[0], v[1], v[2], v[3], d.info.compressed, d.info.sections
    );
    for (k, (id, name)) in d.info.bin_data.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"id\":{id},\"name\":");
        esc(&mut out, name);
        out.push('}');
    }
    let s = &d.stats;
    let _ = write!(
        out,
        "],\"stats\":{{\"paragraphs\":{},\"tables\":{},\"images\":{},\"notes\":{},\"headers_footers\":{},\"text_boxes\":{},\"skipped\":{}}},\"warnings\":[",
        s.paragraphs, s.tables, s.images, s.notes, s.headers_footers, s.text_boxes, s.skipped
    );
    for (k, w) in d.warnings.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"code\":\"{}\",\"count\":{},\"message\":", w.code, w.count);
        esc(&mut out, &w.message);
        out.push('}');
    }
    out.push_str("],\"blocks\":");
    blocks(&mut out, &d.blocks);
    out.push('}');
    out
}
