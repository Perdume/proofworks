#![allow(dead_code)]

use satkit::{Cnf, Lit, Var, Wcnf};

/// SplitMix64: small, seedable, good enough for test inputs.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
    pub fn lit(&mut self, nvars: u32) -> Lit {
        Var::new(self.below(nvars as u64) as u32).lit(self.chance(1, 2))
    }
}

/// A random CNF: `nvars` variables, `nclauses` clauses of length 1..=4 (mostly 3).
pub fn random_cnf(rng: &mut Rng, nvars: u32, nclauses: usize) -> Cnf {
    let mut cnf = Cnf::with_vars(nvars);
    for _ in 0..nclauses {
        let len = match rng.below(100) {
            0..=1 => 1,
            2..=9 => 2,
            10..=84 => 3,
            _ => 4,
        };
        let c: Vec<Lit> = (0..len).map(|_| rng.lit(nvars)).collect();
        cnf.push(&c);
    }
    cnf
}

pub fn eval(c: &[Lit], bits: u64) -> bool {
    c.iter().any(|l| ((bits >> l.var().index()) & 1 == 1) == l.is_positive())
}

/// A satisfying assignment of `n` variables (n <= 16) for `cnf` and the unit `assumptions`,
/// by enumerating all 2^n assignments as bit sets: `Some(bits)` or `None`.
pub fn brute_sat(cnf: &Cnf, n: u32, assumptions: &[Lit]) -> Option<u64> {
    assert!(n <= 16);
    let words = (1usize << n).div_ceil(64);
    // var_mask[v][w]: assignments (bit index = assignment) where variable v is true.
    let var_mask: Vec<Vec<u64>> = (0..n)
        .map(|v| {
            (0..words)
                .map(|w| {
                    let mut m = 0u64;
                    for b in 0..64 {
                        let a = (w * 64 + b) as u64;
                        if a < (1u64 << n) && (a >> v) & 1 == 1 {
                            m |= 1 << b;
                        }
                    }
                    m
                })
                .collect()
        })
        .collect();
    let mut all: Vec<u64> = (0..words)
        .map(|w| {
            let valid = (1u64 << n).saturating_sub((w * 64) as u64).min(64);
            if valid == 64 { u64::MAX } else { (1u64 << valid) - 1 }
        })
        .collect();
    let apply = |c: &[Lit], all: &mut Vec<u64>| {
        for w in 0..words {
            let mut m = 0u64;
            for l in c {
                let vm = var_mask[l.var().index()][w];
                m |= if l.is_positive() { vm } else { !vm };
            }
            all[w] &= m;
        }
    };
    for c in cnf.clauses() {
        apply(c, &mut all);
    }
    for &a in assumptions {
        apply(&[a], &mut all);
    }
    for (w, &m) in all.iter().enumerate() {
        if m != 0 {
            return Some((w * 64) as u64 + m.trailing_zeros() as u64);
        }
    }
    None
}

/// Optimum of a WCNF by enumeration (`None`: hard clauses unsatisfiable).
pub fn brute_maxsat(w: &Wcnf, n: u32) -> Option<u64> {
    let mut best: Option<u64> = None;
    for bits in 0..(1u64 << n) {
        if !w.hard.clauses().all(|c| eval(c, bits)) {
            continue;
        }
        let cost: u64 = w.soft.clauses().enumerate().filter(|(_, c)| !eval(c, bits)).map(|(i, _)| w.weights[i]).sum();
        if best.is_none_or(|b| cost < b) {
            best = Some(cost);
        }
    }
    best
}

pub fn bits_to_model(bits: u64, n: u32) -> Vec<bool> {
    (0..n).map(|v| (bits >> v) & 1 == 1).collect()
}
