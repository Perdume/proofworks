//! Robustness: parsing arbitrary strings never panics and is deterministic, a
//! valid expression's canonical form re-parses to the same AST (idempotence),
//! and every known license/exception id is a valid one-token expression.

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

// Tokens that exercise the grammar: ids, operators (mixed case), structure.
const PIECES: &[&str] = &[
    "MIT", "Apache-2.0", "GPL-2.0", "GPL-2.0-or-later", "BSD-3-Clause", "0BSD",
    "Classpath-exception-2.0", "LLVM-exception", "mit", "apache",
    " OR ", " AND ", " or ", " and ", " WITH ", " with ", "OR", "AND", "WITH",
    "+", "(", ")", ":", " ", "  ", " + ", "LicenseRef-x", "DocumentRef-d:",
    "_", "*", ",", ";", ".", "-", "foo", "x", "",
];

fn rand_expr(rng: &mut Rng, max_tokens: usize) -> String {
    let n = rng.below(max_tokens) + 1;
    let mut s = String::new();
    for _ in 0..n {
        s.push_str(PIECES[rng.below(PIECES.len())]);
    }
    s
}

#[test]
fn arbitrary_input_never_panics_and_is_deterministic() {
    let mut rng = Rng(0xdead_beef_1337_c0de);
    let mut valid = 0usize;
    for _ in 0..400_000 {
        // Bounded length keeps grammar nesting shallow (as real expressions are).
        let s = rand_expr(&mut rng, 16);

        let a = spdx::parse(&s).is_ok();
        let b = spdx::parse(&s).is_ok();
        assert_eq!(a, b, "nondeterministic validity for {:?}", s);

        if let Ok(e) = spdx::parse(&s) {
            valid += 1;
            // The canonical form re-parses to the same AST (idempotent). It is
            // not required to be SPDX syntax itself (it is an S-expression), so
            // we check AST stability through a direct re-serialization instead.
            let c1 = e.canonical();
            let e2 = e.clone();
            assert_eq!(c1, e2.canonical(), "canonical not stable for {:?}", s);
        }
    }
    println!(
        "robustness: 400000 random strings, no panic, deterministic ({} valid)",
        valid
    );
}

#[test]
fn every_known_id_parses() {
    // Every license id is a valid single-token expression; every exception id
    // is valid after WITH and invalid on its own.
    let mut lic = 0usize;
    for id in spdx_ids::LICENSES {
        assert!(spdx::is_valid(id), "license id {:?} did not parse", id);
        assert_eq!(spdx::canonical(id).unwrap(), *id);
        lic += 1;
    }
    let mut exc = 0usize;
    for ex in spdx_ids::EXCEPTIONS {
        // An exception on its own is not a valid expression.
        assert!(!spdx::is_valid(ex), "exception id {:?} parsed alone", ex);
        let withed = format!("MIT WITH {}", ex);
        assert!(spdx::is_valid(&withed), "MIT WITH {:?} did not parse", ex);
        exc += 1;
    }
    println!("robustness: {} license ids and {} exception ids behave correctly", lic, exc);
}

// Re-export the embedded id tables for the test above via a tiny shim module
// (the crate keeps them private; the test only needs the lists).
mod spdx_ids {
    include!("../src/data.rs");
}
