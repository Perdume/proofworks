//! JSON renderings for the command line tool and for callers that pass results on (the
//! WASM module of the record checker app). Byte offsets are into the UTF-8 text; `chars`
//! offsets count Unicode scalar values, which is what JavaScript needs after
//! `Array.from(text)`.

use alloc::string::String;
use core::fmt::Write;

use crate::bytes::{Count, Trim};
use crate::check::Finding;
use crate::rules::{Limit, RuleSet};

/// Appends `s` as a JSON string, escaping as Python's `json.dumps(ensure_ascii=False)` does.
pub fn push_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `{"bytes":…,"chars":…,"lines":…,"unspecified":…}`
pub fn count(c: &Count) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{{\"bytes\":{},\"chars\":{},\"lines\":{},\"unspecified\":{}}}",
        c.bytes, c.chars, c.lines, c.unspecified
    );
    out
}

/// `{"cut":…,"kept":…,"total":…,"boundary":"sentence",…}`; `null` for a missing option.
pub fn trim(t: &Trim) -> String {
    let opt = |o: Option<usize>| match o {
        Some(n) => alloc::format!("{n}"),
        None => String::from("null"),
    };
    alloc::format!(
        "{{\"cut\":{},\"kept\":{},\"total\":{},\"boundary\":\"{}\",\"sentence\":{},\"word\":{},\"hard\":{}}}",
        t.cut,
        t.kept,
        t.total,
        t.boundary.as_str(),
        opt(t.sentence),
        opt(t.word),
        t.hard
    )
}

/// Offsets of a byte position in characters (Unicode scalar values) and in UTF-16 code
/// units (JavaScript string indices).
#[derive(Clone, Copy, Default)]
struct Pos {
    byte: usize,
    char: usize,
    utf16: usize,
}

impl Pos {
    /// Moves forward to byte `to` (a char boundary at or after `self.byte`).
    fn advance(self, text: &str, to: usize) -> Pos {
        let mut p = self;
        for c in text[p.byte..to].chars() {
            p.char += 1;
            p.utf16 += c.len_utf16();
        }
        p.byte = to;
        p
    }
}

/// One finding: byte span, character span, UTF-16 span (for JavaScript), the matched text
/// and the rule.
pub fn finding(text: &str, f: &Finding<'_>) -> String {
    let mut out = String::new();
    let a = Pos::default().advance(text, f.span.start);
    push_finding(&mut out, text, f, a, a.advance(text, f.span.end));
    out
}

fn push_finding(out: &mut String, text: &str, f: &Finding<'_>, a: Pos, b: Pos) {
    let _ = write!(
        out,
        "{{\"start\":{},\"end\":{},\"char_start\":{},\"char_end\":{},\"utf16_start\":{},\"utf16_end\":{},\"text\":",
        a.byte, b.byte, a.char, b.char, a.utf16, b.utf16
    );
    push_str(out, &text[f.span.clone()]);
    for (k, v) in [
        ("rule", f.rule_id),
        ("category", f.category),
        ("label", f.label),
        ("message", f.message),
        ("source", f.source),
    ] {
        let _ = write!(out, ",\"{k}\":");
        push_str(out, v);
    }
    out.push('}');
}

/// An array of findings. Offsets are computed in one pass over the text when the findings
/// are in order (as `check` returns them).
pub fn findings(text: &str, list: &[Finding<'_>]) -> String {
    let mut out = String::from("[");
    let mut at = Pos::default();
    for (i, f) in list.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if f.span.start < at.byte {
            at = Pos::default();
        }
        let a = at.advance(text, f.span.start);
        let b = a.advance(text, f.span.end);
        push_finding(&mut out, text, f, a, b);
        at = a;
    }
    out.push(']');
    out
}

/// One limit, with its byte value.
pub fn limit(l: &Limit) -> String {
    let mut out = String::from("{\"area\":");
    push_str(&mut out, &l.area);
    for (k, v) in [("group", &l.group), ("name", &l.name), ("per", &l.per), ("note", &l.note), ("page", &l.page)] {
        let _ = write!(out, ",\"{k}\":");
        push_str(&mut out, v);
    }
    match (l.chars, l.bytes()) {
        (Some(c), Some(b)) => {
            let _ = write!(out, ",\"chars\":{c},\"bytes\":{b}");
        }
        _ => out.push_str(",\"chars\":null,\"bytes\":null"),
    }
    out.push('}');
    out
}

/// The rule set's year, level, title, byte rule, limits, categories and areas (`RuleSet::areas`).
pub fn rule_set(set: &RuleSet) -> String {
    let mut out = String::new();
    let _ = write!(out, "{{\"year\":{},\"level\":\"{}\",\"title\":", set.year, set.level.as_str());
    push_str(&mut out, &set.title);
    let _ = write!(out, ",\"newline_bytes\":{},\"limits\":[", set.byte_rules.newline);
    for (i, l) in set.limits.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&limit(l));
    }
    out.push_str("],\"categories\":[");
    for (i, (id, label)) in set.categories().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        push_str(&mut out, id);
        out.push_str(",\"label\":");
        push_str(&mut out, label);
        out.push('}');
    }
    out.push_str("],\"areas\":[");
    for (i, a) in set.areas().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_str(&mut out, a);
    }
    out.push_str("]}");
    out
}
