//! JSON for the report (the WASM API and `zipfix --json`), and a reader for
//! the flat options object. No dependencies, so a few lines by hand.

use crate::{Action, Item, Options, Report, Target};
use std::fmt::Write;

/// A JSON string literal (control characters, U+2028/2029 escaped).
pub fn string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn item(i: &Item) -> String {
    let notes: Vec<String> = i.notes.iter().map(|n| string(&n.id())).collect();
    format!(
        "{{\"index\":{},\"raw\":\"{}\",\"source\":\"{}\",\"read\":{},\"seen_elsewhere\":{},\"name\":{},\"name_hex\":\"{}\",\"action\":\"{}\",\"notes\":[{}],\"dir\":{},\"size\":{},\"encrypted\":{}}}",
        i.index,
        hex(&i.raw),
        i.source.id(),
        string(&i.read),
        string(&i.seen_elsewhere),
        string(&i.name),
        hex(&i.name_bytes),
        match i.action {
            Action::Keep => "keep",
            Action::Rename => "rename",
            Action::Drop => "drop",
        },
        notes.join(","),
        i.is_dir,
        i.size,
        i.encrypted
    )
}

/// The whole report as one JSON object.
pub fn report(r: &Report) -> String {
    let items: Vec<String> = r.items.iter().map(item).collect();
    format!(
        "{{\"origin\":\"{}\",\"entries\":{},\"renamed\":{},\"dropped\":{},\"garbled\":{},\"decomposed\":{},\"encrypted\":{},\"clean\":{},\"items\":[{}]}}",
        r.origin.id(),
        r.items.len(),
        r.renamed,
        r.dropped,
        r.garbled,
        r.decomposed,
        r.encrypted,
        r.clean,
        items.join(",")
    )
}

/// Options from a flat JSON object such as
/// `{"target":"cp949","drop_junk":false,"windows_safe":true}`. Unknown keys
/// are ignored; anything unreadable leaves the default.
pub fn options(s: &str) -> Options {
    let mut o = Options::default();
    let val = |key: &str| -> Option<&str> {
        let k = format!("\"{key}\"");
        let at = s.find(&k)? + k.len();
        let rest = s[at..].trim_start().strip_prefix(':')?.trim_start();
        let end = rest.find([',', '}']).unwrap_or(rest.len());
        Some(rest[..end].trim().trim_matches('"'))
    };
    if val("target") == Some("cp949") {
        o.target = Target::Cp949;
    }
    if val("drop_junk") == Some("false") {
        o.drop_junk = false;
    }
    if val("windows_safe") == Some("false") {
        o.windows_safe = false;
    }
    o
}
