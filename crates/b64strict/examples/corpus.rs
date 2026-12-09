//! Writes the oracle corpus, one hex-encoded string per line, to the path given (or stdout).
//! research/b64strict/record.py feeds it to the real runtimes.
#[path = "../tests/common/corpus.rs"]
mod corpus;

use std::io::Write;

fn main() {
    let path = std::env::args().nth(1);
    let mut w: Box<dyn Write> = match path {
        Some(p) => Box::new(std::io::BufWriter::new(std::fs::File::create(p).expect("create"))),
        None => Box::new(std::io::BufWriter::new(std::io::stdout())),
    };
    for s in corpus::corpus() {
        for b in &s {
            write!(w, "{b:02x}").unwrap();
        }
        writeln!(w).unwrap();
    }
}
