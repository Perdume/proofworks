//! Parse + next-run throughput over the realistic conformance expressions.
//!
//!     cargo run --release -p cronspec --example throughput [ZONE]
//!
//! Prints expressions parsed per second and next-run computations per
//! second for every dialect suite, in UTC (default) or the given zone.
use cronspec::{Dialect, Zone, civil::parse_datetime, parse};
use std::time::Instant;

fn main() {
    let zone_name = std::env::args().nth(1).unwrap_or_else(|| "UTC".into());
    let zone = Zone::load(&zone_name).expect("zone");
    let start = parse_datetime("2026-01-01T00:00:00Z").unwrap().0;
    for (dialect, file) in [(Dialect::Cronie, "cronie"), (Dialect::K8s, "k8s"), (Dialect::Quartz, "quartz")] {
        let path = format!("{}/suite/{file}/realistic.tsv", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).expect("suite");
        let exprs: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').nth(1).unwrap()).collect();
        let t0 = Instant::now();
        let mut ok = Vec::new();
        for _ in 0..20 {
            ok = exprs.iter().filter_map(|e| parse(dialect, e).ok()).collect();
        }
        let parse_rate = (20 * exprs.len()) as f64 / t0.elapsed().as_secs_f64();
        let t1 = Instant::now();
        let mut runs = 0u64;
        let mut sink = 0i64;
        for s in &ok {
            let mut t = start;
            for _ in 0..100 {
                match s.next_after(t, &zone) {
                    Some(n) => {
                        t = n;
                        runs += 1;
                    }
                    None => break,
                }
            }
            sink ^= t;
        }
        let next_rate = runs as f64 / t1.elapsed().as_secs_f64();
        println!(
            "{dialect:7} {zone_name}: {} expressions, parse {:.2} M/s, next {:.2} M/s ({runs} runs, checksum {sink:x})",
            exprs.len(),
            parse_rate / 1e6,
            next_rate / 1e6
        );
    }
}
