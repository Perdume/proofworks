//! Run the `Cookie`-header models on a corpus file (one hex header per line)
//! and write one JSON line per header, in the oracle harness format, so that
//! `research/cookieguard/oracles/record.py diff` can compare them with the
//! real parsers.
//!
//!     cargo run --release -p cookieguard --example models -- corpus.hex OUTDIR
use std::fmt::Write as _;

use cookieguard::models::{Model, Output};

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

fn main() {
    let mut args = std::env::args().skip(1);
    let corpus = args.next().expect("usage: models <corpus.hex> <outdir> [model...]");
    let outdir = args.next().expect("usage: models <corpus.hex> <outdir> [model...]");
    let only: Vec<String> = args.collect();
    let text = std::fs::read_to_string(corpus).unwrap();
    let headers: Vec<Vec<u8>> = text
        .lines()
        .map(|l| (0..l.len()).step_by(2).map(|i| u8::from_str_radix(&l[i..i + 2], 16).unwrap()).collect())
        .collect();
    for m in Model::ALL {
        if !only.is_empty() && !only.iter().any(|o| o == m.id()) {
            continue;
        }
        let mut s = String::new();
        for h in &headers {
            match m.parse(h) {
                Output::Err(e) => {
                    let _ = writeln!(s, "{{\"err\":\"{e}\"}}");
                }
                Output::Ok(pairs) => {
                    let items: Vec<String> = pairs
                        .iter()
                        .map(|(n, v)| match v {
                            Some(v) => format!("[\"{}\",\"{}\"]", hex(n), hex(v)),
                            None => format!("[\"{}\",null]", hex(n)),
                        })
                        .collect();
                    let _ = writeln!(s, "{{\"ok\":[{}]}}", items.join(","));
                }
            }
        }
        std::fs::write(format!("{outdir}/{}.jsonl", m.id()), s).unwrap();
    }
}
