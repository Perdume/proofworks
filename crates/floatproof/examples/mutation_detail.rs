//! Print what the certificate reports for one injected defect, e.g.
//! `cargo run --release --example mutation_detail -- 1`.
use floatproof::cert::{plan, section};
use floatproof::zmij::{MUTATION, Width};

fn main() {
    let m: u8 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    MUTATION.store(m, std::sync::atomic::Ordering::Relaxed);
    for width in [Width::F64, Width::F32] {
        let mut n = 0;
        for (raw, lo, hi, tag) in plan(width) {
            for f in section(width, raw, lo, hi, &tag).failures {
                n += 1;
                if n <= 6 {
                    println!("{width:?} {f}");
                }
            }
        }
        println!("{width:?}: {n} failures");
    }
}
