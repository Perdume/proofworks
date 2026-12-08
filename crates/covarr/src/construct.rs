//! Direct and recursive algebraic constructions of covering arrays.
//!
//! Every function returns a plain [`Array`]; nothing here is trusted. The
//! engine and the tests re-verify each result with [`crate::verify`].
//!
//! | construction | gives | reference |
//! |---|---|---|
//! | [`bush`] | OA(q^t; t, q+1, q), q prime power, t <= q | Bush 1952 |
//! | [`bush_hyperoval`] | OA(q^3; 3, q+2, q), q = 2^m | Bush 1952 / hyperovals |
//! | [`kleitman_spencer`] | optimal CA(N; 2, k, 2) | Kleitman-Spencer 1973, Katona 1973 |
//! | [`hadamard`] | Hadamard matrices (Sylvester, Paley I/II) | Paley 1933 |
//! | [`product2`] | CA(N+M-v'; 2, kl, v) | Cohen et al. product |
//! | [`roux3`] | CA(N+(v-1)M; 3, 2k, v) | Roux 1987, Chateauneuf-Kreher 2002 |

use alloc::vec;
use alloc::vec::Vec;

use crate::array::{Array, Sym};
use crate::gf::{Field, prime_power};
use crate::space::binomial;

/// Bush's orthogonal array OA(q^t; t, q+1, q): rows are the polynomials of
/// degree `< t` over GF(q); column `x` evaluates the polynomial at `x`, the
/// last column is the coefficient of `x^{t-1}`. Requires `2 <= t <= q`.
pub fn bush(q: usize, t: usize) -> Option<Array> {
    if t < 1 || t > q {
        return None;
    }
    let f = Field::new(q)?;
    let n = q.checked_pow(t as u32)?;
    if n > 20_000_000 {
        return None;
    }
    let k = q + 1;
    let mut a = Array::uniform(k, q as u16);
    let mut coef = vec![0usize; t];
    let mut row = vec![0 as Sym; k];
    for r in 0..n {
        let mut x = r;
        for c in coef.iter_mut() {
            *c = x % q;
            x /= q;
        }
        for (pt, slot) in row.iter_mut().take(q).enumerate() {
            // Horner
            let mut acc = 0;
            for &c in coef.iter().rev() {
                acc = f.add(f.mul(acc, pt), c);
            }
            *slot = acc as Sym;
        }
        row[q] = coef[t - 1] as Sym;
        a.push_row(&row);
    }
    Some(a)
}

/// OA(q^3; 3, q+2, q) for `q = 2^m`: Bush's array for `t = 3` plus the
/// column of linear coefficients (valid in characteristic 2).
pub fn bush_hyperoval(q: usize) -> Option<Array> {
    let (p, _) = prime_power(q)?;
    if p != 2 || q < 4 {
        return None;
    }
    let f = Field::new(q)?;
    let k = q + 2;
    let mut a = Array::uniform(k, q as u16);
    let mut row = vec![0 as Sym; k];
    for r in 0..q * q * q {
        let (c0, c1, c2) = (r % q, (r / q) % q, r / (q * q));
        for (x, slot) in row.iter_mut().take(q).enumerate() {
            let v = f.add(f.add(f.mul(c2, f.mul(x, x)), f.mul(c1, x)), c0);
            *slot = v as Sym;
        }
        row[q] = c2 as Sym;
        row[q + 1] = c1 as Sym;
        a.push_row(&row);
    }
    Some(a)
}

/// Smallest `N` with `binom(N-1, ceil(N/2)) >= k`: the exact value of CAN(2, k, 2).
pub fn can_2_k_2(k: usize) -> usize {
    if k <= 1 {
        return 4.min(1 << k.max(1));
    }
    let mut n = 4;
    while binomial(n - 1, n.div_ceil(2)) < k {
        n += 1;
    }
    n
}

/// Optimal binary strength-2 covering array (Kleitman-Spencer / Katona):
/// row 0 is all zeros, every column is a distinct `ceil(N/2)`-subset of the
/// remaining `N - 1` rows.
pub fn kleitman_spencer(k: usize) -> Array {
    let n = can_2_k_2(k.max(2));
    let w = n.div_ceil(2);
    let mut cols: Vec<Vec<Sym>> = Vec::with_capacity(k);
    crate::space::for_each_combination(n - 1, w, |s| {
        if cols.len() < k {
            let mut col = vec![0 as Sym; n];
            for &i in s {
                col[i + 1] = 1;
            }
            cols.push(col);
        }
    });
    let mut a = Array::uniform(k, 2);
    let mut row = vec![0 as Sym; k];
    for r in 0..n {
        for c in 0..k {
            row[c] = cols[c][r];
        }
        a.push_row(&row);
    }
    a
}

