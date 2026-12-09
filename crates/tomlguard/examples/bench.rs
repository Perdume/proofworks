//! Parse throughput: `cargo run --release -p tomlguard --example bench -- FILE...`
//! (research/tomlguard/scale/gen.py makes large test files).

use std::time::Instant;

use tomlguard::{Version, parse};

fn main() {
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).unwrap();
        let mb = text.len() as f64 / 1e6;
        let mut best = f64::MAX;
        for _ in 0..5 {
            let t = Instant::now();
            let doc = parse(&text, Version::V1_1).unwrap();
            let s = t.elapsed().as_secs_f64();
            std::hint::black_box(doc);
            best = best.min(s);
        }
        println!("tomlguard {path}: {mb:.1} MB in {:.1} ms = {:.0} MB/s (best of 5)", best * 1e3, mb / best);
    }
}
