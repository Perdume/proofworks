//! JSON rendering of [`Corpus::pairs`] for the command line tool and for WASM callers.
//!
//! Offsets are given twice: UTF-8 bytes (`a`, `b`) for Rust, and UTF-16 code units (`a16`,
//! `b16`) for JavaScript strings; lines (`a_line`, `b_line`) count from 1.
//!
//! ```text
//! {"options":{"k":12,"w":8,"guarantee":19,"min_shared":2,"fold_case":true,"fold_width":true,
//!             "unicode":"15.1.0"},
//!  "docs":[{"id":"a.txt","chars":2191,"own_chars":2150,"fingerprints":332}, …],
//!  "pairs":[{"a":0,"b":3,"shared_fingerprints":14,"shared_chars":120,"shared_a":120,
//!            "shared_b":120,"len_a":2150,"len_b":2210,"score_a":0.0558,"score_b":0.0543,
//!            "via":null,"also_in":0,
//!            "spans":[{"chars":120,"a":[310,668],"b":[5012,5370],"a16":[120,248],
//!                      "b16":[1801,1929],"a_line":4,"b_line":12,"a_norm":[100,220],
//!                      "b_norm":[1650,1770]}]}, …]}
//! ```

use crate::{Corpus, Pair};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// Byte offset → UTF-16 offset and line number, with checkpoints every 256 bytes.
pub struct Offsets<'a> {
    text: &'a str,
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
}

/// `s` as a JSON string literal (quotes, backslashes, control characters, DEL, U+2028 and
/// U+2029 escaped, so a line is always one value).
pub fn escape(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The report object: options, documents and pairs (see the module documentation).
pub fn report(corpus: &Corpus, pairs: &[Pair], min_shared: usize) -> String {
    let o = corpus.options();
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"options\":{{\"k\":{},\"w\":{},\"guarantee\":{},\"min_shared\":{},\"fold_case\":{},\"fold_width\":{},\"unicode\":\"{}\"}},\"docs\":[",
        o.k,
        o.w,
        o.guarantee(),
        min_shared.max(1),
        o.fold_case,
        o.fold_width,
        crate::UNICODE_VERSION
    );
    for i in 0..corpus.len() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"id\":");
        escape(&mut s, corpus.id(i));
        let _ = write!(
            s,
            ",\"chars\":{},\"own_chars\":{},\"fingerprints\":{}}}",
            corpus.normalized_len(i),
            corpus.own_len(i),
            corpus.fingerprints(i).len()
        );
    }
    s.push_str("],\"pairs\":[");
    let offs: Vec<Offsets> = (0..corpus.len()).map(|i| Offsets::new(corpus.text(i))).collect();
    for (n, p) in pairs.iter().enumerate() {
        if n > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"a\":{},\"b\":{},\"shared_fingerprints\":{},\"shared_chars\":{},\"shared_a\":{},\"shared_b\":{},\"len_a\":{},\"len_b\":{},\"score_a\":{:.4},\"score_b\":{:.4},\"via\":",
            p.a,
            p.b,
            p.shared_fingerprints,
            p.shared_chars,
            p.shared_a,
            p.shared_b,
            p.len_a,
            p.len_b,
            p.score_a(),
            p.score_b()
        );
        match p.via {
            Some(v) => {
                let _ = write!(s, "{v}");
            }
            None => s.push_str("null"),
        }
        let _ = write!(s, ",\"also_in\":{},\"spans\":[", p.also_in);
        for (m, sp) in p.spans.iter().enumerate() {
            if m > 0 {
                s.push(',');
            }
            let (oa, ob) = (&offs[p.a], &offs[p.b]);
            let ((a16s, a_line), (a16e, _)) = (oa.at(sp.a.start), oa.at(sp.a.end));
            let ((b16s, b_line), (b16e, _)) = (ob.at(sp.b.start), ob.at(sp.b.end));
            let _ = write!(
                s,
                "{{\"chars\":{},\"a\":[{},{}],\"b\":[{},{}],\"a16\":[{},{}],\"b16\":[{},{}],\"a_line\":{},\"b_line\":{},\"a_norm\":[{},{}],\"b_norm\":[{},{}]}}",
                sp.len(),
                sp.a.start,
                sp.a.end,
                sp.b.start,
                sp.b.end,
                a16s,
                a16e,
                b16s,
                b16e,
                a_line,
                b_line,
                sp.a_norm.start,
                sp.a_norm.end,
                sp.b_norm.start,
                sp.b_norm.end
            );
        }
        s.push_str("]}");
    }
    s.push_str("]}");
    s
}