/// A Hadamard matrix of order `n` (entries +1/-1), normalized so that the
/// first row and first column are all +1. Supports Sylvester doubling over
/// Paley I (`q = 3 mod 4`, order `q+1`) and Paley II (`q = 1 mod 4`, order
/// `2(q+1)`) cores, i.e. all orders up to 100 except 92.
pub fn hadamard(n: usize) -> Option<Vec<Vec<i8>>> {
    let h = hadamard_raw(n)?;
    Some(normalize(h))
}

fn normalize(mut h: Vec<Vec<i8>>) -> Vec<Vec<i8>> {
    let n = h.len();
    // Make column 0 all +1 by negating rows, then row 0 all +1 by negating columns.
    for row in h.iter_mut() {
        if row[0] < 0 {
            for x in row.iter_mut() {
                *x = -*x;
            }
        }
    }
    for c in 0..n {
        if h[0][c] < 0 {
            for row in h.iter_mut() {
                row[c] = -row[c];
            }
        }
    }
    h
}

fn hadamard_raw(n: usize) -> Option<Vec<Vec<i8>>> {
    if n == 1 {
        return Some(vec![vec![1]]);
    }
    if n == 2 {
        return Some(vec![vec![1, 1], vec![1, -1]]);
    }
    if n % 4 != 0 {
        return None;
    }
    // Paley I: q = n - 1 = 3 mod 4.
    if let Some(f) = Field::new(n - 1).filter(|_| (n - 1) % 4 == 3) {
        let q = n - 1;
        let mut h = vec![vec![0i8; n]; n];
        // S = [[0, 1^T], [-1, Q]], Q[i][j] = chi(j - i); H = I + S.
        for j in 1..n {
            h[0][j] = 1;
            h[j][0] = -1;
        }
        for i in 0..q {
            for j in 0..q {
                h[i + 1][j + 1] = f.chi(f.sub(j, i));
            }
        }
        for (i, row) in h.iter_mut().enumerate() {
            row[i] += 1;
        }
        return Some(h);
    }
    // Paley II: n = 2(q+1), q = 1 mod 4.
    if n % 2 == 0 {
        if let Some(f) = Field::new(n / 2 - 1).filter(|_| (n / 2 - 1) % 4 == 1) {
            let q = n / 2 - 1;
            let m = q + 1;
            let mut s = vec![vec![0i8; m]; m];
            for j in 1..m {
                s[0][j] = 1;
                s[j][0] = 1;
            }
            for i in 0..q {
                for j in 0..q {
                    s[i + 1][j + 1] = f.chi(f.sub(j, i));
                }
            }
            let mut h = vec![vec![0i8; n]; n];
            for i in 0..m {
                for j in 0..m {
                    let blk: [[i8; 2]; 2] = match s[i][j] {
                        0 => [[1, -1], [-1, -1]],
                        x => [[x, x], [x, -x]],
                    };
                    for a in 0..2 {
                        for b in 0..2 {
                            h[2 * i + a][2 * j + b] = blk[a][b];
                        }
                    }
                }
            }
            return Some(h);
        }
    }
    // Sylvester doubling.
    let half = hadamard_raw(n / 2)?;
    let m = n / 2;
    let mut h = vec![vec![0i8; n]; n];
    for i in 0..m {
        for j in 0..m {
            let x = half[i][j];
            h[i][j] = x;
            h[i][j + m] = x;
            h[i + m][j] = x;
            h[i + m][j + m] = -x;
        }
    }
    Some(h)
}

/// The `n x (n-1)` two-level orthogonal array of strength 2 from a
/// normalized Hadamard matrix (first column dropped; +1 -> 0, -1 -> 1).
pub fn hadamard_oa2(n: usize) -> Option<Array> {
    let h = hadamard(n)?;
    let mut a = Array::uniform(n - 1, 2);
    for row in &h {
        let r: Vec<Sym> = row[1..].iter().map(|&x| (x < 0) as Sym).collect();
        a.push_row(&r);
    }
    Some(a)
}

