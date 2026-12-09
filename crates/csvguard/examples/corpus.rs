//! Write the generated corpus for the research recorder.
//!
//!     cargo run -q --release -p csvguard --example corpus -- FILE
//!
//! FILE gets every document as `<family> <index> <byte length>\n<bytes>`, in record order.
#[path = "../tests/support/corpus.rs"]
mod corpus;

use std::io::Write;

fn main() {
    let path = std::env::args().nth(1).expect("usage: corpus FILE");
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    for fam in corpus::families() {
        for (i, doc) in fam.docs.iter().enumerate() {
            writeln!(out, "{} {} {}", fam.name, i, doc.len()).unwrap();
            out.write_all(doc.as_bytes()).unwrap();
        }
    }
}
