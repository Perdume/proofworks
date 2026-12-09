//! Covering perfect hash families (Sherwood, Martirosyan and Colbourn 2006).
//!
//! A CPHF(n; k, q, t) is an n x k array of nonzero vectors of GF(q)^t such
//! that every t columns are linearly independent in at least one row. Row r
//! and a vector x of GF(q)^t give the covering-array row
//! `(<x, h_{r,c}>)_c`: on t columns independent in row r the map
//! x -> (<x, h_{r,c}>)_c is onto GF(q)^t, so every t-tuple is covered. With
//! one shared zero row this is a CA(n(q^t - 1) + 1; t, k, q). In Sherwood's
//! affine form every vector starts with 1, the q constant rows are shared,
//! and the array has n(q^t - q) + q rows.
//!
//! For many columns this is the method of choice: the array grows with
//! log k, and a family for k = 60 columns of strength 3 over GF(5) (497
//! rows) takes a fraction of a second where greedy needs seconds for 695.
//!
//! [`search`] is a weighted tabu search over the cells of the family: pick an
//! uncovered t-set, try every cell of it in every row with every candidate
//! vector, and move to the best one. For a cell, the sets through it that
//! no other row covers are fixed by a vector off the hyperplane spanned by
//! the set's other t - 1 vectors, so a cell is scored for all candidates
//! from those hyperplanes' normal vectors at once. Sets that stay uncovered
//! at a local minimum gain weight (breakout).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::anneal::Stop;
use crate::array::{Array, Sym};
use crate::gf::Field;
use crate::rng::Rng;
use crate::space::{binomial, for_each_combination};

/// Largest q^t handled (tables of size about (q^t)^2 / (q - 1) bytes).
pub const MAX_QT: usize = 2048;
/// Largest number of t-sets of columns searched.
pub const MAX_SETS: usize = 3_000_000;

/// Arithmetic on GF(q)^t, vectors stored as base-q integers.
struct Space {
    q: usize,
    t: usize,
    qt: usize,
    add: Vec<u8>,
    mul: Vec<u8>,
    inv: Vec<u8>,
    neg: Vec<u8>,
    digits: Vec<u8>,
}

impl Space {
    fn new(q: usize, t: usize) -> Option<Space> {
        let f = Field::new(q)?;
        let qt = q.checked_pow(t as u32)?;
        if qt > MAX_QT || t > 8 || q > 256 {
            return None;
        }
        let mut add = vec![0u8; q * q];
        let mut mul = vec![0u8; q * q];
        for a in 0..q {
            for b in 0..q {
                add[a * q + b] = f.add(a, b) as u8;
                mul[a * q + b] = f.mul(a, b) as u8;
            }
        }
        let inv = (0..q).map(|a| if a == 0 { 0 } else { f.pow(a, q - 2) as u8 }).collect();
        let neg = (0..q).map(|a| f.neg(a) as u8).collect();
        let mut digits = vec![0u8; qt * t];
        for x in 0..qt {
            let mut y = x;
            for i in (0..t).rev() {
                digits[x * t + i] = (y % q) as u8;
                y /= q;
            }
        }
        Some(Space { q, t, qt, add, mul, inv, neg, digits })
    }

    fn vec(&self, x: usize) -> &[u8] {
        &self.digits[x * self.t..x * self.t + self.t]
    }

    fn index(&self, d: &[u8]) -> usize {
        d.iter().fold(0, |x, &y| x * self.q + y as usize)
    }

    fn dot(&self, a: usize, b: usize) -> u8 {
        let q = self.q;
        self.vec(a).iter().zip(self.vec(b)).fold(0u8, |s, (&x, &y)| self.add[s as usize * q + self.mul[x as usize * q + y as usize] as usize])
    }

