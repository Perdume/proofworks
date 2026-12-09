//! Robustness: random (often malformed) patterns, paths and config files never
//! panic, and resolution is deterministic. No oracle — this guards the parser
//! and the backtracking matcher against crashes on adversarial input.

use ecfg::{matches, resolve, EcFile};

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
    fn n(&mut self, m: usize) -> usize {
        (self.next() % m as u64) as usize
    }
}

// Deliberately includes every metacharacter and escaping hazard.
const ALPHA: &[u8] = b"ab12./*?[]{}!^-,\\:= \tcz09";

fn rand_str(rng: &mut Rng, maxlen: usize) -> String {
    let len = rng.n(maxlen + 1);
    let mut s = String::new();
    for _ in 0..len {
        s.push(ALPHA[rng.n(ALPHA.len())] as char);
    }
    s
}

#[test]
fn random_patterns_never_panic() {
    let mut rng = Rng(0xC0FFEE123);
    for _ in 0..300_000u64 {
        let pat = rand_str(&mut rng, 16);
        let target = format!("/root/{}", rand_str(&mut rng, 20));
        let a = matches("/root/.editorconfig", &pat, &target);
        let b = matches("/root/.editorconfig", &pat, &target);
        assert_eq!(a, b, "matches not deterministic for {pat:?} / {target:?}");
    }
    println!("robustness: 300000 random patterns, no panic, matching deterministic");
}

#[test]
fn random_configs_resolve_without_panic() {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    for _ in 0..40_000u64 {
        // Build a random config with a few random sections and options.
        let mut text = String::from("root=true\n");
        for _ in 0..rng.n(4) + 1 {
            text.push('[');
            text.push_str(&rand_str(&mut rng, 14));
            text.push_str("]\n");
            for _ in 0..rng.n(3) {
                text.push_str(&rand_str(&mut rng, 8));
                text.push('=');
                text.push_str(&rand_str(&mut rng, 8));
                text.push('\n');
            }
        }
        let files = [EcFile { path: "/w/.editorconfig".into(), text }];
        let target = format!("/w/{}/{}", rand_str(&mut rng, 8), rand_str(&mut rng, 8));
        let r1 = resolve(&target, &files);
        let r2 = resolve(&target, &files);
        assert_eq!(r1, r2, "resolve not deterministic for {target:?}");
        // keys are unique
        for i in 0..r1.len() {
            for j in (i + 1)..r1.len() {
                assert_ne!(r1[i].0, r1[j].0, "duplicate key {:?}", r1[i].0);
            }
        }
    }
    println!("robustness: 40000 random configs resolved, no panic, deterministic, unique keys");
}
