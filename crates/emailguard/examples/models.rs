//! Run every model on a hex corpus and write DIR/<model>.jsonl in the oracle
//! format ({"a": hex} accepted, {"r": 1} rejected, {"u": 1} not modeled).
//!
//!     cargo run --release -p emailguard --example models -- corpus.hex DIR
use emailguard::models::{Model, Reading};

fn unhex(s: &str) -> String {
    let b: Vec<u8> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect();
    String::from_utf8(b).unwrap()
}

fn main() {
    let mut a = std::env::args().skip(1);
    let (corpus, dir) = (a.next().expect("corpus"), a.next().expect("dir"));
    let inputs: Vec<String> = std::fs::read_to_string(corpus).unwrap().lines().map(unhex).collect();
    std::fs::create_dir_all(&dir).unwrap();
    for m in Model::ALL {
        let mut out = String::new();
        for s in &inputs {
            match m.read(s) {
                Reading::Accept(x) => {
                    out.push_str("{\"a\":\"");
                    for b in x.bytes() {
                        out.push_str(&format!("{b:02x}"));
                    }
                    out.push_str("\"}\n");
                }
                Reading::Reject => out.push_str("{\"r\":1}\n"),
                Reading::Unmodeled => out.push_str("{\"u\":1}\n"),
            }
        }
        std::fs::write(format!("{dir}/{}.jsonl", m.id()), out).unwrap();
    }
}
