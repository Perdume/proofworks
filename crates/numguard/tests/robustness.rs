//! Robustness: no input may panic, and the strict parser agrees with Rust's own
//! `i64` parser on canonical integers (sanity cross-check).

use numguard::{hazards, parse_strict};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

#[test]
fn fuzz_no_panic() {
    let mut rng = Rng(0x1234_5678_9ABC_DEF0);
    for _ in 0..200_000 {
        let len = (rng.next() % 40) as usize;
        let mut b = vec![0u8; len];
        for x in b.iter_mut() {
            let r = rng.next();
            const AL: &[u8] = b"0123456789+-_ xXoObB.abc\x00\xff";
            *x = if r & 1 == 0 { AL[(r >> 1) as usize % AL.len()] } else { (r >> 8) as u8 };
        }
        let _ = parse_strict(&b);
        let _ = hazards(&b);
    }
    println!("robustness: 200000 random inputs, parser and detector never panic");
}

#[test]
fn strict_agrees_with_rust_on_canonical_integers() {
    let mut rng = Rng(0xCAFE_1234_5678_90AB);
    for _ in 0..50_000 {
        let n = (rng.next() as i64) % 1_000_000_000;
        let s = n.to_string(); // canonical decimal, no leading zeros
        let got = parse_strict(s.as_bytes()).expect("numguard rejects a canonical int");
        let rust: i64 = s.parse().unwrap();
        assert_eq!(got, n);
        assert_eq!(got, rust);
        // a canonical integer is never a divergence hazard
        assert!(hazards(s.as_bytes()).is_empty());
    }
    println!("robustness: strict parser agrees with Rust i64 on 50000 canonical integers");
}
