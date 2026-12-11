//! Robustness: random version-ish strings never panic; accepts is deterministic
//! and parse/compare are self-consistent; the work grows with the input, not
//! with its square.
use std::hint::black_box;
use std::time::Instant;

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

const SPEC_ALPHA: &[&str] = &[
    "~=", "==", "!=", "<=", ">=", "<", ">", "===", ",", " ", ".*", "*", "!", "+", "1", "0", "2", "10", ".",
    "a", "b", "rc", "post", "dev", "-", "_", "v", "local", "\u{a0}", "\u{17f}", ";", ")", "9999999999999999999999",
];

#[test]
fn random_specifier_sets_never_panic() {
    use verdiff::pep440::{compare as cmp440, parse as parse440, SpecifierSet};
    let mut rng = Rng(0x5EC1F1E5);
    let versions = ["1.0", "1.0a1", "1.0.post1", "1.0+l", "1.0.dev0", "2", "0", "1!1", "foo", ""];
    let (mut valid, mut n) = (0, 0);
    for _ in 0..200_000u64 {
        let mut s = String::new();
        for _ in 0..rng.n(10) {
            s.push_str(SPEC_ALPHA[rng.n(SPEC_ALPHA.len())]);
        }
        n += 1;
        let Ok(set) = SpecifierSet::parse(&s) else { continue };
        valid += 1;
        let _ = set.to_string();
        let _ = set.is_unsatisfiable();
        for p in [None, Some(true), Some(false)] {
            let kept = set.filter(versions, p);
            for v in versions {
                let c = set.contains(v, p);
                // filter keeps a subset of what contains admits one at a time
                if kept.contains(&v) {
                    assert!(c, "{s:?}: filter kept {v:?} but contains is false (prereleases={p:?})");
                }
            }
        }
    }
    // PEP 440 ordering is a total order on a mixed sample.
    let sample: Vec<_> = ["1", "1.0", "1.0.0", "1.0a1", "1.0.dev0", "1.0.post1.dev1", "1.0+a", "1.0+1", "1.0+a.1", "1!0", "0.9", "1.0rc1.post1"]
        .iter()
        .map(|s| parse440(s).unwrap())
        .collect();
    for a in &sample {
        for b in &sample {
            assert_eq!(cmp440(a, b), cmp440(b, a).reverse(), "antisymmetry");
            for c in &sample {
                if cmp440(a, b).is_le() && cmp440(b, c).is_le() {
                    assert!(cmp440(a, c).is_le(), "transitivity");
                }
            }
        }
    }
    println!("robustness: {n} random specifier sets ({valid} valid), no panic, filter within contains; pep440::compare total order on samples");
}

fn time<F: FnMut()>(mut f: F) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64()
}

/// `n` digits without a leading zero (one numeric SemVer identifier).
fn digits(n: usize) -> String {
    (0..n).map(|i| (b'1' + (i % 9) as u8) as char).collect()
}

/// `item(0) sep item(1) sep ...` up to `bytes`.
fn joined(bytes: usize, sep: &str, item: impl Fn(usize) -> String) -> String {
    let mut s = String::new();
    for i in 0.. {
        if s.len() >= bytes {
            break;
        }
        if i > 0 {
            s.push_str(sep);
        }
        s.push_str(&item(i));
    }
    s
}

