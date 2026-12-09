//! Canonical infix form: for every valid corpus expression and for random
//! trees, `infix()` is a valid SPDX expression that parses back to the same
//! tree, is a fixed point, and uses only the parentheses the tree needs.

mod corpus;

use corpus::CASES;
use spdx::Expr;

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

const IDS: &[&str] = &[
    "MIT", "Apache-2.0", "GPL-2.0", "GPL-2.0-only", "GPL-3.0-or-later", "BSD-3-Clause", "0BSD", "ISC",
    "LicenseRef-x", "DocumentRef-d:LicenseRef-y",
];
const EXCEPTIONS: &[&str] = &["Classpath-exception-2.0", "LLVM-exception"];

fn rand_tree(rng: &mut Rng, depth: usize) -> Expr {
    if depth == 0 || rng.below(3) == 0 {
        let id = IDS[rng.below(IDS.len())];
        let is_ref = id.contains("Ref-");
        return Expr::Simple {
            id: id.into(),
            plus: !is_ref && rng.below(4) == 0,
            exception: (rng.below(4) == 0).then(|| EXCEPTIONS[rng.below(EXCEPTIONS.len())].into()),
        };
    }
    let l = Box::new(rand_tree(rng, depth - 1));
    let r = Box::new(rand_tree(rng, depth - 1));
    if rng.below(2) == 0 { Expr::And(l, r) } else { Expr::Or(l, r) }
}

/// Minimal: removing any single pair of parentheses changes the tree or
/// makes the string invalid.
fn parens_are_needed(e: &Expr, s: &str) -> bool {
    let b = s.as_bytes();
    let mut stack = Vec::new();
    let mut pairs = Vec::new();
    for (i, &c) in b.iter().enumerate() {
        if c == b'(' {
            stack.push(i);
        } else if c == b')' {
            pairs.push((stack.pop().unwrap(), i));
        }
    }
    pairs.iter().all(|&(o, c)| {
        let mut t = String::with_capacity(s.len());
        t.push_str(&s[..o]);
        t.push_str(&s[o + 1..c]);
        t.push_str(&s[c + 1..]);
        spdx::parse(&t).map_or(true, |x| x != *e)
    })
}

#[test]
fn infix_round_trips_on_the_corpus() {
    let mut n = 0;
    for c in CASES.iter().filter(|c| c.valid) {
        let e = spdx::parse(c.input).expect("corpus says valid");
        let s = e.infix();
        assert_eq!(spdx::parse(&s).as_ref(), Ok(&e), "{:?} -> {:?}", c.input, s);
        assert_eq!(spdx::canonical(&s).as_deref(), Some(c.ast), "oracle AST changed: {s:?}");
        assert_eq!(spdx::infix(&s).as_deref(), Some(s.as_str()), "not a fixed point: {s:?}");
        assert!(parens_are_needed(&e, &s), "redundant parentheses in {s:?}");
        n += 1;
    }
    println!("infix: {n} valid corpus expressions round-trip, fixed point, minimal parentheses");
}

#[test]
fn infix_round_trips_on_random_trees() {
    let mut rng = Rng(0x5eed_1f1c_0de5_0001);
    let n = 200_000;
    for _ in 0..n {
        let depth = rng.below(6);
        let e = rand_tree(&mut rng, depth);
        let s = e.infix();
        assert_eq!(spdx::parse(&s).as_ref(), Ok(&e), "{s:?}");
        if rng.below(16) == 0 {
            assert!(parens_are_needed(&e, &s), "redundant parentheses in {s:?}");
        }
    }
    println!("infix: {n} random trees round-trip through infix() and parse()");
}

#[test]
fn infix_examples() {
    let cases = [
        ("MIT", "MIT"),
        ("mit OR Apache-2.0", ""), // license ids are case-sensitive: invalid
        ("MIT or Apache-2.0", "MIT OR Apache-2.0"),
        ("(MIT)", "MIT"),
        ("MIT AND (Apache-2.0 OR ISC)", "MIT AND (Apache-2.0 OR ISC)"),
        ("(MIT AND Apache-2.0) OR ISC", "MIT AND Apache-2.0 OR ISC"),
        ("MIT AND Apache-2.0 AND ISC", "MIT AND Apache-2.0 AND ISC"),
        ("(MIT AND Apache-2.0) AND ISC", "(MIT AND Apache-2.0) AND ISC"),
        ("(MIT OR Apache-2.0) OR ISC", "(MIT OR Apache-2.0) OR ISC"),
        ("GPL-2.0+ with Classpath-exception-2.0", "GPL-2.0+ WITH Classpath-exception-2.0"),
        ("DocumentRef-d:LicenseRef-y", "DocumentRef-d:LicenseRef-y"),
    ];
    for (input, want) in cases {
        assert_eq!(spdx::infix(input).unwrap_or_default(), want, "{input:?}");
    }
}
