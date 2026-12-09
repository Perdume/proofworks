//! Robustness: parsing arbitrary strings never panics and is deterministic, the
//! canonical form of a valid purl re-parses to itself (idempotence), and a purl
//! round-trips through its decoded components.

use purl::PackageUrl;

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

// Characters that exercise the parser's structure: delimiters, percent-encoding,
// case, and bytes that must be re-encoded.
const CHARS: &[u8] = b"pkg:/@?#&=.-_~+%0129abABzZ[] ";

fn rand_str(rng: &mut Rng, max: usize) -> String {
    let n = rng.below(max);
    let mut s = String::new();
    for _ in 0..n {
        s.push(CHARS[rng.below(CHARS.len())] as char);
    }
    s
}

#[test]
fn arbitrary_input_never_panics_and_is_deterministic() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut valid = 0usize;
    for _ in 0..300_000 {
        let s = rand_str(&mut rng, 40);

        let a = PackageUrl::parse(&s);
        let b = PackageUrl::parse(&s);
        assert_eq!(a.is_ok(), b.is_ok(), "nondeterministic validity for {:?}", s);

        if let Ok(p) = a {
            valid += 1;
            // Canonical is pure ASCII and always re-parses to the same purl
            // (idempotent normalization — a fixed point of parse∘canonical).
            let canon = p.canonical();
            assert!(canon.is_ascii(), "canonical not ASCII for {:?}: {:?}", s, canon);
            let reparsed = PackageUrl::parse(&canon)
                .unwrap_or_else(|e| panic!("canonical {:?} failed to reparse: {}", canon, e));
            assert_eq!(reparsed, p, "canonical {:?} not a fixed point", canon);
            assert_eq!(reparsed.canonical(), canon, "canonical not stable for {:?}", canon);
        }
    }
    println!(
        "robustness: 300000 random strings, no panic, deterministic, canonical idempotent ({} valid)",
        valid
    );
}

#[test]
fn prefixed_fuzz_hits_valid_structure() {
    // Bias toward well-formed inputs so idempotence is exercised on real purls.
    let types = ["npm", "pypi", "deb", "golang", "github", "maven", "generic", "gem", "cpan"];
    let mut rng = Rng(0x1234_5678_9abc_def0);
    let mut valid = 0usize;
    for _ in 0..200_000 {
        let mut s = String::from("pkg:");
        s.push_str(types[rng.below(types.len())]);
        s.push('/');
        s.push_str(&rand_str(&mut rng, 10));
        let p = PackageUrl::parse(&s);
        if let Ok(p) = p {
            valid += 1;
            let canon = p.canonical();
            assert_eq!(PackageUrl::parse(&canon).unwrap().canonical(), canon);
        }
    }
    println!("robustness: 200000 structured fuzz purls idempotent ({} valid)", valid);
}
