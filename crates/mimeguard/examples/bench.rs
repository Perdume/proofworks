//! Throughput of the main entry points on typical and adversarial values.
//!
//!   cargo run --release -p mimeguard --example bench

use std::hint::black_box;
use std::time::Instant;

const TYPICAL: &[&[u8]] = &[
    b"text/html; charset=utf-8",
    b"application/json",
    b"multipart/form-data; boundary=----WebKitFormBoundary7MA4YWxkTrZu0gW",
    b"text/plain;charset=\"ISO-8859-1\"",
    b"image/png",
    b"application/x-www-form-urlencoded",
];
const ADVERSARIAL: &[&[u8]] = &[
    b"text/html;test;charset=gbk",
    b"text/plain, text/html",
    b"text/html;x=\"a\"zcharset=utf-7",
    b"text/html;charset=utf-8;charset*=utf-8''utf-7",
    b"\x0btext/html\xc2\xa0;charset =gbk",
    b"bogus",
];

fn time(name: &str, values: &[&[u8]], f: impl Fn(&[u8])) {
    let iters = 200_000;
    let t = Instant::now();
    for _ in 0..iters {
        for v in values {
            f(black_box(v));
        }
    }
    let ns = t.elapsed().as_nanos() as f64 / (iters * values.len()) as f64;
    println!("{name:<44} {ns:>8.1} ns/value");
}

fn main() {
    for (label, set) in [("typical", TYPICAL), ("adversarial", ADVERSARIAL)] {
        time(&format!("parse_bytes ({label})"), set, |v| {
            black_box(mimeguard::parse_bytes(v));
        });
        time(&format!("fetch::extract_from_combined ({label})"), set, |v| {
            black_box(mimeguard::fetch::extract_from_combined(v));
        });
        time(&format!("guard::strict ({label})"), set, |v| {
            black_box(mimeguard::guard::strict(v).ok());
        });
        time(&format!("guard::analyze ({label})"), set, |v| {
            black_box(mimeguard::guard::analyze(v));
        });
    }
}
