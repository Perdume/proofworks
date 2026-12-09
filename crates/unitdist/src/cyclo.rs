//! Exact arithmetic in the ring of integers `Z[xi]` of the cyclotomic field `Q(xi)`,
//! `xi = exp(2 pi i / n)`.
//!
//! An element is the integer vector `(c_0, ..., c_{d-1})` meaning `sum c_k xi^k`, with
//! `d = phi(n)`, reduced modulo the `n`-th cyclotomic polynomial. Complex conjugation
//! sends `xi^k` to `xi^(n-k)`. A point of the plane is such an element divided by a
//! common positive denominator, so two points `p/D`, `q/D` are at distance exactly 1
//! when `(p - q) * conj(p - q) = D^2` in `Z[xi]`. Every operation is integer arithmetic
//! with overflow checks; `f64` only appears in [`Field::to_f64`], used as a pre-filter.

use std::fmt;

/// An integer overflowed `i128` during exact arithmetic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overflow;

impl fmt::Display for Overflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("integer overflow in exact cyclotomic arithmetic")
    }
}

impl std::error::Error for Overflow {}

/// Coefficients (lowest degree first) of the `n`-th cyclotomic polynomial, `n >= 1`.
pub fn cyclotomic(n: usize) -> Vec<i64> {
    assert!(n >= 1, "cyclotomic(0) is undefined");
    // x^n - 1 divided by every Phi_d with d | n, d < n.
    let mut p = vec![0i64; n + 1];
    p[0] = -1;
    p[n] = 1;
    for d in 1..n {
        if n % d == 0 {
            let q = cyclotomic(d);
            p = div_exact_monic(&p, &q);
        }
    }
    p
}

/// Quotient of `a` by the monic polynomial `m`; panics if the remainder is not zero.
fn div_exact_monic(a: &[i64], m: &[i64]) -> Vec<i64> {
    let dm = m.len() - 1;
    let mut a = a.to_vec();
    while a.len() > 1 && *a.last().unwrap() == 0 {
        a.pop();
    }
    if a.len() <= dm {
        assert!(a.iter().all(|&x| x == 0));
        return vec![0];
    }
    let mut q = vec![0i64; a.len() - dm];
    for i in (dm..a.len()).rev() {
        let c = a[i];
        if c != 0 {
            q[i - dm] = c;
            for j in 0..=dm {
                a[i - dm + j] -= c * m[j];
            }
        }
    }
    assert!(a.iter().all(|&x| x == 0), "not an exact division");
    q
}

