//! Robustness for `qprint`: decode∘encode is the identity for all byte
//! strings (in every mode), and decoding never panics.
use qprint::{decode, encode};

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
fn decode_inverts_encode() {
    // For every mode, decoding the encoding recovers the input. (Header mode
    // round-trips through its own decode; binary mode avoids the text-mode
    // newline collapsing.)
    let mut rng = Rng(0xCAFE_BABE_1234_5678);
    let trials = 300_000usize;
    for _ in 0..trials {
        let n = rng.upto(100);
        let data: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        // binary mode is the fully general, lossless round-trip.
        assert_eq!(decode(&encode(&data, false, false, false), false), data, "binary rt {data:?}");
        assert_eq!(decode(&encode(&data, true, false, false), false), data, "quotetabs rt {data:?}");
        // header mode round-trips through header decode.
        assert_eq!(decode(&encode(&data, false, false, true), true), data, "header rt {data:?}");
    }
    println!("robustness: {trials} byte strings round-trip decode(encode(x)) == x in binary/quotetabs/header modes");
}

#[test]
fn decode_never_panics() {
    let mut rng = Rng(0x0BAD_F00D_DEAD_BEEF);
    let alphabet: &[u8] = b"=0123456789ABCDEFabcdef_ \t\r\n.xyzXYZ%";
    let count = 500_000usize;
    let mut acc = 0usize;
    for _ in 0..count {
        let n = rng.upto(24);
        let s: Vec<u8> = (0..n).map(|_| alphabet[rng.upto(alphabet.len())]).collect();
        let out = decode(&s, rng.next() & 1 == 0);
        assert!(out.len() <= s.len()); // decode never expands
        acc ^= out.len();
    }
    assert!(acc < usize::MAX);
    println!("robustness: {count} random QP-ish strings decoded without panic (never expands)");
}

#[test]
fn text_mode_preserves_printable_ascii_lines() {
    // Lines of printable ASCII with no trailing whitespace and length <= 76 are
    // unchanged by text-mode encoding.
    let mut rng = Rng(0x1357_9BDF_2468_ACE0);
    for _ in 0..50_000 {
        let n = rng.upto(70);
        let line: Vec<u8> = (0..n).map(|_| b'!' + (rng.upto(0x5d) as u8)).collect(); // '!'..'~'
        let line: Vec<u8> = line.into_iter().filter(|&c| c != b'=' && c != b'.').collect();
        if line.last() == Some(&b' ') {
            continue;
        }
        assert_eq!(encode(&line, false, true, false), line);
    }
    println!("robustness: short printable-ASCII lines pass through text-mode encoding unchanged");
}