/// Fold-over `[H; -H]` of a normalized Hadamard matrix: a `2n x n` two-level
/// orthogonal array of strength 3.
pub fn hadamard_foldover(n: usize) -> Option<Array> {
    let h = hadamard(n)?;
    let mut a = Array::uniform(n, 2);
    for sign in [1i8, -1] {
        for row in &h {
            let r: Vec<Sym> = row.iter().map(|&x| (x * sign < 0) as Sym).collect();
            a.push_row(&r);
        }
    }
    Some(a)
}

/// Product construction for strength 2: from CA(N; 2, k, v) and
/// CA(M; 2, l, v) build CA(N+M; 2, k*l, v). Column `(i, j)` copies column `i`
/// of `a` in the top block and column `j` of `b` in the bottom block; rows of
/// the bottom block that duplicate a top row are dropped (constant rows in
/// both inputs make this save up to `v` rows).
pub fn product2(a: &Array, b: &Array) -> Array {
    let v = a.levels()[0];
    assert!(a.uniform_level() == Some(v) && b.uniform_level() == Some(v));
    let (k, l) = (a.cols(), b.cols());
    let mut out = Array::uniform(k * l, v);
    let mut row = vec![0 as Sym; k * l];
    let mut seen: Vec<Vec<Sym>> = Vec::new();
    for r in 0..a.rows() {
        for i in 0..k {
            for j in 0..l {
                row[i * l + j] = a.get(r, i);
            }
        }
        seen.push(row.clone());
        out.push_row(&row);
    }
    for r in 0..b.rows() {
        for i in 0..k {
            for j in 0..l {
                row[i * l + j] = b.get(r, j);
            }
        }
        if !seen.contains(&row) {
            out.push_row(&row);
        }
    }
    out
}

/// Makes `v` pairwise-disjoint rows constant by relabelling symbols per column
/// (returns the relabelled array). Used before [`product2`] so the product
/// can drop duplicated constant rows.
pub fn make_constant_rows(a: &Array) -> Array {
    let v = match a.uniform_level() {
        Some(v) => v as usize,
        None => return a.clone(),
    };
    // Greedy: find v rows that pairwise differ in every column.
    let n = a.rows();
    let mut chosen: Vec<usize> = Vec::new();
    for r in 0..n {
        if chosen.iter().all(|&s| (0..a.cols()).all(|c| a.get(r, c) != a.get(s, c))) {
            chosen.push(r);
            if chosen.len() == v {
                break;
            }
        }
    }
    if chosen.len() < 2 {
        return a.clone();
    }
    let mut out = a.clone();
    for c in 0..a.cols() {
        // permutation sending a[chosen[i]][c] -> i
        let mut perm: Vec<Option<Sym>> = vec![None; v];
        let mut used = vec![false; v];
        for (i, &r) in chosen.iter().enumerate() {
            perm[a.get(r, c) as usize] = Some(i as Sym);
            used[i] = true;
        }
        let mut free = (0..v).filter(|&x| !used[x]);
        for p in perm.iter_mut() {
            if p.is_none() {
                *p = Some(free.next().unwrap() as Sym);
            }
        }
        for r in 0..n {
            out.set(r, c, perm[a.get(r, c) as usize].unwrap());
        }
    }
    out
}

/// Roux-type doubling for strength 3 (Chateauneuf-Kreher): from
/// `a` = CA(N; 3, k, v) and `b` = CA(M; 2, k, v) build
/// CA(N + (v-1)M; 3, 2k, v) as `[a | a]` stacked over `[b | b + i]` for
/// `i = 1..v-1` (symbols shifted mod `v`).
pub fn roux3(a: &Array, b: &Array) -> Array {
    let v = a.uniform_level().expect("uniform") as usize;
    assert_eq!(b.uniform_level(), Some(v as u16));
    assert_eq!(a.cols(), b.cols());
    let k = a.cols();
    let mut out = Array::uniform(2 * k, v as u16);
    let mut row = vec![0 as Sym; 2 * k];
    for r in 0..a.rows() {
        row[..k].copy_from_slice(a.row(r));
        row[k..].copy_from_slice(a.row(r));
        out.push_row(&row);
    }
    for i in 1..v {
        for r in 0..b.rows() {
            for c in 0..k {
                let x = b.get(r, c);
                row[c] = x;
                row[k + c] = ((x as usize + i) % v) as Sym;
            }
            out.push_row(&row);
        }
    }
    out
}