/// Euler's totient.
pub fn totient(n: usize) -> usize {
    (1..=n).filter(|&k| gcd(k, n) == 1).count()
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// The cyclotomic ring `Z[xi]`, `xi = exp(2 pi i / n)`.
#[derive(Clone, Debug)]
pub struct Field {
    /// The order of `xi`.
    pub n: usize,
    /// The degree `phi(n)` of the field, i.e. the length of an element vector.
    pub d: usize,
    phi: Vec<i64>,
    /// `xi^k` reduced, for `k` in `0..n`.
    pow: Vec<Vec<i128>>,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl Field {
    /// The ring `Z[exp(2 pi i / n)]`.
    pub fn new(n: usize) -> Field {
        let phi = cyclotomic(n);
        let d = phi.len() - 1;
        assert_eq!(d, totient(n));
        let mut f = Field { n, d, phi, pow: Vec::new(), cos: Vec::new(), sin: Vec::new() };
        let mut cur = vec![0i128; d];
        cur[0] = 1;
        for _ in 0..n {
            f.pow.push(cur.clone());
            // multiply by xi: shift up and reduce the xi^d term
            let mut next = vec![0i128; d + 1];
            next[1..=d].copy_from_slice(&cur);
            cur = f.reduce(&next).expect("powers of xi are small");
        }
        assert!(cur[0] == 1 && cur[1..].iter().all(|&x| x == 0), "xi^n must be 1");
        for k in 0..d {
            let t = 2.0 * std::f64::consts::PI * (k as f64) / (n as f64);
            f.cos.push(t.cos());
            f.sin.push(t.sin());
        }
        f
    }

    /// The minimal polynomial of `xi` (lowest degree first).
    pub fn modulus(&self) -> &[i64] {
        &self.phi
    }

    /// Reduce an arbitrary-length coefficient vector modulo `Phi_n`.
    pub fn reduce(&self, a: &[i128]) -> Result<Vec<i128>, Overflow> {
        let d = self.d;
        let mut a = a.to_vec();
        if a.len() < d {
            a.resize(d, 0);
        }
        for i in (d..a.len()).rev() {
            let c = a[i];
            if c != 0 {
                for j in 0..=d {
                    let t = c.checked_mul(self.phi[j] as i128).ok_or(Overflow)?;
                    a[i - d + j] = a[i - d + j].checked_sub(t).ok_or(Overflow)?;
                }
            }
        }
        a.truncate(d);
        Ok(a)
    }

    /// Product in `Z[xi]`.
    pub fn mul(&self, a: &[i128], b: &[i128]) -> Result<Vec<i128>, Overflow> {
        let mut r = vec![0i128; a.len() + b.len() - 1];
        for (i, &x) in a.iter().enumerate() {
            if x == 0 {
                continue;
            }
            for (j, &y) in b.iter().enumerate() {
                if y == 0 {
                    continue;
                }
                let t = x.checked_mul(y).ok_or(Overflow)?;
                r[i + j] = r[i + j].checked_add(t).ok_or(Overflow)?;
            }
        }
        self.reduce(&r)
    }

    /// Difference `a - b`.
    pub fn sub(&self, a: &[i128], b: &[i128]) -> Result<Vec<i128>, Overflow> {
        a.iter().zip(b).map(|(&x, &y)| x.checked_sub(y).ok_or(Overflow)).collect()
    }

    /// Sum `a + b`.
    pub fn add(&self, a: &[i128], b: &[i128]) -> Result<Vec<i128>, Overflow> {
        a.iter().zip(b).map(|(&x, &y)| x.checked_add(y).ok_or(Overflow)).collect()
    }

    /// `xi^k` (any integer `k`).
    pub fn xi_pow(&self, k: i64) -> &[i128] {
        &self.pow[k.rem_euclid(self.n as i64) as usize]
    }

    /// Complex conjugate.
    pub fn conj(&self, a: &[i128]) -> Result<Vec<i128>, Overflow> {
        let mut r = vec![0i128; self.d];
        for (k, &c) in a.iter().enumerate() {
            if c == 0 {
                continue;
            }
            let p = &self.pow[(self.n - k) % self.n];
            for j in 0..self.d {
                let t = c.checked_mul(p[j]).ok_or(Overflow)?;
                r[j] = r[j].checked_add(t).ok_or(Overflow)?;
            }
        }
        Ok(r)
    }

    /// `a * conj(a)`, the squared absolute value, as an element of `Z[xi]`.
    pub fn norm2(&self, a: &[i128]) -> Result<Vec<i128>, Overflow> {
        let c = self.conj(a)?;
        self.mul(a, &c)
    }

    /// True when `a` is the integer `v` (all other coefficients zero).
    pub fn is_integer(&self, a: &[i128], v: i128) -> bool {
        a[0] == v && a[1..].iter().all(|&x| x == 0)
    }

    /// Rotate by `xi^k` (multiply).
    pub fn rotate(&self, a: &[i128], k: i64) -> Result<Vec<i128>, Overflow> {
        self.mul(a, self.xi_pow(k))
    }

    /// Floating-point coordinates of `a / den` (pre-filter only).
    pub fn to_f64(&self, a: &[i128], den: i128) -> (f64, f64) {
        let mut x = 0.0;
        let mut y = 0.0;
        for k in 0..self.d {
            let c = a[k] as f64;
            x += c * self.cos[k];
            y += c * self.sin[k];
        }
        (x / den as f64, y / den as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_cyclotomic_polynomials() {
        assert_eq!(cyclotomic(1), vec![-1, 1]);
        assert_eq!(cyclotomic(2), vec![1, 1]);
        assert_eq!(cyclotomic(3), vec![1, 1, 1]);
        assert_eq!(cyclotomic(4), vec![1, 0, 1]);
        assert_eq!(cyclotomic(6), vec![1, -1, 1]);
        assert_eq!(cyclotomic(12), vec![1, 0, -1, 0, 1]);
        // Phi_42 as printed in the G449 README
        assert_eq!(cyclotomic(42), vec![1, 1, 0, -1, -1, 0, 1, 0, -1, -1, 0, 1, 1]);
        // Phi_105 is the first with a coefficient -2
        assert!(cyclotomic(105).contains(&-2));
        for n in 1..120 {
            assert_eq!(cyclotomic(n).len() - 1, totient(n));
        }
    }

    #[test]
    fn roots_of_unity_have_norm_one() {
        for n in [3usize, 5, 7, 12, 21, 42, 60] {
            let f = Field::new(n);
            for k in 0..n as i64 {
                let z = f.xi_pow(k).to_vec();
                assert!(f.is_integer(&f.norm2(&z).unwrap(), 1), "n={n} k={k}");
                let w = f.rotate(&z, (n as i64) - k).unwrap();
                assert!(f.is_integer(&w, 1));
            }
        }
    }

    #[test]
    fn float_view_matches_exact() {
        let f = Field::new(42);
        let mut a = vec![0i128; f.d];
        a[0] = 3;
        a[5] = -2;
        a[11] = 7;
        let (x, y) = f.to_f64(&a, 1);
        let n2 = f.norm2(&a).unwrap();
        // norm2 is real: evaluate its float value
        let (nx, ny) = f.to_f64(&n2, 1);
        assert!((nx - (x * x + y * y)).abs() < 1e-9 && ny.abs() < 1e-9);
    }
}
