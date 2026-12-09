//! Inflate vs. zlib: every stream in the corpus gets zlib's verdict (accept
//! with the same output, or reject). The committed corpus is 600 streams from
//! research/zipkit/zlib_corpus.py; `make verify` also runs a fresh 10,000-stream
//! corpus from the live zlib through ZIPKIT_ZLIB_CORPUS.
use zipkit::crc32::crc32;
use zipkit::inflate::{InflateError, inflate, inflate_into};

mod common;
use common::Rng;

fn le32(b: &[u8], p: usize) -> u32 {
    u32::from_le_bytes(b[p..p + 4].try_into().unwrap())
}

#[test]
fn zlib_corpus() {
    let path =
        std::env::var("ZIPKIT_ZLIB_CORPUS").unwrap_or_else(|_| "tests/data/zlib-corpus.bin".into());
    let data = std::fs::read(&path).unwrap();
    let (mut p, mut n, mut acc, mut rej) = (0usize, 0, 0, 0);
    while p < data.len() {
        let verdict = data[p];
        let zl = le32(&data, p + 1) as usize;
        let ol = le32(&data, p + 5) as usize;
        let oc = le32(&data, p + 9);
        let z = &data[p + 13..p + 13 + zl];
        p += 13 + zl;
        let got = inflate(z, 1 << 24);
        match (verdict, &got) {
            (0, Ok(o)) => {
                assert_eq!(
                    (o.len(), crc32(o)),
                    (ol, oc),
                    "stream {n}: output differs from zlib"
                );
                acc += 1;
            }
            (1, Err(_)) => rej += 1,
            _ => panic!(
                "stream {n}: zlib verdict {verdict}, zipkit {:?}",
                got.as_ref().map(|o| o.len())
            ),
        }
        n += 1;
    }
    assert!(n > 0);
    println!(
        "inflate vs zlib: {n} streams agree ({acc} accepted with identical output, {rej} rejected by both) [{path}]"
    );
}

#[test]
fn errors_and_limits() {
    // empty input, bad block type, stored length mismatch
    assert_eq!(inflate(&[], 10), Err(InflateError::Truncated));
    assert!(matches!(
        inflate(&[0b111], 10),
        Err(InflateError::Corrupt(_))
    ));
    assert!(matches!(
        inflate(&[1, 5, 0, 0, 0], 10),
        Err(InflateError::Corrupt(_))
    ));
    // limit: 1000 zeros compress to a few bytes; a 999-byte limit refuses
    let z = zipkit::deflate::deflate(&[0u8; 1000], 6);
    assert_eq!(inflate(&z, 999), Err(InflateError::TooLarge));
    assert_eq!(inflate(&z, 1000).unwrap(), vec![0u8; 1000]);
    // consumed count lets a caller find what follows the stream
    let mut s = z.clone();
    s.extend_from_slice(b"PK\x07\x08tail");
    let mut out = Vec::new();
    let used = inflate_into(&s, &mut out, 1 << 20).unwrap();
    assert_eq!(&s[used..], b"PK\x07\x08tail");
}

#[test]
fn mutations_never_panic() {
    let mut r = Rng(7);
    let mut n = 0;
    for _ in 0..3000 {
        let d = common::sample(&mut r, 3000);
        let z = zipkit::deflate::deflate(&d, 1 + r.below(9) as u8);
        for _ in 0..30 {
            let mut m = z.clone();
            match r.below(3) {
                0 => {
                    let i = r.below(m.len() as u64 * 8) as usize;
                    m[i / 8] ^= 1 << (i % 8);
                }
                1 => m.truncate(r.below(m.len() as u64) as usize),
                _ => {
                    let i = r.below(m.len() as u64) as usize;
                    m[i] = r.next() as u8;
                }
            }
            let _ = inflate(&m, 1 << 16);
            n += 1;
        }
    }
    for _ in 0..20000 {
        let k = r.below(200) as usize;
        let m = r.bytes(k);
        let _ = inflate(&m, 1 << 16);
        n += 1;
    }
    println!("inflate robustness: {n} mutated or random streams, no panic, output capped");
}
