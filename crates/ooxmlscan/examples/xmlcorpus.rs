//! Write the expat-differential corpus: one document per record as
//! `<len>\n<bytes>`, plus ooxmlscan's canonical events for each (for diffing).
//!
//!     cargo run --example xmlcorpus -- <count> <docs-out> [<canonical-out>]
#[path = "../tests/support/xmlgen.rs"]
mod xmlgen;

use std::io::Write;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n: u64 = a.first().and_then(|s| s.parse().ok()).expect("count");
    let mut docs = std::io::BufWriter::new(std::fs::File::create(&a[1]).unwrap());
    let mut canon = a.get(2).map(|p| std::io::BufWriter::new(std::fs::File::create(p).unwrap()));
    for i in 0..n {
        let d = xmlgen::doc(i);
        write!(docs, "{}\n{}", d.len(), d).unwrap();
        if let Some(c) = canon.as_mut() {
            let s = xmlgen::canonical(&d);
            write!(c, "{}\n{}", s.len(), s).unwrap();
        }
    }
}
