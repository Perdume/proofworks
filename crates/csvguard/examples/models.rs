//! Run one model over a stream of documents, printing what the oracles print.
//!
//!     cargo run -q --release -p csvguard --example models -- DIALECT < STREAM
//!
//! STREAM is a sequence of `<byte length>\n<bytes>` documents (research/csvguard/run.py
//! frames them); the output is one JSON line per document, {"rows": [...], "err": ...}.
use std::io::{Read, Write};

fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn main() {
    let d = std::env::args().nth(1).and_then(|a| csvguard::Dialect::from_id(&a)).expect("usage: models DIALECT");
    let mut data = Vec::new();
    std::io::stdin().read_to_end(&mut data).unwrap();
    let mut out = String::new();
    let mut i = 0;
    while i < data.len() {
        let nl = i + data[i..].iter().position(|&b| b == b'\n').unwrap();
        let n: usize = std::str::from_utf8(&data[i..nl]).unwrap().parse().unwrap();
        let doc = std::str::from_utf8(&data[nl + 1..nl + 1 + n]).expect("UTF-8 document");
        i = nl + 1 + n;
        let r = d.read(doc);
        out.push_str("{\"rows\":[");
        for (ri, row) in r.rows.iter().enumerate() {
            if ri > 0 {
                out.push(',');
            }
            out.push('[');
            for (fi, f) in row.iter().enumerate() {
                if fi > 0 {
                    out.push(',');
                }
                match f {
                    Some(s) => json_str(s, &mut out),
                    None => out.push_str("null"),
                }
            }
            out.push(']');
        }
        out.push_str("],\"err\":");
        match &r.error {
            Some(e) => json_str(e, &mut out),
            None => out.push_str("null"),
        }
        out.push_str("}\n");
    }
    std::io::stdout().write_all(out.as_bytes()).unwrap();
}