/// Removes rows whose every interaction is also covered by another row
/// (strength `t`, uniform), scanning from the last row. Keeps the CA property.
pub fn drop_redundant_rows(a: &Array, t: usize) -> Array {
    let sp = match crate::space::Space::uniform(a.levels(), t) {
        Ok(s) => s,
        Err(_) => return a.clone(),
    };
    let mut cnt = vec![0u32; sp.total()];
    for r in 0..a.rows() {
        for s in 0..sp.num_sets() {
            cnt[sp.index_of(s, a.row(r)) as usize] += 1;
        }
    }
    let mut keep = vec![true; a.rows()];
    for r in (0..a.rows()).rev() {
        let row = a.row(r);
        if (0..sp.num_sets()).all(|s| cnt[sp.index_of(s, row) as usize] >= 2) {
            keep[r] = false;
            for s in 0..sp.num_sets() {
                cnt[sp.index_of(s, row) as usize] -= 1;
            }
        }
    }
    let mut out = Array::new(a.levels().to_vec());
    for r in 0..a.rows() {
        if keep[r] {
            out.push_row(a.row(r));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::verify_uniform;

    #[test]
    fn bush_is_orthogonal_array() {
        for (q, t) in [(2, 2), (3, 2), (4, 2), (5, 2), (7, 2), (8, 2), (9, 2), (3, 3), (4, 3), (5, 3), (4, 4), (5, 4)] {
            let a = bush(q, t).unwrap();
            assert_eq!(a.rows(), q.pow(t as u32));
            assert_eq!(a.cols(), q + 1);
            assert!(verify_uniform(&a, t).ok(), "bush({q},{t})");
        }
        for q in [4, 8] {
            let a = bush_hyperoval(q).unwrap();
            assert_eq!(a.cols(), q + 2);
            assert!(verify_uniform(&a, 3).ok(), "hyperoval {q}");
        }
    }

    #[test]
    fn kleitman_spencer_is_optimal_size() {
        // CAN(2,k,2): k<=3 -> 4, k=4 -> 5, k<=10 -> 6, k<=15 -> 7, k<=35 -> 8
        for (k, n) in [(3, 4), (4, 5), (10, 6), (11, 7), (15, 7), (16, 8), (35, 8), (36, 9), (126, 10)] {
            assert_eq!(can_2_k_2(k), n, "k={k}");
            let a = kleitman_spencer(k);
            assert_eq!(a.rows(), n);
            assert!(verify_uniform(&a, 2).ok());
        }
    }

    #[test]
    fn hadamard_orders() {
        for n in [1, 2, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 44, 48, 52, 56, 60, 64] {
            let h = hadamard(n).unwrap_or_else(|| panic!("H({n})"));
            for i in 0..n {
                for j in 0..n {
                    let dot: i32 = (0..n).map(|c| (h[i][c] * h[j][c]) as i32).sum();
                    assert_eq!(dot, if i == j { n as i32 } else { 0 }, "H({n}) rows {i},{j}");
                }
            }
        }
        // Strength-3 projectivity of the 12-run Plackett-Burman design: CA(12;3,11,2).
        let pb12 = hadamard_oa2(12).unwrap();
        assert!(verify_uniform(&pb12, 3).ok());
        // Fold-over is a strength-3 OA; for n = 12 it also covers strength 4: CA(24;4,12,2).
        for n in [4, 8, 12, 16, 20] {
            assert!(verify_uniform(&hadamard_foldover(n).unwrap(), 3).ok());
        }
        assert!(verify_uniform(&hadamard_foldover(12).unwrap(), 4).ok());
    }

    #[test]
    fn product_and_roux() {
        let a = make_constant_rows(&bush(3, 2).unwrap().truncate_cols(3));
        let p = product2(&a, &a);
        assert!(verify_uniform(&p, 2).ok());
        assert_eq!(p.cols(), 9);
        assert!(p.rows() <= 18 - 3);
        // Roux: CA(12;3,10,2) + CA(6;2,10,2) -> CA(18;3,20,2), the optimal value.
        let a3 = hadamard_oa2(12).unwrap().truncate_cols(10);
        let b2 = kleitman_spencer(10);
        let r = roux3(&a3, &b2);
        assert_eq!(r.rows(), 18);
        assert!(verify_uniform(&r, 3).ok());
        // Ternary Roux: CA(27;3,4,3) + CA(9;2,4,3) -> CA(45;3,8,3).
        let a3 = bush(3, 3).unwrap();
        let b2 = bush(3, 2).unwrap();
        let r = roux3(&a3, &b2);
        assert_eq!(r.rows(), 27 + 2 * 9);
        assert!(verify_uniform(&r, 3).ok());
    }
}