    /// Row-reduces the `rows` x t matrix `m` in place; returns its rank and
    /// writes the pivot columns to `piv`.
    fn reduce(&self, m: &mut [u8], rows: usize, piv: &mut [usize]) -> usize {
        let (q, t) = (self.q, self.t);
        let mut rank = 0;
        for col in 0..t {
            if rank == rows {
                break;
            }
            let Some(p) = (rank..rows).find(|&r| m[r * t + col] != 0) else { continue };
            for j in 0..t {
                m.swap(rank * t + j, p * t + j);
            }
            let iv = self.inv[m[rank * t + col] as usize] as usize;
            for j in 0..t {
                m[rank * t + j] = self.mul[m[rank * t + j] as usize * q + iv];
            }
            for r in 0..rows {
                let f = m[r * t + col] as usize;
                if r != rank && f != 0 {
                    let nf = self.neg[f] as usize;
                    for j in 0..t {
                        let x = self.mul[nf * q + m[rank * t + j] as usize] as usize;
                        m[r * t + j] = self.add[m[r * t + j] as usize * q + x];
                    }
                }
            }
            piv[rank] = col;
            rank += 1;
        }
        rank
    }

    fn independent(&self, vs: &[u32]) -> bool {
        let t = self.t;
        let mut m = [0u8; 64];
        for (i, &v) in vs.iter().enumerate() {
            m[i * t..i * t + t].copy_from_slice(self.vec(v as usize));
        }
        let mut piv = [0usize; 8];
        self.reduce(&mut m[..vs.len() * t], vs.len(), &mut piv) == vs.len()
    }

    /// The normal vector (first nonzero coordinate 1) of t - 1 independent
    /// vectors, or `None` if they are dependent.
    fn normal(&self, vs: &[u32]) -> Option<usize> {
        let (q, t) = (self.q, self.t);
        let mut m = [0u8; 64];
        for (i, &v) in vs.iter().enumerate() {
            m[i * t..i * t + t].copy_from_slice(self.vec(v as usize));
        }
        let mut piv = [0usize; 8];
        if self.reduce(&mut m[..(t - 1) * t], t - 1, &mut piv) < t - 1 {
            return None;
        }
        let free = (0..t).find(|c| !piv[..t - 1].contains(c)).unwrap();
        let mut n = [0u8; 8];
        n[free] = 1;
        for r in 0..t - 1 {
            n[piv[r]] = self.neg[m[r * t + free] as usize];
        }
        let lead = *n[..t].iter().find(|&&x| x != 0).unwrap() as usize;
        let iv = self.inv[lead] as usize;
        for x in n[..t].iter_mut() {
            *x = self.mul[*x as usize * q + iv];
        }
        Some(self.index(&n[..t]))
    }
}

/// A covering perfect hash family: `rows[r][c]` is the vector of row r,
/// column c, as a base-q integer (first coordinate most significant).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    pub t: usize,
    pub q: usize,
    pub affine: bool,
    pub rows: Vec<Vec<u32>>,
}

/// Rows of the covering array of an n-row family.
pub fn array_rows(t: usize, q: usize, n: usize, affine: bool) -> usize {
    let qt = q.pow(t as u32);
    if affine { n * (qt - q) + q } else { n * (qt - 1) + 1 }
}

impl Family {
    /// Whether every t columns are independent in some row.
    pub fn is_covering(&self) -> bool {
        let Some(sp) = Space::new(self.q, self.t) else { return false };
        let k = self.rows.first().map_or(0, |r| r.len());
        let mut ok = true;
        let mut vs = vec![0u32; self.t];
        for_each_combination(k, self.t, |cols| {
            if ok {
                ok = self.rows.iter().any(|row| {
                    for (i, &c) in cols.iter().enumerate() {
                        vs[i] = row[c];
                    }
                    sp.independent(&vs)
                });
            }
        });
        ok
    }

