//! Throughput of the strict codec on 1 MiB of random bytes (best of 30 rounds).
//! `cargo run --release -p b64strict --example throughput`
use std::hint::black_box;
use std::time::Instant;

fn best(f: &mut dyn FnMut()) -> f64 {
    let mut b = f64::MAX;
    for _ in 0..30 {
        let t = Instant::now();
        f();
        b = b.min(t.elapsed().as_secs_f64());
    }
    b
}

fn main() {
    let n = 1 << 20;
    let mut x = 0x1234_5678_9abc_def0u64;
    let data: Vec<u8> = (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect();
    let c = b64strict::STANDARD;
    let enc = c.encode(&data);
    let mut ebuf = vec![0u8; enc.len()];
    let mut dbuf = vec![0u8; n];
    let mb = n as f64 / (1 << 20) as f64;
    let report = |name: &str, t: f64| println!("{name:<10} {:>8.0} MiB/s (of decoded bytes)", mb / t);
    report(
        "encode",
        best(&mut || {
            black_box(c.encode_slice(black_box(&data), &mut ebuf).unwrap());
        }),
    );
    report(
        "decode",
        best(&mut || {
            black_box(c.decode_slice(black_box(enc.as_bytes()), &mut dbuf).unwrap());
        }),
    );
    report(
        "encode_ct",
        best(&mut || {
            black_box(c.encode_ct_slice(black_box(&data), &mut ebuf).unwrap());
        }),
    );
    report(
        "decode_ct",
        best(&mut || {
            black_box(c.decode_ct_slice(black_box(enc.as_bytes()), &mut dbuf).unwrap());
        }),
    );
}
