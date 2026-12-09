//! Robustness: no input, however malformed, may panic; and the fast detector
//! must agree with the ground-truth divergence on *every* input, not only the
//! recorded corpus. (Proof sketch: a literal `;` always leaves Node with a pair
//! Go drops, and an empty-value segment always leaves Go/Node with a pair
//! Python drops — so `hazards().is_empty() == !diverges()` holds universally.)

use qsguard::{diverges, hazards, parse, Policy};

/// Tiny deterministic xorshift64 PRNG — no external dependencies.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn byte(&mut self) -> u8 {
        // bias toward query-significant characters
        const ALPHABET: &[u8] = b"ab=&;%+ 12[]./-_\x00\xff";
        let r = self.next();
        if r & 1 == 0 {
            ALPHABET[(r >> 1) as usize % ALPHABET.len()]
        } else {
            (r >> 8) as u8
        }
    }
}

#[test]
fn fuzz_no_panic_and_detector_invariant() {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let policies = [Policy::go(), Policy::python(), Policy::node(), Policy::strict()];
    let mut checked = 0u64;
    for _ in 0..200_000 {
        let len = (rng.next() % 48) as usize;
        let mut q = alloc_bytes(len);
        for b in q.iter_mut() {
            *b = rng.byte();
        }
        for pol in policies {
            let p = parse(&q, pol);
            // accessor paths must not panic either
            if let Some((k, _)) = p.pairs.first() {
                let _ = p.get_all(k);
                let _ = p.first(k);
            }
            let _ = p.keys();
        }
        // universal invariant: the heuristic equals the ground truth
        assert_eq!(
            hazards(&q).is_empty(),
            !diverges(&q),
            "detector invariant broke on {:?}",
            q
        );
        checked += 1;
        let _ = &mut q;
    }
    assert_eq!(checked, 200_000);
    println!("robustness: 200000 random inputs, no panic, detector==divergence invariant holds");
}

fn alloc_bytes(len: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(len);
    v.resize(len, 0u8);
    v
}

#[test]
fn long_inputs_are_linear_and_safe() {
    // a very long query must parse without panic or pathological blowup
    let mut q = Vec::new();
    for i in 0..5000 {
        if i > 0 {
            q.push(b'&');
        }
        q.extend_from_slice(b"k=v");
    }
    let p = parse(&q, Policy::strict());
    assert_eq!(p.pairs.len(), 5000);
    assert!(hazards(&q).is_empty());
    println!("robustness: 5000-pair query parsed cleanly");
}