    /// The covering array: for every row r and vector x, the row
    /// `(<x, h_{r,c}>)_c`; repeated constant rows are kept once.
    pub fn expand(&self) -> Array {
        let sp = Space::new(self.q, self.t).expect("field");
        let k = self.rows.first().map_or(0, |r| r.len());
        let mut a = Array::uniform(k, self.q as u16);
        let mut seen = vec![false; self.q];
        let mut row = vec![0 as Sym; k];
        for hr in &self.rows {
            for x in 0..sp.qt {
                for (c, &h) in hr.iter().enumerate() {
                    row[c] = sp.dot(x, h as usize) as Sym;
                }
                if row.iter().all(|&y| y == row[0]) {
                    if seen[row[0] as usize] {
                        continue;
                    }
                    seen[row[0] as usize] = true;
                }
                a.push_row(&row);
            }
        }
        a
    }

    /// The family as text, one line per row, vectors as digit strings.
    pub fn to_lines(&self) -> Vec<String> {
        let q = self.q;
        self.rows
            .iter()
            .map(|r| {
                let words: Vec<String> = r
                    .iter()
                    .map(|&v| {
                        let mut d = vec![0usize; self.t];
                        let mut y = v as usize;
                        for i in (0..self.t).rev() {
                            d[i] = y % q;
                            y /= q;
                        }
                        d.iter().map(|x| format!("{x}")).collect::<String>()
                    })
                    .collect();
                words.join(" ")
            })
            .collect()
    }
}

