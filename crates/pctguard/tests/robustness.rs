//! Robustness: no input may panic; decode_strict succeeds iff there is no
//! MalformedPercent hazard; and %XX-encoded bytes round-trip exactly.

use pctguard::{decode_strict, hazards, Hazard};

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
fn fuzz_no_panic_and_strict_matches_malformed() {
    let mut rng = Rng(0x7777_3333_BBBB_EEEE);
    for _ in 0..200_000 {
        let len = (rng.next() % 32) as usize;
        let mut b = vec![0u8; len];
        for x in b.iter_mut() {
            let r = rng.next();
            const AL: &[u8] = b"%0123456789abcdefABCDEFgG+ /.\x00\xff";
            *x = if r & 1 == 0 { AL[(r >> 1) as usize % AL.len()] } else { (r >> 8) as u8 };
        }
        let hz = hazards(&b);
        let ok = decode_strict(&b).is_ok();
        // strict decode fails exactly when a malformed % is present
        assert_eq!(ok, !hz.contains(&Hazard::MalformedPercent), "mismatch on {:?}", b);
    }
    println!("robustness: 200000 random inputs, no panic, strict-ok == no-MalformedPercent invariant holds");
}

#[test]
fn percent_encoded_bytes_roundtrip() {
    let mut rng = Rng(0x2468_ACE0_1357_9BDF);
    for _ in 0..50_000 {
        let n = (rng.next() % 24) as usize;
        let mut bytes = vec![0u8; n];
        for x in bytes.iter_mut() {
            *x = (rng.next() >> 9) as u8;
        }
        // encode every byte as %XX (uppercase) — unambiguous, no '+'
        let mut enc = Vec::with_capacity(n * 3);
        for &byte in &bytes {
            enc.push(b'%');
            for nib in [byte >> 4, byte & 0xF] {
                enc.push(if nib < 10 { b'0' + nib } else { b'A' + nib - 10 });
            }
        }
        assert_eq!(decode_strict(&enc), Ok(bytes));
    }
    println!("robustness: %XX-encoded bytes round-trip exactly (50000 samples)");
}
