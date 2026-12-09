//! Throughput of parse + String() + Value() over the realistic corpus.
//!     cargo run --release -p k8squantity --example bench
//! Go twin: cd research/k8squantity/oracle && go run ./bench ../corpus/realistic.txt
use k8squantity::Quantity;
use std::time::Instant;

fn main() {
    let text = include_str!("../../../research/k8squantity/corpus/realistic.txt");
    let inputs: Vec<&str> = text.lines().collect();
    let rounds = 2000;
    let t = Instant::now();
    let mut sink = 0usize;
    for _ in 0..rounds {
        for s in &inputs {
            if let Ok(q) = Quantity::parse(s) {
                sink = sink.wrapping_add(q.to_string().len()).wrapping_add(q.value() as usize);
            }
        }
    }
    let n = rounds * inputs.len();
    let ns = t.elapsed().as_nanos() as f64 / n as f64;
    println!("k8squantity: {n} parse+String+Value in {:?}: {ns:.0} ns/op ({sink})", t.elapsed());
}
