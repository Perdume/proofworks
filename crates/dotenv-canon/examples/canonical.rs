//! Write canonical files for the real-loader soundness check of `make verify-full`.
//!
//!     cargo run --release --example canonical -- DIR
//!
//! DIR gets c-<i>.env files, INDEX, and expected.jsonl (one {"file", "vars"} per file):
//! random sentences of the portable grammar that the strict parser accepts, and the
//! formatter's output for recorded corpus files (with the six loaders' consensus, and with
//! each loader's own reading). research/dotenv-canon/canonical.py runs the real loaders on
//! them and requires every one to read exactly `vars`.
#[path = "../tests/support/mod.rs"]
mod support;

use std::collections::BTreeSet;
use std::fmt::Write;

use dotenv_canon::{Dialect, Loader, format, parse};
use support::conformance::json_str;
use support::corpus::{self, Rng};
use support::files;

fn main() {
    let dir = std::env::args().nth(1).expect("usage: canonical DIR");
    std::fs::create_dir_all(&dir).unwrap();
    let mut loader = Loader::new();
    let mut texts: BTreeSet<String> = BTreeSet::new();
    let mut rng = Rng(0xca70_1ca1);
    let mut random = 0;
    while random < 30_000 {
        let s = files::sentence(&mut rng);
        if parse(&s).is_ok() && texts.insert(s) {
            random += 1;
        }
    }
    let mut formatted = 0;
    for fam in corpus::families() {
        for (i, text) in fam.cases.iter().enumerate() {
            for from in [None, Some(Dialect::ALL[i % 6])] {
                if let Ok(f) = format(&mut loader, text, from) {
                    if texts.insert(f.text) {
                        formatted += 1;
                    }
                }
            }
        }
    }
    let mut index = String::new();
    let mut expected = String::new();
    for (i, t) in texts.iter().enumerate() {
        let name = format!("c-{i}.env");
        std::fs::write(format!("{dir}/{name}"), t).unwrap();
        writeln!(index, "{name}").unwrap();
        let vars: Vec<String> =
            parse(t).unwrap().to_map().iter().map(|(k, v)| format!("{}:{}", json_str(k), json_str(v))).collect();
        writeln!(expected, "{{\"file\":{},\"vars\":{{{}}}}}", json_str(&name), vars.join(",")).unwrap();
    }
    std::fs::write(format!("{dir}/INDEX"), index).unwrap();
    std::fs::write(format!("{dir}/expected.jsonl"), expected).unwrap();
    eprintln!(
        "wrote {} canonical files to {dir} ({random} random sentences, {formatted} formatter outputs)",
        texts.len()
    );
}
