//! Robustness: encode/decode never panic and every Unicode string round-trips.
use punycode::{decode, encode};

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
    fn code_point(&mut self) -> char {
        loop {
            let r = self.below(100);
            let c = if r < 40 {
                self.below(0x5f) + 0x20
            } else if r < 85 {
                self.below(0xff60) + 0xa0
            } else {
                self.below(0x100000) + 0x10000
            } as u32;
            if let Some(ch) = char::from_u32(c) {
                return ch;
            }
        }
    }
}

#[test]
fn roundtrip_random_unicode() {
    let mut rng = Rng(0xDEAD_BEEF_CAFE_0038);
    let n = 1_000_000u64;
    for _ in 0..n {
        let len = rng.below(16) as usize;
        let s: String = (0..len).map(|_| rng.code_point()).collect();
        let p = encode(&s).expect("encode never fails on valid Unicode");
        assert!(p.is_ascii(), "punycode output must be ASCII: {p:?}");
        assert_eq!(decode(&p).unwrap(), s, "round-trip {s:?}");
    }
    println!("robustness: {n} random Unicode strings round-trip through punycode exactly");
}

#[test]
fn decode_never_panics() {
    let mut rng = Rng(0x0102_0304_0506_0708);
    let soup: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-";
    let n = 1_000_000u64;
    let mut ok = 0u64;
    for _ in 0..n {
        let len = rng.below(24) as usize;
        let s: String = (0..len)
            .map(|_| soup[rng.below(soup.len() as u64) as usize] as char)
            .collect();
        if decode(&s).is_ok() {
            ok += 1;
        }
    }
    println!("robustness: {n} random ASCII texts, decoder no panic ({ok} decoded)");
}
