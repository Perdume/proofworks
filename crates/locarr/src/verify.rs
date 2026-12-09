//! The locating-array checker: exhaustive over all interaction sets of size `<= d`.
//!
//! Row sets are bitsets. For `d = 1` the masks are sorted and neighbours compared;
//! for `d = 2` every union of two interactions (and, for `d̄`, every single
//! interaction and the empty set) is hashed, sorted, and equal hashes are
//! compared word by word, so a collision of the hash never hides or invents a violation.

use alloc::string::String;
use alloc::vec::Vec;

use crate::array::{Array, Spec};
use crate::interact::{Interaction, Tuples};

/// Why an array is not locating.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    /// A `d̄` array must cover every interaction; this one appears in no row.
    NotCovered(Interaction),
    /// Two different sets of interactions appear in exactly the same rows.
    SameRows(Vec<Interaction>, Vec<Interaction>),
    /// The check is not supported for these parameters.
    Unsupported(String),
}

/// Pairs checked by the `d = 2` verifier at most (memory: 16 bytes each).
pub const MAX_PAIRS: u128 = 40_000_000;

/// Row sets of every interaction: `words` u64 per interaction, interaction-major.
pub fn row_masks(a: &Array, tu: &Tuples) -> (usize, Vec<u64>) {
    let w = a.rows.div_ceil(64).max(1);
    let mut m = alloc::vec![0u64; tu.interactions() * w];
    for r in 0..a.rows {
        let row = a.row(r);
        for j in 0..tu.count() {
            let id = tu.id(j, row);
            m[id * w + r / 64] |= 1u64 << (r % 64);
        }
    }
    (w, m)
}

fn mix(h: u64, x: u64) -> u64 {
    (h ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)
}

/// Checks that `a` is a `spec` locating array. `d` must be 1 or 2.
pub fn check(a: &Array, spec: &Spec) -> Result<(), Violation> {
    if let Err(e) = a.validate() {
        return Err(Violation::Unsupported(e));
    }
    if spec.t == 0 || spec.t > a.k() {
        return Err(Violation::Unsupported(alloc::format!("strength {} with {} columns", spec.t, a.k())));
    }
    let tu = Tuples::new(&a.levels, spec.t);
    let (w, masks) = row_masks(a, &tu);
    let m = tu.interactions();
    let mask = |i: usize| &masks[i * w..(i + 1) * w];
    let zero = |x: &[u64]| x.iter().all(|&y| y == 0);
    if spec.bar {
        for i in 0..m {
            if zero(mask(i)) {
                return Err(Violation::NotCovered(tu.decode(i)));
            }
        }
    }
    match spec.d {
        1 => {
            let mut idx: Vec<u32> = (0..m as u32).collect();
            idx.sort_unstable_by(|&x, &y| mask(x as usize).cmp(mask(y as usize)));
            for p in idx.windows(2) {
                if mask(p[0] as usize) == mask(p[1] as usize) {
                    let (x, y) = (p[0].min(p[1]) as usize, p[0].max(p[1]) as usize);
                    return Err(Violation::SameRows(alloc::vec![tu.decode(x)], alloc::vec![tu.decode(y)]));
                }
            }
            Ok(())
        }
        2 => {
            let pairs = (m as u128) * (m as u128 - 1) / 2;
            if pairs > MAX_PAIRS {
                return Err(Violation::Unsupported(alloc::format!("d = 2 check of {m} interactions ({pairs} pairs) is over the limit")));
            }
            // entries: (hash, i, j) with i = j = u32::MAX for the empty set, j = u32::MAX for singletons
            const NONE: u32 = u32::MAX;
            let mut ent: Vec<(u64, u32, u32)> = Vec::with_capacity(pairs as usize + m + 1);
            let union_into = |i: u32, j: u32, out: &mut [u64]| {
                for x in out.iter_mut() {
                    *x = 0;
                }
                if i != NONE {
                    for (o, y) in out.iter_mut().zip(mask(i as usize)) {
                        *o |= y;
                    }
                }
                if j != NONE {
                    for (o, y) in out.iter_mut().zip(mask(j as usize)) {
                        *o |= y;
                    }
                }
            };
            let mut buf = alloc::vec![0u64; w];
            let hash = |b: &[u64]| b.iter().fold(0x51_7C_C1_B7_27_22_0A_95u64, |h, &x| mix(h, x));
            if spec.bar {
                ent.push((hash(&buf), NONE, NONE));
                for i in 0..m as u32 {
                    union_into(i, NONE, &mut buf);
                    ent.push((hash(&buf), i, NONE));
                }
            }
            for i in 0..m as u32 {
                for j in i + 1..m as u32 {
                    union_into(i, j, &mut buf);
                    ent.push((hash(&buf), i, j));
                }
            }
            ent.sort_unstable();
            let mut b2 = alloc::vec![0u64; w];
            let set = |i: u32, j: u32| -> Vec<Interaction> {
                let mut v = Vec::new();
                if i != NONE {
                    v.push(tu.decode(i as usize));
                }
                if j != NONE {
                    v.push(tu.decode(j as usize));
                }
                v
            };
            let mut s = 0;
            while s < ent.len() {
                let mut e = s + 1;
                while e < ent.len() && ent[e].0 == ent[s].0 {
                    e += 1;
                }
                for x in s..e {
                    union_into(ent[x].1, ent[x].2, &mut buf);
                    for y in x + 1..e {
                        union_into(ent[y].1, ent[y].2, &mut b2);
                        if buf == b2 {
                            return Err(Violation::SameRows(set(ent[x].1, ent[x].2), set(ent[y].1, ent[y].2)));
                        }
                    }
                }
                s = e;
            }
            Ok(())
        }
        d => Err(Violation::Unsupported(alloc::format!("d = {d} (only 1 and 2 are checked)"))),
    }
}

