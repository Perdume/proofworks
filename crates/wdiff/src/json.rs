//! JSON rendering of a [`Diff`] for the command line tool and for WASM callers. Offsets are
//! given twice: UTF-8 bytes (`a`, `b`) for Rust, and UTF-16 code units (`a16`, `b16`) for
//! JavaScript strings. Lines (`a_line`, `b_line`) count from 1.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::{Class, Diff, Hunk};

/// Byte offset → UTF-16 offset and line number, with checkpoints every 256 bytes.
pub struct Offsets<'a> {
    text: &'a str,
    /// (byte, utf16, line) at character boundaries.
    marks: Vec<(usize, usize, usize)>,
}

impl<'a> Offsets<'a> {
    pub fn new(text: &'a str) -> Offsets<'a> {
        let mut marks = Vec::with_capacity(text.len() / 256 + 2);
        let (mut u16s, mut line, mut last) = (0usize, 1usize, 0usize);
        marks.push((0, 0, 1));
        for (i, c) in text.char_indices() {
            if i >= last + 256 {
                marks.push((i, u16s, line));
                last = i;
            }
            u16s += c.len_utf16();
            if c == '\n' {
                line += 1;
            }
        }
        Offsets { text, marks }
    }

    /// UTF-16 offset and line of byte offset `pos` (a character boundary).
    pub fn at(&self, pos: usize) -> (usize, usize) {
        let k = self.marks.partition_point(|m| m.0 <= pos) - 1;
        let (b, mut u, mut line) = self.marks[k];
        for c in self.text[b..pos].chars() {
            u += c.len_utf16();
            if c == '\n' {
                line += 1;
            }
        }
        (u, line)
    }

    pub fn utf16(&self, pos: usize) -> usize {
        self.at(pos).0
    }

    pub fn line(&self, pos: usize) -> usize {
        self.at(pos).1
    }
}

pub fn escape(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn range(out: &mut String, r: &core::ops::Range<usize>) {
    let _ = write!(out, "[{},{}]", r.start, r.end);
}

fn range16(out: &mut String, o: &Offsets, r: &core::ops::Range<usize>) {
    let s = o.utf16(r.start);
    let e = if r.is_empty() { s } else { o.utf16(r.end) };
    let _ = write!(out, "[{},{}]", s, e);
}

fn hunk(out: &mut String, a: &str, oa: &Offsets, ob: &Offsets, h: &Hunk) {
    let _ = write!(out, "{{\"kind\":\"{}\",\"class\":\"{}\",\"label\":", h.kind.name(), h.class.name());
    escape(out, h.class.label_ko());
    out.push_str(",\"a\":");
    range(out, &h.a_range);
    out.push_str(",\"b\":");
    range(out, &h.b_range);
    out.push_str(",\"a16\":");
    range16(out, oa, &h.a_range);
    out.push_str(",\"b16\":");
    range16(out, ob, &h.b_range);
    let _ = write!(out, ",\"a_line\":{},\"b_line\":{},\"old\":", oa.line(h.a_range.start), ob.line(h.b_range.start));
    escape(out, &a[h.a_range.clone()]);
    out.push_str(",\"new\":");
    escape(out, &h.new);
    out.push_str(",\"parts\":[");
    for (k, p) in h.parts.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        out.push_str("{\"a\":");
        range(out, &p.a_range);
        out.push_str(",\"b\":");
        range(out, &p.b_range);
        out.push_str(",\"a16\":");
        range16(out, oa, &p.a_range);
        out.push_str(",\"b16\":");
        range16(out, ob, &p.b_range);
        out.push('}');
    }
    out.push_str("],\"pair\":");
    match h.pair {
        Some(p) => {
            let _ = write!(out, "{}", p);
        }
        None => out.push_str("null"),
    }
    out.push('}');
}

/// `{"stats":{...},"hunks":[...]}`.
pub fn diff_json(a: &str, b: &str, d: &Diff) -> String {
    let oa = Offsets::new(a);
    let ob = Offsets::new(b);
    let mut out = String::with_capacity(256 + d.hunks.len() * 200);
    out.push_str("{\"stats\":");
    stats_json(&mut out, d);
    out.push_str(",\"hunks\":[");
    for (k, h) in d.hunks.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        hunk(&mut out, a, &oa, &ob, h);
    }
    out.push_str("]}");
    out
}

fn stats_json(out: &mut String, d: &Diff) {
    let s = d.stats();
    let _ = write!(
        out,
        "{{\"changes\":{},\"insert\":{},\"delete\":{},\"replace\":{},\"move\":{}",
        s.changes, s.inserts, s.deletes, s.replaces, s.moves
    );
    for c in Class::ALL {
        let _ = write!(out, ",\"{}\":{}", c.name(), s.count(c));
    }
    let _ = write!(
        out,
        ",\"a_paragraphs\":{},\"b_paragraphs\":{},\"a_chars\":{},\"b_chars\":{},\"a_changed_chars\":{},\"b_changed_chars\":{},\"ignored_space\":{},\"ignored_format\":{}}}",
        s.a_paragraphs,
        s.b_paragraphs,
        s.a_chars,
        s.b_chars,
        s.a_changed_chars,
        s.b_changed_chars,
        s.ignored_space,
        s.ignored_format
    );
}