/// Weighted tabu search for a CPHF(n; k, q, t) (affine: Sherwood's form).
/// `max_work` bounds the inner-loop operations, so the result does not
/// depend on the machine. Returns `None` when the budget runs out or q is
/// not a prime power (or the instance is beyond [`MAX_QT`] / [`MAX_SETS`]).
#[allow(clippy::too_many_arguments)]
pub fn search(t: usize, k: usize, q: usize, n: usize, affine: bool, max_work: u64, rng: &mut Rng, stop: &mut dyn Stop) -> Option<Family> {
    if t < 2 || k < t || n == 0 || n > 16 {
        return None;
    }
    let sp = Space::new(q, t)?;
    let ns = binomial(k, t);
    if ns > MAX_SETS {
        return None;
    }
    let qt = sp.qt;
    let cands: Vec<u32> = (1..qt)
        .filter(|&x| {
            let d = sp.vec(x);
            if affine { d[0] == 1 } else { d.iter().find(|&&y| y != 0) == Some(&1) }
        })
        .map(|x| x as u32)
        .collect();
    // nz[i * nc + j]: the j-th candidate is off the hyperplane with normal
    // = the i-th projective point (the normals are projective points too).
    let points: Vec<u32> = (1..qt).filter(|&x| sp.vec(x).iter().find(|&&y| y != 0) == Some(&1)).map(|x| x as u32).collect();
    let mut point_index = vec![u32::MAX; qt];
    for (i, &p) in points.iter().enumerate() {
        point_index[p as usize] = i as u32;
    }
    let nc = cands.len();
    let mut nz = vec![false; points.len() * nc];
    for (i, &p) in points.iter().enumerate() {
        for (j, &w) in cands.iter().enumerate() {
            nz[i * nc + j] = sp.dot(p as usize, w as usize) != 0;
        }
    }
    let mut sets: Vec<u8> = Vec::with_capacity(ns * t);
    if k > 255 {
        return None;
    }
    for_each_combination(k, t, |c| sets.extend(c.iter().map(|&x| x as u8)));
    let set = |i: usize| &sets[i * t..i * t + t];
    let mut of_col: Vec<Vec<u32>> = vec![Vec::new(); k];
    for i in 0..ns {
        for &c in set(i) {
            of_col[c as usize].push(i as u32);
        }
    }
    let mut cell: Vec<Vec<u32>> = (0..n).map(|_| (0..k).map(|_| cands[rng.below(nc)]).collect()).collect();
    let mut vs = vec![0u32; t];
    let mut mask = vec![0u16; ns];
    for (i, m) in mask.iter_mut().enumerate() {
        for (r, row) in cell.iter().enumerate() {
            for (j, &c) in set(i).iter().enumerate() {
                vs[j] = row[c as usize];
            }
            if sp.independent(&vs) {
                *m |= 1 << r;
            }
        }
    }
    let mut unc: Vec<u32> = Vec::new();
    let mut pos = vec![u32::MAX; ns];
    for (i, &m) in mask.iter().enumerate() {
        if m == 0 {
            pos[i] = unc.len() as u32;
            unc.push(i as u32);
        }
    }
    let mut wt = vec![1i64; ns];
    let mut score = vec![0i64; nc];
    let mut tabu = vec![0u64; n * k];
    let tenure = 1 + (n * k) / 8;
    let mut work = 0u64;
    let mut step = 0u64;
    let mut others = vec![0u32; t - 1];
    while !unc.is_empty() {
        if work > max_work || (step % 64 == 0 && stop.expired()) {
            return None;
        }
        step += 1;
        let s = unc[rng.below(unc.len())] as usize;
        let (mut bgain, mut bm, mut ties) = (i64::MIN, (0usize, 0usize, 0u32), 0usize);
        for r in 0..n {
            for &c in set(s) {
                let c = c as usize;
                if tabu[r * k + c] > step {
                    continue;
                }
                let mut lose = 0i64;
                let mut crit = 0usize;
                for &si in &of_col[c] {
                    let m = mask[si as usize];
                    if m & !(1u16 << r) != 0 {
                        continue;
                    }
                    let mut j = 0;
                    for &x in set(si as usize) {
                        if x as usize != c {
                            others[j] = cell[r][x as usize];
                            j += 1;
                        }
                    }
                    let Some(nrm) = sp.normal(&others) else { continue };
                    let w = wt[si as usize];
                    if m != 0 {
                        lose += w;
                    }
                    let pi = point_index[nrm] as usize;
                    let row = &nz[pi * nc..pi * nc + nc];
                    for (sc, &z) in score.iter_mut().zip(row) {
                        if z {
                            *sc += w;
                        }
                    }
                    crit += 1;
                }
                work += of_col[c].len() as u64 + (crit * nc) as u64;
                let cur = cell[r][c];
                for (j, sc) in score.iter_mut().enumerate() {
                    let w = cands[j];
                    let gain = *sc - lose;
                    *sc = 0;
                    if w == cur {
                        continue;
                    }
                    if gain > bgain {
                        (bgain, bm, ties) = (gain, (r, c, w), 1);
                    } else if gain == bgain {
                        ties += 1;
                        if rng.below(ties) == 0 {
                            bm = (r, c, w);
                        }
                    }
                }
            }
        }
        if bgain == i64::MIN {
            continue;
        }
        if bgain <= 0 {
            for &u in &unc {
                wt[u as usize] += 1;
            }
            work += unc.len() as u64;
        }
        let (r, c, w) = bm;
        cell[r][c] = w;
        tabu[r * k + c] = step + tenure as u64 + rng.below(tenure + 1) as u64;
        for &si in &of_col[c] {
            let si = si as usize;
            let was = mask[si];
            for (j, &x) in set(si).iter().enumerate() {
                vs[j] = cell[r][x as usize];
            }
            if sp.independent(&vs) {
                mask[si] |= 1 << r;
            } else {
                mask[si] &= !(1u16 << r);
            }
            if was == 0 && mask[si] != 0 {
                let p = pos[si] as usize;
                let last = *unc.last().unwrap();
                unc[p] = last;
                pos[last as usize] = p as u32;
                unc.pop();
                pos[si] = u32::MAX;
            } else if was != 0 && mask[si] == 0 {
                pos[si] = unc.len() as u32;
                unc.push(si as u32);
            }
        }
        work += of_col[c].len() as u64 * (t * t) as u64;
    }
    Some(Family { t, q, affine, rows: cell })
}

/// `x^n` (no_std has no `f64::powi`).
fn pow(x: f64, n: usize) -> f64 {
    (0..n).fold(1.0, |a, _| a * x)
}

/// The probability that t random nonzero vectors of GF(q)^t are independent.
fn p_independent(t: usize, q: usize) -> f64 {
    let qt = pow(q as f64, t);
    let mut p = 1.0;
    for i in 0..t {
        p *= 1.0 - pow(q as f64, i) / qt;
    }
    p
}

