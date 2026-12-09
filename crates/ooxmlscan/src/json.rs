//! Minimal JSON writing for reports (no parser, no dependencies).

use crate::report::{ALL_PLACES, Report};
use alloc::format;
use alloc::string::String;

/// Append `s` as a JSON string literal.
pub fn push_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn kv_str(out: &mut String, k: &str, v: &str) {
    push_str(out, k);
    out.push(':');
    push_str(out, v);
}

/// The report as JSON. With `texts`, every text item is included.
pub fn report(r: &Report, texts: bool) -> String {
    let mut o = String::with_capacity(4096);
    o.push('{');
    kv_str(&mut o, "kind", r.kind.id());
    o.push_str(",\"sheets\":[");
    for (i, s) in r.sheets.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push('{');
        kv_str(&mut o, "name", &s.name);
        o.push(',');
        kv_str(&mut o, "state", &s.state);
        o.push(',');
        kv_str(&mut o, "part", &s.part);
        o.push_str(&format!(",\"worksheet\":{},\"cells\":{}}}", s.worksheet, s.cells));
    }
    o.push_str("],\"findings\":[");
    for (i, f) in r.findings.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push('{');
        kv_str(&mut o, "place", f.place.id());
        o.push(',');
        kv_str(&mut o, "group", f.place.group().id());
        o.push(',');
        kv_str(&mut o, "label", f.place.label_ko());
        o.push_str(&format!(",\"hidden\":{},", f.place.is_hidden()));
        kv_str(&mut o, "part", &f.part);
        o.push_str(",\"sheet\":");
        match &f.sheet {
            Some(s) => push_str(&mut o, s),
            None => o.push_str("null"),
        }
        o.push_str(&format!(",\"count\":{},", f.count));
        kv_str(&mut o, "summary", &f.summary);
        o.push_str(",\"examples\":[");
        for (j, e) in f.examples.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            push_str(&mut o, e);
        }
        o.push_str("],");
        kv_str(&mut o, "action", f.action.id());
        o.push('}');
    }
    o.push_str("],\"notes\":[");
    for (i, n) in r.notes.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        push_str(&mut o, n);
    }
    o.push(']');
    if texts {
        o.push_str(",\"texts\":[");
        for (i, t) in r.texts.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push('{');
            kv_str(&mut o, "place", t.place.id());
            o.push_str(",\"finding\":");
            match t.finding {
                Some(f) => o.push_str(&format!("{f}")),
                None => o.push_str("null"),
            }
            o.push(',');
            kv_str(&mut o, "location", &r.location(t));
            o.push(',');
            kv_str(&mut o, "context", &t.context);
            o.push(',');
            kv_str(&mut o, "text", &t.text);
            o.push('}');
        }
        o.push(']');
    }
    o.push_str(",\"places\":{");
    let mut first = true;
    for p in ALL_PLACES {
        if first {
            first = false;
        } else {
            o.push(',');
        }
        push_str(&mut o, p.id());
        o.push_str(":{");
        kv_str(&mut o, "label", p.label_ko());
        o.push(',');
        kv_str(&mut o, "explain", p.explain_ko());
        o.push(',');
        kv_str(&mut o, "group", p.group().id());
        o.push('}');
    }
    o.push_str("}}");
    o
}
