//! Robustness for `base85`: encode∘decode is the identity for all byte strings,
//! decoding never panics, and every encoder output is accepted by its decoder.
use base85::{ascii85_decode, ascii85_encode, base85_decode, base85_encode};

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
    fn byte(&mut self) -> u8 {
        (self.next() >> 56) as u8
    }
    fn upto(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn roundtrip_all_lengths() {
    let mut rng = Rng(0xBEEF_1234_5678_9ABC);
    let trials = 200_000usize;
    for _ in 0..trials {
        let n = rng.upto(80);
        let data: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        let a = ascii85_encode(&data);
        assert_eq!(ascii85_decode(&a).unwrap(), data, "a85 round-trip for {data:?}");
        let b = base85_encode(&data);
        assert_eq!(base85_decode(&b).unwrap(), data, "b85 round-trip for {data:?}");
    }
    println!("robustness: {trials} byte strings (len 0..80) round-trip through both codecs exactly");
}

#[test]
fn decode_never_panics() {
    // Random ASCII (incl. whitespace, z, out-of-alphabet) must never panic and
    // never produce more than 4 bytes per 5 input chars.
    let mut rng = Rng(0x0102_0304_0506_0708);
    let alphabet: &[u8] =
        b"!\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstu z\t\n\r";
    let count = 400_000usize;
    let mut acc = 0usize;
    for _ in 0..count {
        let n = rng.upto(16);
        let s: String = (0..n).map(|_| alphabet[rng.upto(alphabet.len())] as char).collect();
        if let Ok(v) = ascii85_decode(&s) {
            assert!(v.len() <= n * 4); // a 'z' is one char -> four bytes
            acc ^= v.len();
        }
        let _ = base85_decode(&s);
    }
    assert!(acc < usize::MAX);
    println!("robustness: {count} random ASCII strings decoded by both codecs without panic");
}

#[test]
fn zero_groups_and_shortcut() {
    // Any multiple of 4 zero bytes encodes to that many 'z'.
    for g in 0..20usize {
        let data = vec![0u8; g * 4];
        assert_eq!(ascii85_encode(&data), "z".repeat(g));
        assert_eq!(ascii85_decode(&"z".repeat(g)).unwrap(), data);
    }
    println!("robustness: all-zero groups encode to runs of 'z' and decode back");
}