/// The smallest family this search finds within `max_work` per attempt
/// whose covering array is smaller than `known_rows`: it starts at the
/// number of rows n for which a random family leaves about one t-set in
/// 300 uncovered (or the most rows that can still beat `known_rows`),
/// walks down while it succeeds and up while it fails.
/// Returns the verified covering array, the family and a description.
pub fn construct(t: usize, k: usize, q: usize, known_rows: usize, max_work: u64, rng: &mut Rng, stop: &mut dyn Stop) -> Option<(Array, Family, String)> {
    if t < 3 || k <= t + 1 {
        return None;
    }
    Space::new(q, t)?;
    if binomial(k, t) > MAX_SETS {
        return None;
    }
    // The most rows worth trying: the affine form must stay below known_rows.
    let n_max = (1..=16).rev().find(|&n| array_rows(t, q, n, true) < known_rows)?;
    let fail = 1.0 - p_independent(t, q);
    let mut n = 1usize;
    while n < n_max && pow(fail, n) > 1.0 / 300.0 {
        n += 1;
    }
    let attempt = |n: usize, rng: &mut Rng, stop: &mut dyn Stop| -> Option<Family> {
        if array_rows(t, q, n, false) >= known_rows && array_rows(t, q, n, true) >= known_rows {
            return None;
        }
        // Affine form first (fewer rows), then the linear one.
        if array_rows(t, q, n, true) < known_rows {
            if let Some(f) = search(t, k, q, n, true, max_work, rng, stop) {
                return Some(f);
            }
        }
        if array_rows(t, q, n, false) < known_rows { search(t, k, q, n, false, max_work, rng, stop) } else { None }
    };
    let mut best: Option<Family> = None;
    if let Some(f) = attempt(n, rng, stop) {
        best = Some(f);
        while n > 1 {
            match attempt(n - 1, rng, stop) {
                Some(f) => {
                    best = Some(f);
                    n -= 1;
                }
                None => break,
            }
        }
    } else {
        while n < 16 && array_rows(t, q, n + 1, true) < known_rows {
            n += 1;
            if let Some(f) = attempt(n, rng, stop) {
                best = Some(f);
                break;
            }
        }
    }
    let f = best?;
    let a = f.expand();
    let how = format!(
        "covering perfect hash family CPHF({}; {k}, {q}, {t}){} found by weighted tabu search, {} rows",
        f.rows.len(),
        if f.affine { " in Sherwood's affine form" } else { "" },
        a.rows()
    );
    Some((a, f, how))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anneal::NoStop;
    use crate::verify::verify_uniform;

    #[test]
    fn families_expand_to_covering_arrays() {
        for &(t, k, q, n, affine) in &[(3, 20, 3, 4, false), (3, 30, 5, 3, true), (3, 24, 4, 3, false), (4, 14, 3, 4, true)] {
            let mut rng = Rng::new(7);
            let f = search(t, k, q, n, affine, 2_000_000_000, &mut rng, &mut NoStop).unwrap_or_else(|| panic!("CPHF({n};{k},{q},{t})"));
            assert!(f.is_covering());
            let a = f.expand();
            assert_eq!(a.rows(), array_rows(t, q, n, affine));
            assert!(verify_uniform(&a, t).ok(), "CA from CPHF({n};{k},{q},{t})");
        }
    }

    #[test]
    fn construct_beats_greedy_sizes_for_many_columns() {
        let mut rng = Rng::new(1);
        let (a, f, _) = construct(3, 60, 5, 700, 200_000_000, &mut rng, &mut NoStop).unwrap();
        assert!(verify_uniform(&a, 3).ok());
        assert!(f.rows.len() <= 4 && a.rows() <= 497, "{} rows", a.rows());
    }

    #[test]
    fn non_covering_family_is_rejected() {
        // Two equal columns are dependent in every row.
        let f = Family { t: 3, q: 3, affine: false, rows: vec![vec![1, 3, 9, 1], vec![1, 3, 9, 1]] };
        assert!(!f.is_covering());
    }
}
