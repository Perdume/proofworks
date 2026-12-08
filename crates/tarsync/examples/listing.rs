//! tarsync as an oracle: reads archive paths on stdin, prints per line
//! `ACCEPT <digest> <archive-id> <mtimes>` or `REJECT <code> <archive-id>`.
//! `--policy strict` (default ambiguity: the soundness claim is about the
//! ambiguity rules; policy rules only reject more).
#[path = "../tests/common/mod.rs"]
mod common;
use std::io::{BufRead, Write};

fn main() {
    let strict = std::env::args().any(|a| a == "strict");
    let pol = if strict { tarsync::Policy::STRICT } else { tarsync::Policy::AMBIGUITY_ONLY };
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    for line in std::io::stdin().lock().lines() {
        let p = line.unwrap();
        let a = std::fs::read(&p).unwrap();
        let id = common::archive_id(&a);
        match tarsync::verify_with(&a, pol) {
            Ok(c) => {
                writeln!(out, "ACCEPT {} {id} {}", common::digest(&common::listing_text(&a, &c)), common::mtimes(&c)).unwrap()
            }
            Err(e) => writeln!(out, "REJECT {} {id}", e.rule.code()).unwrap(),
        }
    }
}
