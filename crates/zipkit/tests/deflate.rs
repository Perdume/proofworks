//! Deflate round trips. 10,000 inputs of several shapes at every level go
//! through zipkit's inflate here; with ZIPKIT_DUMP set, the same streams are
//! written out for research/zipkit/check_deflate.py to decode with zlib.
use zipkit::deflate::deflate;
use zipkit::inflate::inflate;

mod common;
use common::Rng;

#[test]
fn roundtrip_10k() {
    let mut r = Rng(2026);
    let dump = std::env::var("ZIPKIT_DUMP").ok();
    let mut out = Vec::new();
    let (mut raw, mut packed) = (0usize, 0usize);
    for i in 0..10_000 {
        let d = common::sample(&mut r, if i % 50 == 0 { 300_000 } else { 9000 });
        let level = (i % 10) as u8;
        let z = deflate(&d, level);
        let back = inflate(&z, d.len()).unwrap_or_else(|e| panic!("input {i} level {level}: {e}"));
        assert!(back == d, "input {i} level {level}: round trip differs");
        raw += d.len();
        packed += z.len();
        if dump.is_some() {
            out.extend_from_slice(&(d.len() as u32).to_le_bytes());
            out.extend_from_slice(&(z.len() as u32).to_le_bytes());
            out.extend_from_slice(&d);
            out.extend_from_slice(&z);
        }
    }
    if let Some(p) = dump {
        std::fs::write(&p, &out).unwrap();
    }
    println!(
        "deflate round trip: 10000 inputs, levels 0-9, {raw} -> {packed} bytes, identical after inflate"
    );
}

#[test]
fn not_much_bigger_than_input() {
    // incompressible data costs at most 5 bytes per block of 16,384 symbols, plus one
    let mut r = Rng(1);
    for n in [0usize, 1, 100, 65535, 65536, 200_000] {
        let d = r.bytes(n);
        for level in [1u8, 6, 9] {
            let z = deflate(&d, level);
            assert!(
                z.len() <= n + 5 * (n / 16384 + 1) + 1,
                "n={n} level={level} -> {}",
                z.len()
            );
        }
    }
}

#[test]
fn deterministic() {
    let mut r = Rng(3);
    let d = common::sample(&mut r, 100_000);
    assert_eq!(deflate(&d, 6), deflate(&d, 6));
}
