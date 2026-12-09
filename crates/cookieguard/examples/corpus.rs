//! Write the model-check corpus, one hex-encoded `Cookie` header per line.
//!
//!     cargo run --release -p cookieguard --example corpus -- corpus.hex [deep]
#[path = "../tests/common/corpus.rs"]
mod corpus;

fn main() {
    let path = std::env::args().nth(1).expect("usage: corpus <file> [deep]");
    let deep = std::env::args().nth(2).is_some_and(|a| a == "deep");
    let mut s = String::new();
    for h in if deep { corpus::deep() } else { corpus::standard() } {
        s.push_str(&corpus::hex(&h));
        s.push('\n');
    }
    std::fs::write(path, s).unwrap();
}
