//! Robustness: the parser never panics on arbitrary text, and canonicalization
//! is a total idempotent projection (every accepted spelling maps to a fixed
//! point that is itself canonical).
use ipcanon::{canonical, canonical_v6, is_canonical, parse, IpAddr};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

#[test]
fn parse_never_panics_and_canonical_is_idempotent() {
    let mut rng = Rng(0x5952_C0FFEE_0039);
    let soup: &[u8] = b"0123456789abcdefABCDEF:.%xyz/ ";
    let n = 2_000_000u64;
    let mut ok = 0u64;
    for _ in 0..n {
        let len = rng.below(26) as usize;
        let s: String = (0..len)
            .map(|_| soup[rng.below(soup.len() as u64) as usize] as char)
            .collect();
        if let Some(c) = canonical(&s) {
            assert!(is_canonical(&c), "canonical output not canonical: {c:?}");
            assert_eq!(canonical(&c).as_deref(), Some(c.as_str()), "not idempotent: {c:?}");
            ok += 1;
        }
    }
    println!("robustness: {n} random texts, parser no panic, canonicalization idempotent ({ok} accepted)");
}

#[test]
fn every_address_roundtrips_through_canonical() {
    let mut rng = Rng(0xA11CE_0039);
    let n = 1_000_000u64;
    for _ in 0..n {
        let mut b = [0u8; 16];
        for x in b.iter_mut() {
            *x = (rng.next() & 0xff) as u8;
        }
        // punch a random zero run to exercise compression.
        let z0 = rng.below(8) as usize;
        let z1 = (z0 + rng.below(8 - z0 as u64) as usize).min(7);
        for k in z0..=z1 {
            b[2 * k] = 0;
            b[2 * k + 1] = 0;
        }
        let c = canonical_v6(&b);
        assert!(is_canonical(&c), "generated canonical not canonical: {c:?}");
        match parse(&c) {
            Some(IpAddr::V6(bb)) => assert_eq!(bb, b, "round-trip {c:?}"),
            // IPv4-mapped block re-parses as the same 16 bytes too.
            other => panic!("{c:?} did not parse back to v6: {other:?}"),
        }
    }
    println!("robustness: {n} random 16-byte addresses canonicalize and parse back exactly");
}
