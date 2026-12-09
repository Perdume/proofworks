//! Write the model-check corpus, one hex-encoded `Cookie` header per line.
//!
//!     cargo run --release -p cookieguard --example corpus -- corpus.hex
#[path = "../tests/common/corpus.rs"]
mod corpus;

fn main() {
    let path = std::env::args().nth(1).expect("usage: corpus <file>");
    let mut s = String::new();
    for h in corpus::standard() {
        s.push_str(&corpus::hex(&h));
        s.push('\n');
    }
    std::fs::write(path, s).unwrap();
}
