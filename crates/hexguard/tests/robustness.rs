//! Robustness: no input may panic; strict decode round-trips via Rust's own
//! formatting; and decode_strict succeeds exactly when hazards() is empty for
//! even-length inputs (the convergent set).

use hexguard::{decode_strict, hazards};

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
fn fuzz_no_panic_and_strict_matches_convergence() {
    let mut rng = Rng(0xABCD_1234_EF56_7890);
    for _ in 0..200_000 {
        let len = (rng.next() % 32) as usize;
        let mut b = vec![0u8; len];
        for x in b.iter_mut() {
            let r = rng.next();
            const AL: &[u8] = b"0123456789abcdefABCDEF xg_\t\n\x00\xff";
            *x = if r & 1 == 0 { AL[(r >> 1) as usize % AL.len()] } else { (r >> 8) as u8 };
        }
        let hz = hazards(&b);
        let strict = decode_strict(&b);
        // strict decode succeeds iff the string is convergent (no hazards)
        assert_eq!(strict.is_ok(), hz.is_empty(), "strict/divergence mismatch on {:?}", b);
    }
    println!("robustness: 200000 random inputs, no panic, strict-ok == hazards-empty invariant holds");
}

#[test]
fn strict_roundtrips_random_bytes() {
    let mut rng = Rng(0x5555_AAAA_3333_CCCC);
    for _ in 0..50_000 {
        let n = (rng.next() % 32) as usize;
        let mut bytes = vec![0u8; n];
        for x in bytes.iter_mut() {
            *x = (rng.next() >> 11) as u8;
        }
        // lowercase hex encode
        let mut s = Vec::with_capacity(n * 2);
        for &byte in &bytes {
            for nib in [byte >> 4, byte & 0xF] {
                s.push(if nib < 10 { b'0' + nib } else { b'a' + nib - 10 });
            }
        }
        assert_eq!(decode_strict(&s), Ok(bytes));
        assert!(hazards(&s).is_empty());
    }
    println!("robustness: strict decoder round-trips 50000 random byte strings");
}
