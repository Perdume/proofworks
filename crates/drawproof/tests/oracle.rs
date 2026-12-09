//! 10,000 random draws (every kind, every public value format, messy rosters) against the
//! Python reference implementation research/drawproof/drawproof_ref.py: the record texts must
//! be byte-identical (tests/data/draws-10k.txt holds SHA-256 per 100 records).
mod common;
use common::*;
use drawproof::{hex, sha256, verify};

#[test]
fn reference_10k() {
    let want = corpus("tests/data/draws-10k.txt", "draws");
    let mut r = SplitMix(1);
    let mut records = Vec::with_capacity(10_000);
    let mut verified = 0;
    for i in 0..10_000 {
        let d = run_case(&draw_case(&mut r, i));
        let rec = d.record();
        if i % 10 == 0 {
            let v = verify(&rec);
            assert!(v.ok, "case {i}: {:?}", v.checks);
            assert_eq!(v.draw.as_ref().unwrap(), &d);
            verified += 1;
        }
        records.push(sha256(rec.as_bytes()).to_vec());
    }
    let got = blocks(records.into_iter(), 100);
    assert_eq!(want.len(), got.len());
    for (b, (w, g)) in want.iter().zip(&got).enumerate() {
        assert_eq!(hex(w), hex(g), "cases {}..{}: records differ from the Python reference", b * 100, b * 100 + 99);
    }
    println!("oracle: 10,000 random draws byte-identical to the Python reference; {verified} re-verified");
}

/// `make verify-full`: case-by-case against a fresh Python run (DRAWPROOF_DRAWS_FRESH = a file
/// from `oracle.py draws --cases N --seed S --per-case`).
#[test]
fn reference_fresh() {
    let Ok(path) = std::env::var("DRAWPROOF_DRAWS_FRESH") else { return };
    let text = std::fs::read_to_string(&path).unwrap();
    let head = text.lines().next().unwrap();
    let cases: usize = head.split(", ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let seed: u64 = head.split("seed ").nth(1).unwrap().split(',').next().unwrap().parse().unwrap();
    let mut r = SplitMix(seed);
    let mut n = 0;
    for (i, line) in text.lines().skip(1).enumerate() {
        let d = run_case(&draw_case(&mut r, i));
        let (_, want) = line.split_once(' ').unwrap();
        assert_eq!(hex(&sha256(d.record().as_bytes())), want, "case {i}");
        n += 1;
    }
    assert_eq!(n, cases);
    println!("oracle: {n} fresh draws (seed {seed}) byte-identical to the Python reference, one by one");
}
