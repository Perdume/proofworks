//! The change list as CSV for Excel: UTF-8 with a byte order mark (so Korean Excel reads
//! it), CRLF line ends, every field quoted when it needs to be; a field that a spreadsheet
//! would run as a formula (`=`, `+`, `-`, `@` not followed by a number) gets a leading `'`.

use crate::{Comparison, Kind};

fn field(out: &mut String, s: &str) {
    let numberish = {
        let t = s.trim_start_matches(['+', '-']);
        !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '%'))
    };
    let formula = s.starts_with(['=', '@', '\t', '\r']) || (s.starts_with(['+', '-']) && !numberish);
    let s = if formula { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        out.push('"');
        out.push_str(&s.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(&s);
    }
}

fn row(out: &mut String, fields: &[&str]) {
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        field(out, f);
    }
    out.push_str("\r\n");
}

pub fn changes(c: &Comparison) -> Vec<u8> {
    let mut out = String::from("\u{FEFF}");
    row(
        &mut out,
        &["번호", "종류", "분류", "꼭 확인", "위치", "옮기기 전 위치", "바뀌기 전", "바뀐 뒤", "앞 문맥", "뒤 문맥"],
    );
    for ch in &c.changes {
        let n = ch.n.to_string();
        let old = if ch.kind == Kind::Insert { "" } else { ch.old.trim_matches('\n') };
        let new = if ch.kind == Kind::Delete { "" } else { ch.new.trim_matches('\n') };
        row(
            &mut out,
            &[
                &n,
                ch.kind_ko(),
                ch.label_ko(),
                if ch.is_key() { "예" } else { "" },
                &ch.where_ko,
                ch.from_ko.as_deref().unwrap_or(""),
                old,
                new,
                &ch.before,
                &ch.after,
            ],
        );
    }
    out.into_bytes()
}
