//! Write the model-check corpus, one hex-encoded UTF-8 string per line.
//!
//!     cargo run --release -p emailguard --example corpus -- corpus.hex
#[path = "../tests/common/corpus.rs"]
mod corpus;

fn main() {
    let path = std::env::args().nth(1).expect("usage: corpus <file>");
    let mut s = String::new();
    for x in corpus::standard() {
        s.push_str(&corpus::hex(&x));
        s.push('\n');
    }
    std::fs::write(path, s).unwrap();
}
