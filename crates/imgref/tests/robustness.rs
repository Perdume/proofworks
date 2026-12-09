//! Robustness: 200k pseudo-random inputs never panic, and the canonical form is
//! stable (re-parsing it yields the same string and the same divergence verdict).

use imgref::{is_divergent, normalize};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

// Alphabet that exercises every branch: path chars, separators, registry
// chars, tag/digest delimiters, uppercase, and a few invalid bytes.
const ALPHA: &[u8] = b"abcdefghijnopqrxyz0129.-_:/@ABCMNZ[]*! ";

#[test]
fn random_inputs_never_panic_and_canonical_is_stable() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let mut ok = 0u64;
    let mut divergent = 0u64;
    let mut buf = String::new();
    for _ in 0..200_000u64 {
        buf.clear();
        let len = (rng.next() % 40) as usize;
        for _ in 0..len {
            let c = ALPHA[(rng.next() as usize) % ALPHA.len()];
            buf.push(c as char);
        }
        let d1 = is_divergent(&buf);
        if let Ok(r) = normalize(&buf) {
            ok += 1;
            let canon = r.canonical();
            // Idempotence: the canonical form re-parses to itself.
            let r2 = normalize(&canon).expect("canonical form must re-parse");
            assert_eq!(r2.canonical(), canon, "canonical not idempotent for {buf:?}");
            // Divergence verdict is a property of the reference, not the spelling.
            assert_eq!(
                is_divergent(&canon),
                d1,
                "is_divergent changed under canonicalization for {buf:?}"
            );
            if d1 {
                divergent += 1;
            }
        }
    }
    assert!(ok > 1_000, "expected many valid refs among random inputs, got {ok}");
    println!(
        "robustness: 200000 random inputs, no panic; {ok} parsed, canonical idempotent, divergence stable ({divergent} divergent)"
    );
}

#[test]
fn canonical_round_trips_for_crafted_refs() {
    let samples = [
        "nginx",
        "nginx:1.25",
        "ghcr.io/owner/repo:main",
        "quay.io/a/b/c:v1.2.3",
        "localhost:5000/team/app:dev",
        "registry.k8s.io/pause:3.9",
        "docker.io/library/busybox",
    ];
    for s in samples {
        let canon = normalize(s).unwrap().canonical();
        let again = normalize(&canon).unwrap().canonical();
        assert_eq!(canon, again, "round-trip mismatch for {s:?}");
    }
    println!("robustness: crafted references canonicalize stably ({} samples)", samples.len());
}
