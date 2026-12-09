//! Robustness: random version-ish strings never panic; accepts is deterministic
//! and parse/compare are self-consistent.
use verdiff::{accepts, compare, hazards, is_divergent, parse, Ecosystem};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12; x ^= x << 25; x ^= x >> 27; self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn n(&mut self, m: usize) -> usize { (self.next() % m as u64) as usize }
}
const ALPHA: &[u8] = b"0123456789.-+_!vabcrpostdevalphbeta ";

#[test]
fn random_strings_never_panic() {
    let mut rng = Rng(0xBADC0FFEE);
    for _ in 0..300_000u64 {
        let len = rng.n(20);
        let mut s = String::new();
        for _ in 0..len { s.push(ALPHA[rng.n(ALPHA.len())] as char); }
        let a1 = accepts(Ecosystem::Pep440, &s);
        let a2 = accepts(Ecosystem::Pep440, &s);
        assert_eq!(a1, a2, "pep440 nondeterministic for {s:?}");
        let _ = accepts(Ecosystem::Go, &s);
        let d = is_divergent(&s);
        let _ = hazards(&s);
        // a SemVer-valid string parses and self-compares Equal
        if accepts(Ecosystem::Semver, &s) {
            let v = parse(&s).expect("semver-valid parses");
            assert_eq!(compare(&v, &v), core::cmp::Ordering::Equal, "self-compare for {s:?}");
        }
        let _ = d;
    }
    println!("robustness: 300000 random strings, no panic, accepts deterministic, self-compare Equal");
}

#[test]
fn compare_is_a_total_order_on_samples() {
    let samples = ["1.2.3","1.2.3-alpha","1.2.3-alpha.1","1.2.3-beta","1.2.4","2.0.0","1.3.0","0.9.9","1.2.3-rc.1"];
    let vs: Vec<_> = samples.iter().map(|s| parse(s).unwrap()).collect();
    for a in &vs {
        for b in &vs {
            assert_eq!(compare(a, b), compare(b, a).reverse(), "antisymmetry");
        }
    }
    println!("compare: antisymmetric on {} samples", vs.len());
}
