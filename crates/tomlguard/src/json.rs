//! JSON output: toml-test's tagged form, and a plain form.

use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use crate::{Table, Value};

/// toml-test's tagged JSON: tables are objects, arrays are arrays, every
/// scalar is `{"type": ..., "value": "..."}`.
pub fn tagged(t: &Table) -> String {
    let mut out = String::new();
    table(&mut out, t, true);
    out
}

/// Plain JSON: integers and floats as JSON numbers (`inf`/`nan` as strings),
/// date/times as RFC 3339 strings.
pub fn plain(t: &Table) -> String {
    let mut out = String::new();
    table(&mut out, t, false);
    out
}

fn table(out: &mut String, t: &Table, tag: bool) {
    out.push('{');
    for (i, (k, v)) in t.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        string(out, k);
        out.push(':');
        value(out, v, tag);
    }
    out.push('}');
}

/// Float text as toml-test expects it (`inf`, `-inf`, `nan`, else a decimal
/// that round-trips).
pub fn float_text(f: f64) -> String {
    if f.is_nan() {
        String::from("nan")
    } else if f.is_infinite() {
        String::from(if f > 0.0 { "inf" } else { "-inf" })
    } else {
        format!("{f:?}")
    }
}

fn value(out: &mut String, v: &Value, tag: bool) {
    let scalar = |out: &mut String, ty: &str, text: &str, quote_plain: bool| {
        if tag {
            out.push_str("{\"type\":\"");
            out.push_str(ty);
            out.push_str("\",\"value\":");
            string(out, text);
            out.push('}');
        } else if quote_plain {
            string(out, text);
        } else {
            out.push_str(text);
        }
    };
    match v {
        Value::String(s) => scalar(out, "string", s, true),
        Value::Integer(i) => scalar(out, "integer", &format!("{i}"), false),
        Value::Float(f) => {
            let text = float_text(*f);
            scalar(out, "float", &text, !f.is_finite())
        }
        Value::Boolean(b) => scalar(out, "bool", if *b { "true" } else { "false" }, false),
        Value::Datetime(d) => scalar(out, d.kind().name(), &format!("{d}"), true),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                value(out, x, tag);
            }
            out.push(']');
        }
        Value::Table(t) => table(out, t, tag),
    }
}

/// A JSON string literal.
pub fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