#[test]
fn linear_time_on_long_inputs() {
    use verdiff::pep440::{self, SpecifierSet};
    use verdiff::pep508::{Marker, Requirement};
    // What used to take the square of the size (GAPS.md G33):
    // - one long number in a pre, post or dev segment: `pep440::parse` normalized the
    //   number of every alternative the PEP 440 pattern tries, one per length of the
    //   run (`1.2.3-` and 100,000 digits took 4 to 12 seconds), and every SemVer, PEP 440,
    //   specifier and PEP 508 entry point that reads a version went through it;
    // - many distinct `!=` specifiers: the intersection rebuilt the whole interval list
    //   for each (16 KB took four seconds), and `str()` looked each one up in a list of
    //   those before it;
    // - many comparisons of one quoted value with another: `Marker::variables` did the
    //   same.
    //
    // As in csvguard's test, each is timed on an input and on one twice its size, both
    // far past the caches, so that the two runs differ in size alone. Twice the input is
    // twice the time when linear and four times for the square; three times is the limit.
    type Make = Box<dyn Fn(usize) -> String>;
    type Work = Box<dyn Fn(&str)>;
    // `1.2.3-` and one run of digits, `n` bytes: a numeric pre-release for SemVer and
    // Go, a post-release for PEP 440.
    fn post_text(n: usize) -> String {
        format!("1.2.3-{}", digits(n - 6))
    }
    let post = || -> Make { Box::new(post_text) };
    // (what, the size of the larger input as a power of two, the input, the work). The
    // long numbers are timed at 2 and 4 MiB. Below that, the input and the copies made
    // of it still fit a core's cache at the smaller size and not at the larger one
    // (2.4x between 512 KiB and 1 MiB here on 2026-12-11, 1.9x to 2.1x from 2 MiB on).
    // Until the PEP 440 alternatives were made one at a time (tests/memory.rs) these
    // cases failed at sizes that changed from one machine to the next: 3.2x to 3.8x
    // at 1 MiB here, 3.5x at 4 MiB on the CI runner.
    let cases: Vec<(&str, usize, Make, Work)> = vec![
        ("1.2.3-DIGITS: hazards (accepts x3, SemVer and PEP 440 parse)", 22, post(), Box::new(|s| {
            black_box(hazards(s));
        })),
        ("1.2.3-DIGITS: pep440 and SemVer compare", 22, post(), Box::new(|s| {
            let (a, b) = (pep440::parse(s).unwrap(), pep440::parse(&s[..s.len() - 1]).unwrap());
            let (c, d) = (parse(s).unwrap(), parse(&s[..s.len() - 1]).unwrap());
            black_box((pep440::compare(&a, &b), compare(&c, &d)));
        })),
        ("==1.2.3-DIGITS: SpecifierSet parse and str", 22, Box::new(|n| format!("=={}", post_text(n - 2))), Box::new(|s| {
            black_box(SpecifierSet::parse(s).unwrap().to_string());
        })),
        ("pkg==1.2.3-DIGITS: Requirement parse and str", 22, Box::new(|n| format!("pkg=={}", post_text(n - 5))), Box::new(|s| {
            black_box(Requirement::parse(s).unwrap().to_string());
        })),
        ("1.2.3aD.postD.devD: pep440 parse", 22, Box::new(|n| format!("1.2.3a{0}.post{0}.dev{0}", digits(n / 3 - 4))), Box::new(|s| {
            black_box(pep440::parse(s).unwrap());
        })),
        ("!=0,!=1,...: SpecifierSet parse and str", 17, Box::new(|n| joined(n, ",", |i| format!("!={i}"))), Box::new(|s| {
            black_box(SpecifierSet::parse(s).unwrap().to_string());
        })),
        ("'0'=='0' or '1'=='1' or ...: Marker variables", 20, Box::new(|n| joined(n, " or ", |i| format!("'{i}'=='{i}'"))), Box::new(|s| {
            black_box(Marker::parse(s).unwrap().variables());
        })),
    ];
    let mut report = Vec::new();
    for (name, bits, make, work) in &cases {
        // The square takes seconds at an eighth of the larger input (and minutes to hours
        // at the full sizes), the linear code milliseconds: fail fast on a regression
        // instead of leaving the gate to run for hours.
        let probe = make(1 << (bits - 3));
        let t = time(|| work(&probe));
        assert!(t < 1.5, "{name}: {} KiB alone took {t:.2} s; linear code takes milliseconds", probe.len() >> 10);
        let (small, large) = (make(1 << (bits - 1)), make(1 << bits));
        let measure = || {
            let a = (0..3).map(|_| time(|| work(&small))).fold(f64::MAX, f64::min);
            let b = (0..3).map(|_| time(|| work(&large))).fold(f64::MAX, f64::min);
            (a, b)
        };
        // A machine that is busy with the other tests can slow one of the two down:
        // measured again, up to twice, before it counts. The square fails every time.
        let (mut a, mut b) = measure();
        for _ in 0..2 {
            if b / a.max(1e-4) < 3.0 {
                break;
            }
            (a, b) = measure();
        }
        assert!(b / a.max(1e-4) < 3.0, "{name}: twice the input took {:.1}x the time ({a:.4} s, {b:.4} s)", b / a);
        report.push(format!("{name} {} KiB {b:.2} s", large.len() >> 10));
    }
    println!("robustness: linear time, twice the input under 3x the time: {}", report.join("; "));
}
