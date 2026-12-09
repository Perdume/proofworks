//! From test results to the interaction to blame.
//!
//! Given which rows (tests) failed, an interaction is **innocent** if it appears
//! in a passing row. In a `(d̄, t)`-locating array, when at most `d` interactions of
//! strength `t` cause every failure (and nothing else does), exactly one set of at
//! most `d` interactions has the failing rows as its row set; [`locate`] finds it.
//! When the assumption does not hold (more faults, a fault of another strength,
//! flaky tests), the result says so: no set matches, and the suspects
//! (interactions that appear only in failing rows) are listed.

use alloc::vec::Vec;

use crate::array::Array;
use crate::interact::{Interaction, Tuples};
use crate::verify::row_masks;

/// What the failing rows say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnosis {
    /// Sets of at most `d` interactions whose row set is exactly the failing rows.
    /// `[[]]` (the empty set) when no row failed.
    pub explanations: Vec<Vec<Interaction>>,
    /// Interactions of strength `t` that appear in no passing row (and in some row).
    pub suspects: Vec<Interaction>,
    /// Interactions of lower strength (1..t) whose row set is exactly the failing rows.
    pub lower: Vec<Interaction>,
}

impl Diagnosis {
    /// One explanation and it is not empty.
    pub fn unique(&self) -> Option<&Vec<Interaction>> {
        (self.explanations.len() == 1).then(|| &self.explanations[0])
    }
}

/// Explains failing rows `fail` (one flag per row) with sets of at most `d` (1 or 2)
/// interactions of strength `t`. Also reports lower-strength interactions with the same rows.
pub fn locate(a: &Array, t: usize, d: usize, fail: &[bool]) -> Diagnosis {
    assert_eq!(fail.len(), a.rows, "one result per row");
    assert!(d == 1 || d == 2, "d must be 1 or 2");
    let w = a.rows.div_ceil(64).max(1);
    let mut f = alloc::vec![0u64; w];
    for (r, &x) in fail.iter().enumerate() {
        if x {
            f[r / 64] |= 1 << (r % 64);
        }
    }
    let tu = Tuples::new(&a.levels, t);
    let (_, masks) = row_masks(a, &tu);
    let mask = |i: usize| &masks[i * w..(i + 1) * w];
    let subset = |x: &[u64]| x.iter().zip(&f).all(|(a, b)| a & !b == 0);
    let nonzero = |x: &[u64]| x.iter().any(|&y| y != 0);
    let sus: Vec<usize> = (0..tu.interactions()).filter(|&i| nonzero(mask(i)) && subset(mask(i))).collect();
    let mut explanations = Vec::new();
    if !nonzero(&f) {
        explanations.push(Vec::new());
    }
    for &i in &sus {
        if mask(i) == &f[..] {
            explanations.push(alloc::vec![tu.decode(i)]);
        }
    }
    if d == 2 {
        let mut u = alloc::vec![0u64; w];
        for x in 0..sus.len() {
            for y in x + 1..sus.len() {
                for z in 0..w {
                    u[z] = mask(sus[x])[z] | mask(sus[y])[z];
                }
                if u == f {
                    explanations.push(alloc::vec![tu.decode(sus[x]), tu.decode(sus[y])]);
                }
            }
        }
    }
    let mut lower = Vec::new();
    if nonzero(&f) {
        for s in 1..t {
            let lt = Tuples::new(&a.levels, s);
            let (_, lm) = row_masks(a, &lt);
            for i in 0..lt.interactions() {
                if &lm[i * w..(i + 1) * w] == &f[..] {
                    lower.push(lt.decode(i));
                }
            }
        }
    }
    Diagnosis { explanations, suspects: sus.iter().map(|&i| tu.decode(i)).collect(), lower }
}

/// Simulated test results: row `r` fails iff it contains one of `faults`.
pub fn simulate(a: &Array, faults: &[Interaction]) -> Vec<bool> {
    (0..a.rows).map(|r| faults.iter().any(|f| f.iter().all(|&(c, s)| a.get(r, c) == s))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::array::Spec;

    #[test]
    fn locates_every_single_fault_of_a_locating_array() {
        let lv = alloc::vec![2u8, 3, 2, 2];
        let p = crate::anneal::Params { seed: 4, ..Default::default() };
        let g = crate::anneal::generate(&lv, &Spec::PAIRWISE, &crate::anneal::GenOptions { params: p, ..Default::default() }, &mut || false).unwrap();
        let a = g.array;
        assert!(crate::verify::check(&a, &Spec::PAIRWISE).is_ok());
        let tu = Tuples::new(&lv, 2);
        for i in 0..tu.interactions() {
            let fault = tu.decode(i);
            let res = simulate(&a, core::slice::from_ref(&fault));
            let dg = locate(&a, 2, 1, &res);
            assert_eq!(dg.unique(), Some(&alloc::vec![fault.clone()]));
        }
        let none = locate(&a, 2, 1, &alloc::vec![false; a.rows]);
        assert_eq!(none.unique(), Some(&Vec::new()));
    }
}
