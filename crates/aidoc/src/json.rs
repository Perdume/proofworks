//! JSON for the page and the CLI (`aidoc show --json`): the options object it
//! reads and the description it writes. No dependencies: the options are read
//! with `docxwrite`'s JSON parser, the output is written by hand.

use crate::form::{Form, Notes};
use crate::model::Doc;
use crate::{Finding, Input, Options, Summary};
use alloc::string::String;
use core::fmt::Write;
use docxwrite::json::Value;

/// A JSON string literal (control characters and U+2028/2029 escaped).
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

/// Options from `{"form":"report","input":"md","end_mark":true,"link_urls":true,"title":"…"}`;
/// anything missing or malformed keeps its default.
pub fn options(text: &str) -> Options {
    let mut o = Options::default();
    let Ok(v) = docxwrite::json::parse(text.as_bytes()) else {
        return o;
    };
    if let Some(Value::String(f)) = v.get("form") {
        o.form = Form::from_name(f).unwrap_or_default();
    }
    if let Some(Value::String(i)) = v.get("input") {
        o.input = match i.as_str() {
            "md" | "markdown" => Input::Markdown,
            "html" => Input::Html,
            _ => Input::Auto,
        };
    }
    if let Some(Value::Bool(b)) = v.get("end_mark") {
        o.end_mark = *b;
    }
    if let Some(Value::Bool(b)) = v.get("link_urls") {
        o.link_urls = *b;
    }
    if let Some(Value::Bool(b)) = v.get("fix_notation") {
        o.fix_notation = *b;
    }
    if let Some(Value::String(t)) = v.get("title") {
        o.title = t.clone();
    }
    o
}

/// The description of a converted answer.
pub fn meta(
    doc: &Doc,
    notes: &Notes,
    s: &Summary,
    preview: &str,
    text: &str,
    found: &[Finding],
    opts: &Options,
) -> String {
    let mut o = String::with_capacity(preview.len() + text.len() + 512);
    let _ = write!(
        o,
        "{{\"form\":\"{}\",\"title\":{},\"file\":{},\"summary\":{{\"headings\":{},\"paragraphs\":{},\"lists\":{},\
\"items\":{},\"tables\":{},\"cells\":{},\"code_blocks\":{},\"quotes\":{},\"links\":{},\"characters\":{},\
\"markdown_marks\":{}}},\"notes\":{{\"levels_fixed\":{},\"headings_to_items\":{},\"too_deep\":{},\"end_mark\":{},\
\"title_heading\":{},\"numbers_dropped\":{},\"lines_to_items\":{}}},",
        opts.form.name(),
        string(&doc.title),
        string(&crate::file_stem(&doc.title)),
        s.headings,
        s.paragraphs,
        s.lists,
        s.items,
        s.tables,
        s.cells,
        s.code_blocks,
        s.quotes,
        s.links,
        s.characters,
        s.markdown_marks,
        notes.levels_fixed,
        notes.headings_to_items,
        notes.too_deep,
        notes.end_mark,
        notes.title_heading,
        notes.numbers_dropped,
        notes.lines_to_items,
    );
    o.push_str("\"fixes\":[");
    for (k, f) in notes.fixes.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"rule\":\"{}\",\"before\":{},\"after\":{}}}",
            f.rule,
            string(&f.before),
            string(&f.after)
        );
    }
    o.push_str("],\"check\":[");
    for (k, f) in found.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"rule\":\"{}\",\"advice\":{},\"line\":{},\"message\":{},\"text\":{},\"fix\":{}}}",
            f.rule,
            f.advice,
            f.line,
            string(&f.message),
            string(&f.text),
            f.fix.as_deref().map_or(String::from("null"), string)
        );
    }
    let _ = write!(
        o,
        "],\"preview\":{},\"text\":{}}}",
        string(preview),
        string(text)
    );
    o
}
