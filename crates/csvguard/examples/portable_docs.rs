//! Write the documents `research/csvguard/portable.py` gives the real readers, to check the
//! portable profile against them rather than the models.
//!
//!     cargo run -q --release -p csvguard --example portable_docs -- FILE [MAX_LEN]
//!
//! FILE gets one JSON line per document: {"set", "doc", "table", "brk", "default",
//! "strict", "rule", "readers"}. `default`/`strict`: the document passes that profile, so
//! every real reader must read it as `table`. For a rule example, `readers` lists the
//! readers that must read it differently under the rule's profile.
#[path = "../tests/support/corpus.rs"]
mod corpus;

use csvguard::{FormatOptions, Profile, Rule, check, format, parse};
use std::io::Write;

fn json(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn line(set: &str, doc: &str, rule: Option<Rule>) -> String {
    let d = parse(doc.as_bytes());
    let table: Vec<String> = d
        .rows()
        .iter()
        .map(|r| format!("[{}]", r.iter().map(|v| json(std::str::from_utf8(v).unwrap())).collect::<Vec<_>>().join(",")))
        .collect();
    let brk = d.records.last().is_some_and(|r| r.line_break != csvguard::LineBreak::Eof);
    let ok = |strict| check(doc.as_bytes(), Profile { strict }).is_empty();
    let (rule, readers) = match rule {
        Some(r) => {
            (json(r.code()), format!("[{}]", r.readers().iter().map(|d| json(d.id())).collect::<Vec<_>>().join(",")))
        }
        None => ("null".into(), "null".into()),
    };
    format!(
        "{{\"set\":{},\"doc\":{},\"table\":[{}],\"brk\":{brk},\"default\":{},\"strict\":{},\"rule\":{rule},\"readers\":{readers}}}\n",
        json(set),
        json(doc),
        table.join(","),
        ok(false),
        ok(true)
    )
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: portable_docs FILE [MAX_LEN]");
    let max: usize = args.next().map_or(6, |s| s.parse().unwrap());
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let alphabet = ["a", ",", "\"", "\n", "\r", " ", "\t", "\\", ";", "\0", "é", "\u{feff}"];
    for doc in corpus::exhaustive(&alphabet, max, &[]) {
        if check(doc.as_bytes(), Profile::default()).is_empty() {
            out.write_all(line("exhaustive", &doc, None).as_bytes()).unwrap();
        }
    }
    let mut r = corpus::Rng::new(0x5EED);
    let mut n = 0;
    while n < 10_000 {
        let width = 1 + r.below(4);
        let rows: Vec<Vec<String>> = (0..1 + r.below(14))
            .map(|_| (0..width).map(|_| corpus::value(&mut r).replace(['\r', '\0'], "")).collect())
            .collect();
        let opts = FormatOptions { strict: n % 2 == 1, crlf: n % 3 == 0, pad: false };
        if let Ok(bytes) = format(&rows, opts) {
            out.write_all(line("format", std::str::from_utf8(&bytes).unwrap(), None).as_bytes()).unwrap();
            n += 1;
        }
    }
    // Tables that are awkward where a data chunk of pandas starts; those that break S02 alone
    // are its examples.
    let mut n = 0;
    while n < 64 {
        let doc = corpus::chunk_doc(&mut r);
        let found = check(doc.as_bytes(), Profile::default());
        if found.is_empty() {
            out.write_all(line("chunk", &doc, None).as_bytes()).unwrap();
            n += 1;
        } else if found.iter().all(|v| v.rule == Rule::S02) {
            out.write_all(line("example", &doc, Some(Rule::S02)).as_bytes()).unwrap();
        }
    }
    for rule in Rule::ALL {
        for ex in rule.examples() {
            if let Ok(doc) = std::str::from_utf8(ex) {
                out.write_all(line("example", doc, Some(rule)).as_bytes()).unwrap();
            }
        }
    }
    let big = format!("a,{}\n", "é".repeat(csvguard::portable::FIELD_LIMIT + 1));
    out.write_all(line("example", &big, Some(Rule::S01)).as_bytes()).unwrap();
}
