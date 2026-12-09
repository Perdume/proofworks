//! Throughput of `check` against the reference `decode` on the same inputs:
//!
//!     cargo run --release --example bench
//!
//! 100,000 canonical encodings of random torture values, and
//! descriptor.proto's own FileDescriptorSet. Five interleaved rounds,
//! median MB/s.
#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use protocanon::{Limits, check, decode};
use std::time::Instant;

fn mbps(bytes: usize, f: &mut dyn FnMut()) -> f64 {
    let t = Instant::now();
    f();
    bytes as f64 / t.elapsed().as_secs_f64() / 1e6
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let s = schema();
    let corpus = gen_inputs(&s, 42, 100_000, 0);
    let bytes: usize = corpus.iter().map(|(_, b)| b.len()).sum();
    let desc = include_bytes!("../tests/data/descriptor.pb");
    let ds = protocanon::parse_descriptor_set(desc).unwrap();
    let fds = ds.message_index("google.protobuf.FileDescriptorSet").unwrap();
    let lim = Limits::default();
    let (mut c, mut d, mut cd, mut dd) = (vec![], vec![], vec![], vec![]);
    for _ in 0..5 {
        c.push(mbps(bytes, &mut || {
            for (mi, b) in &corpus {
                std::hint::black_box(check(&s, *mi, b, lim));
            }
        }));
        d.push(mbps(bytes, &mut || {
            for (mi, b) in &corpus {
                let _ = std::hint::black_box(decode(&s, *mi, b, lim));
            }
        }));
        cd.push(mbps(desc.len() * 200, &mut || {
            for _ in 0..200 {
                std::hint::black_box(check(&ds, fds, desc, lim));
            }
        }));
        dd.push(mbps(desc.len() * 200, &mut || {
            for _ in 0..200 {
                let _ = std::hint::black_box(decode(&ds, fds, desc, lim));
            }
        }));
    }
    println!("torture corpus: {} messages, {bytes} bytes", corpus.len());
    println!("  check  {:7.1} MB/s", median(c));
    println!("  decode {:7.1} MB/s", median(d));
    println!("descriptor.proto set: {} bytes", desc.len());
    println!("  check  {:7.1} MB/s", median(cd));
    println!("  decode {:7.1} MB/s", median(dd));
}
