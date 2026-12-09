//! Writes each model's result on every corpus string to DIR/<model>.txt (one line per string:
//! lowercase hex or E), for comparing with the real runtimes line by line.
#[path = "../tests/common/corpus.rs"]
mod corpus;

use b64strict::model::Model;
use std::io::Write;

fn main() {
    let dir = std::env::args().nth(1).expect("usage: models DIR [model...]");
    let only: Vec<String> = std::env::args().skip(2).collect();
    let cases = corpus::corpus();
    for m in Model::ALL {
        if !only.is_empty() && !only.iter().any(|o| o == m.name()) {
            continue;
        }
        let f = std::fs::File::create(format!("{dir}/{}.txt", m.name())).expect("create");
        let mut w = std::io::BufWriter::new(f);
        for s in &cases {
            writeln!(w, "{}", corpus::result_line(&m.decode(s))).unwrap();
        }
    }
}