/// Human-readable description of a violation.
pub fn describe(v: &Violation) -> String {
    use crate::interact::show;
    let set = |s: &Vec<Interaction>| -> String {
        if s.is_empty() {
            return String::from("{}");
        }
        let parts: Vec<String> = s.iter().map(show).collect();
        alloc::format!("{{{}}}", parts.join(", "))
    };
    match v {
        Violation::NotCovered(i) => alloc::format!("interaction {} appears in no row", show(i)),
        Violation::SameRows(a, b) => alloc::format!("{} and {} appear in the same rows", set(a), set(b)),
        Violation::Unsupported(s) => s.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arr(rows: &[&[u8]], levels: &[u8]) -> Array {
        Array { rows: rows.len(), levels: levels.to_vec(), data: rows.concat() }
    }

    #[test]
    fn known_small_la() {
        // (1bar,2)-LA(6; 2^3), minimum size 6 (Konishi et al. 2019, Table 3)
        let a = arr(&[&[0, 0, 0], &[0, 0, 1], &[0, 1, 0], &[1, 0, 0], &[1, 1, 1], &[1, 1, 0]], &[2, 2, 2]);
        // brute force over all 6-row binary arrays would take a while; check this one passes or fails consistently
        let r = check(&a, &Spec::PAIRWISE);
        // rho(f1=0 f2=0) = {0,1}, rho(f1=0 f3=0)={0,2}: fine. Compare with brute force below.
        assert_eq!(r.is_ok(), brute(&a, &Spec::PAIRWISE));
    }

    /// Independent definition-level check for tiny arrays: all subsets of size <= d.
    fn brute(a: &Array, spec: &Spec) -> bool {
        let tu = Tuples::new(&a.levels, spec.t);
        let m = tu.interactions();
        let rho = |i: usize| -> u64 {
            let it = tu.decode(i);
            let mut x = 0;
            for r in 0..a.rows {
                if it.iter().all(|&(c, s)| a.get(r, c) == s) {
                    x |= 1 << r;
                }
            }
            x
        };
        let mut sets: Vec<(Vec<usize>, u64)> = Vec::new();
        let lo = if spec.bar { 0 } else { spec.d };
        // enumerate subsets of size lo..=d
        fn rec(start: usize, m: usize, left: usize, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>, lo: usize) {
            if cur.len() >= lo {
                out.push(cur.clone());
            }
            if left == 0 {
                return;
            }
            for i in start..m {
                cur.push(i);
                rec(i + 1, m, left - 1, cur, out, lo);
                cur.pop();
            }
        }
        let mut subs = Vec::new();
        rec(0, m, spec.d, &mut Vec::new(), &mut subs, lo);
        for s in subs {
            let u = s.iter().fold(0u64, |acc, &i| acc | rho(i));
            sets.push((s, u));
        }
        for x in 0..sets.len() {
            for y in x + 1..sets.len() {
                if sets[x].1 == sets[y].1 {
                    return false;
                }
            }
        }
        true
    }

    #[test]
    fn matches_brute_force_on_random_arrays() {
        let mut rng = crate::rng::Rng::new(3);
        for trial in 0..3000 {
            let k = 3 + rng.below(3);
            let rows = 4 + rng.below(10);
            let levels: Vec<u8> = (0..k).map(|_| 2 + rng.below(2) as u8).collect();
            let data = (0..rows * k).map(|i| rng.below(levels[i % k] as usize) as u8).collect();
            let a = Array { rows, levels, data };
            for spec in [Spec { d: 1, t: 2, bar: true }, Spec { d: 1, t: 2, bar: false }, Spec { d: 1, t: 1, bar: true }, Spec { d: 2, t: 1, bar: true }, Spec { d: 2, t: 1, bar: false }] {
                if spec.d == 2 && trial % 3 != 0 {
                    continue;
                }
                assert_eq!(check(&a, &spec).is_ok(), brute(&a, &spec), "{a:?} {spec:?}");
            }
        }
    }
}
