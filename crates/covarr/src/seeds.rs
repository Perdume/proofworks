//! Chooses the smallest algebraic starting array for a uniform instance
//! CA(N; t, k, v) by combining the constructions in [`crate::construct`].
//! Every candidate is re-verified before it is returned.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::array::{Array, Sym};
use crate::construct::*;
use crate::gf::{Field, prime_power};
use crate::verify::verify_uniform;

/// A verified construction and a short description of how it was built.
#[derive(Clone, Debug)]
pub struct Built {
    pub array: Array,
    pub how: String,
}

/// Memoizing search over the recursive constructions.
#[derive(Default)]
pub struct Constructor {
    memo: BTreeMap<(usize, usize, u16), Option<Built>>,
}

fn full_factorial(k: usize, v: u16) -> Array {
    let mut a = Array::uniform(k, v);
    let n = (v as usize).pow(k as u32);
    let mut row = alloc::vec![0 as Sym; k];
    for mut x in 0..n {
        for c in (0..k).rev() {
            row[c] = (x % v as usize) as Sym;
            x /= v as usize;
        }
        a.push_row(&row);
    }
    a
}

impl Constructor {
    /// New, empty memo.
    pub fn new() -> Self {
        Self::default()
    }

    /// Smallest verified construction for CA(t, k, v), if any applies.
    pub fn best(&mut self, t: usize, k: usize, v: u16) -> Option<Built> {
        if let Some(b) = self.memo.get(&(t, k, v)) {
            return b.clone();
        }
        let r = self.compute(t, k, v);
        self.memo.insert((t, k, v), r.clone());
        r
    }

    fn compute(&mut self, t: usize, k: usize, v: u16) -> Option<Built> {
        if k == 0 || v == 0 || t == 0 {
            return None;
        }
        let vv = v as usize;
        let mut cands: Vec<Built> = Vec::new();
        let push = |a: Array, how: String, cands: &mut Vec<Built>| {
            let a = if a.cols() > k { a.truncate_cols(k) } else { a };
            if a.cols() == k && a.uniform_level() == Some(v) {
                cands.push(Built { array: a, how });
            }
        };
        if k <= t {
            if vv.checked_pow(k as u32).is_some_and(|n| n <= 1_000_000) {
                push(full_factorial(k, v), format!("full factorial {v}^{k}"), &mut cands);
            }
            return cands.pop();
        }
        // Bush OA over the smallest suitable prime powers, fused down to v.
        let mut q = vv.max(t).max(2);
        let mut tries = 0;
        while tries < 3 && q <= 4096 {
            if prime_power(q).is_some() && q + 1 >= k.min(q + 1) {
                let ok_cols = q + 1 >= k || (t == 3 && prime_power(q).map(|p| p.0) == Some(2) && q + 2 >= k);
                if ok_cols && q.checked_pow(t as u32).is_some_and(|n| n <= 2_000_000) {
                    let a = if q + 1 >= k { bush(q, t) } else { bush_hyperoval(q) };
                    if let Some(a) = a {
                        let a = a.truncate_cols(k);
                        let a = if q as u16 != v { a.fuse(&alloc::vec![v; k]) } else { a };
                        push(a, format!("Bush OA(q={q}, t={t}){}", if q as u16 != v { " fused" } else { "" }), &mut cands);
                    }
                    tries += 1;
                }
            }
            q += 1;
            if q > vv.max(t) * 4 + 8 {
                break;
            }
        }
        if t == 2 && v == 2 {
            push(kleitman_spencer(k), "Kleitman-Spencer".into(), &mut cands);
        }
        if v == 2 && t == 3 {
            // Plackett-Burman (Hadamard) designs of projectivity 3, and fold-overs.
            let mut n = (k + 1).div_ceil(4) * 4;
            for _ in 0..3 {
                if let Some(a) = hadamard_oa2(n) {
                    push(a, format!("Hadamard({n}) strength-2 OA, projectivity 3"), &mut cands);
                }
                n += 4;
            }
            let n = k.div_ceil(4) * 4;
            if let Some(a) = hadamard_foldover(n) {
                push(a, format!("Hadamard({n}) fold-over"), &mut cands);
            }
        }
        if v == 2 && t == 4 {
            let n = k.div_ceil(4) * 4;
            if let Some(a) = hadamard_foldover(n) {
                push(a, format!("Hadamard({n}) fold-over"), &mut cands);
            }
        }
        // Recursive constructions (only when they can beat what we have).
        if t == 2 && k >= 4 {
            let mut k1 = 2;
            while k1 * k1 <= k {
                let k2 = k.div_ceil(k1);
                if let (Some(a), Some(b)) = (self.best(2, k1, v), self.best(2, k2, v)) {
                    let p = product2(&make_constant_rows(&a.array), &make_constant_rows(&b.array));
                    push(p, format!("product [{}] x [{}]", a.how, b.how), &mut cands);
                }
                k1 += 1;
            }
        }
        if t == 3 && k >= 4 {
            let h = k.div_ceil(2);
            if let (Some(a), Some(b)) = (self.best(3, h, v), self.best(2, h, v)) {
                push(roux3(&a.array, &b.array), format!("Roux doubling [{}] + (v-1)[{}]", a.how, b.how), &mut cands);
            }
        }
        // Keep the smallest candidate that verifies.
        cands.sort_by_key(|b| b.array.rows());
        for mut b in cands {
            if verify_uniform(&b.array, t).ok() {
                let before = b.array.rows();
                b.array = drop_redundant_rows(&b.array, t);
                if b.array.rows() < before {
                    b.how = format!("{} minus {} redundant rows", b.how, before - b.array.rows());
                }
                return Some(b);
            }
        }
        let _ = Field::new;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_constructions() {
        let mut c = Constructor::new();
        assert_eq!(c.best(2, 4, 3).unwrap().array.rows(), 9);
        assert_eq!(c.best(3, 20, 2).unwrap().array.rows(), 18);
        assert_eq!(c.best(3, 11, 2).unwrap().array.rows(), 12);
        assert_eq!(c.best(4, 12, 2).unwrap().array.rows(), 24);
        assert_eq!(c.best(2, 100, 2).unwrap().array.rows(), 10);
        assert_eq!(c.best(3, 6, 5).unwrap().array.rows(), 125);
        let b = c.best(2, 400, 7).unwrap();
        assert!(b.array.rows() <= 140, "{} {}", b.array.rows(), b.how);
        assert!(verify_uniform(&b.array, 2).ok());
    }
}
