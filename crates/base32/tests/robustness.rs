//! Robustness: the strict decoder never panics on arbitrary input, every byte
//! string round-trips, and acceptance is exactly the canonical set
//! (decode(s) == Ok ⟹ encode(decode(s)) == s).
use base32::{decode, decode_hex, encode, encode_hex};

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
fn decode_never_panics_and_acceptance_is_canonical() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    // alphabet soup: base32 symbols, padding, and junk, at every length.
    let soup: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567abcdef0189=== \t";
    let mut canonical = 0u64;
    let n = 2_000_000u64;
    for _ in 0..n {
        let len = rng.below(18) as usize;
        let s: String = (0..len)
            .map(|_| soup[rng.below(soup.len() as u64) as usize] as char)
            .collect();
        if let Ok(bytes) = decode(&s) {
            // bijection: the only string that decodes to these bytes is `s`.
            assert_eq!(encode(&bytes), s, "non-canonical string was accepted: {s:?}");
            canonical += 1;
        }
        if let Ok(bytes) = decode_hex(&s) {
            assert_eq!(encode_hex(&bytes), s, "non-canonical hex accepted: {s:?}");
        }
    }
    println!("robustness: {n} random texts, strict decoder no panic, every accepted string is canonical ({canonical} base32-canonical)");
}

#[test]
fn roundtrip_all_bytes() {
    let mut rng = Rng(0x1234_5678_9ABC_DEF0);
    let n = 1_000_000u64;
    for _ in 0..n {
        let len = rng.below(40) as usize;
        let raw: Vec<u8> = (0..len).map(|_| (rng.next() & 0xff) as u8).collect();
        assert_eq!(decode(&encode(&raw)).unwrap(), raw);
        assert_eq!(decode_hex(&encode_hex(&raw)).unwrap(), raw);
    }
    println!("robustness: {n} random byte strings round-trip through base32 and base32hex exactly");
}
