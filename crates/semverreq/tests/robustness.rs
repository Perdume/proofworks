//! Robustness: parsing arbitrary ranges/versions never panics, and results are
//! deterministic. An invalid range never satisfies.

use semverreq::{satisfies, valid_range, Range, Version};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const RANGE_CHARS: &[u8] = b"0123.xX*^~<>=|- v";
const VER_CHARS: &[u8] = b"0123.-+abrcv";

fn rand_str(rng: &mut Rng, alpha: &[u8], max: usize) -> String {
    let n = rng.below(max);
    let mut s = String::new();
    for _ in 0..n {
        s.push(alpha[rng.below(alpha.len())] as char);
    }
    s
}

#[test]
fn arbitrary_input_never_panics_and_is_deterministic() {
    let mut rng = Rng(0x0bad_f00d_dead_1234);
    let mut sat = 0usize;
    for _ in 0..200_000 {
        let range = rand_str(&mut rng, RANGE_CHARS, 20);
        let version = rand_str(&mut rng, VER_CHARS, 14);

        let v1 = valid_range(&range);
        let v2 = valid_range(&range);
        assert_eq!(v1, v2, "valid_range nondeterministic for {:?}", range);

        let s1 = satisfies(&version, &range);
        let s2 = satisfies(&version, &range);
        assert_eq!(s1, s2, "satisfies nondeterministic for {:?} / {:?}", version, range);

        // an invalid range can never be satisfied
        if !v1 {
            assert!(!s1, "invalid range {:?} reported satisfied", range);
        }
        // satisfies agrees with the parse-once API
        if let (Some(ver), Some(r)) = (Version::parse(&version), Range::parse(&range)) {
            assert_eq!(s1, r.test(&ver));
        }
        if s1 {
            sat += 1;
        }
    }
    println!(
        "robustness: 200000 random (version, range) pairs, no panic, deterministic ({} satisfied)",
        sat
    );
}

#[test]
fn documented_examples_hold() {
    // GitHub-vs-Cargo-relevant cases that motivate the crate.
    assert!(satisfies("0.2.5", "^0.2.3"));
    assert!(!satisfies("0.3.0", "^0.2.3"));
    assert!(!satisfies("0.0.4", "^0.0.3"));
    assert!(satisfies("1.2.3", "1.x"));
    assert!(satisfies("1.5.0", "1.2.3 - 2.3.4"));
    assert!(satisfies("2.0.0", "1.0.0 || 2.0.0"));
    // node's prerelease rule
    assert!(!satisfies("1.2.3-alpha", "^1.2.0"));
    assert!(satisfies("1.2.3-alpha.2", "^1.2.3-alpha.1"));
    assert!(!satisfies("1.2.4-alpha", "^1.2.3-alpha.1"));
    println!("documented: motivating examples hold");
}
