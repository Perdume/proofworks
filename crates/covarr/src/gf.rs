//! Finite fields GF(p^m) for the algebraic constructions (q <= 4096).

use alloc::vec;
use alloc::vec::Vec;

/// `Some((p, m))` if `q = p^m` for a prime `p`.
pub fn prime_power(q: usize) -> Option<(usize, usize)> {
    if q < 2 {
        return None;
    }
    let mut p = 2;
    while p * p <= q && q % p != 0 {
        p += 1;
    }
    if q % p != 0 {
        p = q; // q itself is prime
    }
    let mut x = q;
    let mut m = 0;
    while x % p == 0 {
        x /= p;
        m += 1;
    }
    (x == 1).then_some((p, m))
}

/// Smallest prime power `>= n`.
pub fn next_prime_power(n: usize) -> usize {
    let mut q = n.max(2);
    while prime_power(q).is_none() {
        q += 1;
    }
    q
}

/// GF(q) with elements `0..q`; element `e` is the polynomial whose base-`p`
/// digits are its coefficients. Multiplication uses log/antilog tables built
/// from a primitive polynomial found by exhaustive search.
#[derive(Clone, Debug)]
pub struct Field {
    q: usize,
    p: usize,
    exp: Vec<u32>,
    log: Vec<u32>,
    add: Vec<u32>,
}

impl Field {
    /// Builds GF(q). Returns `None` if `q` is not a prime power or is above 4096.
    pub fn new(q: usize) -> Option<Field> {
        let (p, m) = prime_power(q)?;
        if q > 4096 {
            return None;
        }
        let digits = |mut e: usize| -> Vec<usize> {
            let mut d = vec![0; m];
            for x in d.iter_mut() {
                *x = e % p;
                e /= p;
            }
            d
        };
        let undigits = |d: &[usize]| -> usize { d.iter().rev().fold(0, |acc, &x| acc * p + x) };
        let mut add = vec![0u32; q * q];
        for a in 0..q {
            let da = digits(a);
            for b in 0..q {
                let db = digits(b);
                let s: Vec<usize> = da.iter().zip(&db).map(|(x, y)| (x + y) % p).collect();
                add[a * q + b] = undigits(&s) as u32;
            }
        }
        // Search a monic primitive polynomial x^m - (c_{m-1} x^{m-1} + .. + c_0).
        // Multiplying by x: shift digits up; the overflowing digit d is folded back as d * (c).
        let times_x = |e: usize, c: &[usize]| -> usize {
            let mut d = digits(e);
            let top = d[m - 1];
            for i in (1..m).rev() {
                d[i] = d[i - 1];
            }
            d[0] = 0;
            for i in 0..m {
                d[i] = (d[i] + top * c[i]) % p;
            }
            undigits(&d)
        };
        let x_elem = if m == 1 { 0 } else { p }; // the element "x"
        let mut found = None;
        for code in 0..q {
            let c = digits(code);
            if c[0] == 0 {
                continue; // constant term must be non-zero
            }
            // For m == 1 every non-zero constant c0 gives "x = c0": we need a primitive root.
            let g = if m == 1 { c[0] } else { x_elem };
            let mut e = 1usize;
            let mut order = 0usize;
            loop {
                e = if m == 1 { (e * g) % p } else { times_x(e, &c) };
                order += 1;
                if e == 1 || order > q {
                    break;
                }
            }
            if order == q - 1 {
                found = Some(c);
                break;
            }
        }
        let c = found?;
        let mut exp = vec![0u32; 2 * q];
        let mut log = vec![0u32; q];
        let mut e = 1usize;
        for i in 0..q - 1 {
            exp[i] = e as u32;
            log[e] = i as u32;
            e = if m == 1 { (e * c[0]) % p } else { times_x(e, &c) };
        }
        for i in q - 1..2 * q {
            exp[i] = exp[i - (q - 1)];
        }
        Some(Field { q, p, exp, log, add })
    }

    /// Field order.
    #[inline]
    pub fn order(&self) -> usize {
        self.q
    }
    /// Characteristic.
    #[inline]
    pub fn characteristic(&self) -> usize {
        self.p
    }
    /// `a + b`.
    #[inline]
    pub fn add(&self, a: usize, b: usize) -> usize {
        self.add[a * self.q + b] as usize
    }
    /// `-a`.
    pub fn neg(&self, a: usize) -> usize {
        (0..self.q).find(|&b| self.add(a, b) == 0).unwrap()
    }
    /// `a - b`.
    pub fn sub(&self, a: usize, b: usize) -> usize {
        self.add(a, self.neg(b))
    }
    /// `a * b`.
    #[inline]
    pub fn mul(&self, a: usize, b: usize) -> usize {
        if a == 0 || b == 0 { 0 } else { self.exp[(self.log[a] + self.log[b]) as usize] as usize }
    }
    /// `a^e`.
    pub fn pow(&self, a: usize, e: usize) -> usize {
        if e == 0 {
            return 1;
        }
        if a == 0 {
            return 0;
        }
        self.exp[(self.log[a] as usize * e) % (self.q - 1)] as usize
    }
    /// Quadratic character: 0 for 0, 1 for non-zero squares, -1 otherwise (odd q).
    pub fn chi(&self, a: usize) -> i8 {
        if a == 0 {
            0
        } else if self.log[a] % 2 == 0 {
            1
        } else {
            -1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn field_axioms() {
        for q in [2, 3, 4, 5, 7, 8, 9, 16, 25, 27, 32, 49, 64, 81, 121, 125, 128] {
            let f = Field::new(q).unwrap_or_else(|| panic!("GF({q})"));
            for a in 0..q {
                assert_eq!(f.add(a, 0), a);
                assert_eq!(f.mul(a, 1), a);
                assert_eq!(f.add(a, f.neg(a)), 0);
                if a != 0 {
                    // a has an inverse
                    assert!((1..q).any(|b| f.mul(a, b) == 1));
                }
                for b in 0..q.min(20) {
                    assert_eq!(f.mul(a, b), f.mul(b, a));
                    for c in 0..q.min(6) {
                        assert_eq!(f.mul(a, f.add(b, c)), f.add(f.mul(a, b), f.mul(a, c)), "GF({q}) distributivity");
                    }
                }
            }
        }
        assert!(Field::new(6).is_none());
        assert_eq!(next_prime_power(6), 7);
        assert_eq!(next_prime_power(10), 11);
        assert_eq!(prime_power(12), None);
    }
}
