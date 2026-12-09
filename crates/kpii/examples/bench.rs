//! `cargo run --release --example bench -- FILE [REPEAT]`: scan throughput on a file.
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&a[1]).expect("read");
    let rep: usize = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(5);
    let o = kpii::Options::default();
    let t = Instant::now();
    let mut n = 0;
    for _ in 0..rep {
        n += kpii::scan(&text, &o).len();
    }
    let dt = t.elapsed().as_secs_f64();
    println!("{:.1} MB/s ({} findings per pass)", (text.len() * rep) as f64 / 1e6 / dt, n / rep);
}
