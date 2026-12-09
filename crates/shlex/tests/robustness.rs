//! Robustness for `shlex`: split(join(parts)) recovers any argument list, and
//! splitting arbitrary strings never panics.
use shlex::{join, split};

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
    fn upto(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// A spread of characters that stress quoting: whitespace, quotes, escapes,
// shell metacharacters, and a couple of non-ASCII scalars.
const ALPHABET: &[char] = &[
    ' ', '\t', '\n', '"', '\'', '\\', 'a', 'B', '0', '=', ';', '|', '&', '$',
    '(', ')', '<', '>', '#', '/', '.', '-', '_', 'ü', 'é',
];

#[test]
fn join_split_round_trip() {
    // For any list of arguments, split(join(parts)) == parts.
    let mut rng = Rng(0x7E57_1234_ABCD_5678);
    let trials = 200_000usize;
    for _ in 0..trials {
        let k = rng.upto(6);
        let parts: Vec<String> = (0..k)
            .map(|_| {
                let len = rng.upto(10);
                (0..len).map(|_| ALPHABET[rng.upto(ALPHABET.len())]).collect()
            })
            .collect();
        let line = join(&parts);
        let back = split(&line).expect("join output always splits");
        assert_eq!(back, parts, "round-trip via {line:?}");
    }
    println!("robustness: {trials} argument lists round-trip split(join(parts)) == parts");
}

#[test]
fn split_never_panics() {
    // Arbitrary strings split to Ok or a SplitError, never a panic.
    let mut rng = Rng(0x1515_D0D0_9090_3434);
    let trials = 500_000usize;
    let mut ok = 0usize;
    for _ in 0..trials {
        let len = rng.upto(24);
        let s: String = (0..len).map(|_| ALPHABET[rng.upto(ALPHABET.len())]).collect();
        if split(&s).is_ok() {
            ok += 1;
        }
    }
    println!("robustness: {trials} random strings split without panic ({ok} ok)");
}
