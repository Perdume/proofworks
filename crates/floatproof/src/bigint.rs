//! A small unsigned big integer: just enough for exact float reasoning.
//!
//! Limbs are `u64`, little endian, with no zero limb at the top (zero is the
//! empty vector). Division is Knuth's algorithm D. Everything here is checked
//! against `u128` arithmetic in the unit tests and against Python's integers by
//! `tools/check_cert.py`, which re-derives the certificate independently.

use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

#[derive(Clone, PartialEq, Eq, Default, Hash)]
pub struct Big {
    limbs: Vec<u64>,
}

impl Big {
    pub const fn zero() -> Big {
        Big { limbs: Vec::new() }
    }

    pub fn from_u64(x: u64) -> Big {
        let mut b = Big { limbs: vec![x] };
        b.trim();
        b
    }

    pub fn from_u128(x: u128) -> Big {
        let mut b = Big { limbs: vec![x as u64, (x >> 64) as u64] };
        b.trim();
        b
    }

    pub fn one() -> Big {
        Big::from_u64(1)
    }

    /// 2^k.
    pub fn pow2(k: u32) -> Big {
        let mut limbs = vec![0u64; k as usize / 64 + 1];
        limbs[k as usize / 64] = 1u64 << (k % 64);
        Big { limbs }
    }

    /// base^k by square-and-multiply.
    pub fn pow(base: u64, mut k: u32) -> Big {
        let mut acc = Big::one();
        let mut sq = Big::from_u64(base);
        while k > 0 {
            if k & 1 == 1 {
                acc = acc.mul(&sq);
            }
            k >>= 1;
            if k > 0 {
                sq = sq.mul(&sq);
            }
        }
        acc
    }

    fn trim(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    pub fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    pub fn is_odd(&self) -> bool {
        self.limbs.first().is_some_and(|l| l & 1 == 1)
    }

    /// Number of significant bits (0 for zero).
    pub fn bits(&self) -> u32 {
        match self.limbs.last() {
            None => 0,
            Some(&top) => (self.limbs.len() as u32 - 1) * 64 + (64 - top.leading_zeros()),
        }
    }

    /// Number of trailing zero bits (0 for zero).
    pub fn trailing_zeros(&self) -> u32 {
        for (i, &l) in self.limbs.iter().enumerate() {
            if l != 0 {
                return i as u32 * 64 + l.trailing_zeros();
            }
        }
        0
    }

    pub fn to_u64(&self) -> Option<u64> {
        match self.limbs.len() {
            0 => Some(0),
            1 => Some(self.limbs[0]),
            _ => None,
        }
    }

    pub fn to_u128(&self) -> Option<u128> {
        match self.limbs.len() {
            0 => Some(0),
            1 => Some(self.limbs[0] as u128),
            2 => Some(self.limbs[0] as u128 | (self.limbs[1] as u128) << 64),
            _ => None,
        }
    }

    /// The low 64 bits.
    pub fn low_u64(&self) -> u64 {
        self.limbs.first().copied().unwrap_or(0)
    }

    pub fn add(&self, o: &Big) -> Big {
        let (a, b) = if self.limbs.len() >= o.limbs.len() { (self, o) } else { (o, self) };
        let mut out = Vec::with_capacity(a.limbs.len() + 1);
        let mut carry = 0u64;
        for i in 0..a.limbs.len() {
            let (s1, c1) = a.limbs[i].overflowing_add(*b.limbs.get(i).unwrap_or(&0));
            let (s2, c2) = s1.overflowing_add(carry);
            out.push(s2);
            carry = (c1 as u64) + (c2 as u64);
        }
        if carry > 0 {
            out.push(carry);
        }
        Big { limbs: out }
    }

    pub fn add_u64(&self, x: u64) -> Big {
        self.add(&Big::from_u64(x))
    }

    /// self - o; panics if o > self.
    pub fn sub(&self, o: &Big) -> Big {
        assert!(*self >= *o, "Big::sub underflow");
        let mut out = Vec::with_capacity(self.limbs.len());
        let mut borrow = 0u64;
        for i in 0..self.limbs.len() {
            let (d1, b1) = self.limbs[i].overflowing_sub(*o.limbs.get(i).unwrap_or(&0));
            let (d2, b2) = d1.overflowing_sub(borrow);
            out.push(d2);
            borrow = (b1 as u64) + (b2 as u64);
        }
        let mut r = Big { limbs: out };
        r.trim();
        r
    }

    pub fn sub_u64(&self, x: u64) -> Big {
        self.sub(&Big::from_u64(x))
    }

    pub fn mul(&self, o: &Big) -> Big {
        if self.is_zero() || o.is_zero() {
            return Big::zero();
        }
        let mut out = vec![0u64; self.limbs.len() + o.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0u128;
            for (j, &b) in o.limbs.iter().enumerate() {
                let t = a as u128 * b as u128 + out[i + j] as u128 + carry;
                out[i + j] = t as u64;
                carry = t >> 64;
            }
            out[i + o.limbs.len()] = carry as u64;
        }
        let mut r = Big { limbs: out };
        r.trim();
        r
    }

    pub fn mul_u64(&self, x: u64) -> Big {
        self.mul(&Big::from_u64(x))
    }

    pub fn shl(&self, k: u32) -> Big {
        if self.is_zero() {
            return Big::zero();
        }
        let (w, b) = ((k / 64) as usize, k % 64);
        let mut out = vec![0u64; self.limbs.len() + w + 1];
        for (i, &l) in self.limbs.iter().enumerate() {
            out[i + w] |= l << b;
            if b > 0 {
                out[i + w + 1] |= l >> (64 - b);
            }
        }
        let mut r = Big { limbs: out };
        r.trim();
        r
    }

    pub fn shr(&self, k: u32) -> Big {
        let (w, b) = ((k / 64) as usize, k % 64);
        if w >= self.limbs.len() {
            return Big::zero();
        }
        let n = self.limbs.len() - w;
        let mut out = vec![0u64; n];
        for i in 0..n {
            out[i] = self.limbs[i + w] >> b;
            if b > 0 && i + w + 1 < self.limbs.len() {
                out[i] |= self.limbs[i + w + 1] << (64 - b);
            }
        }
        let mut r = Big { limbs: out };
        r.trim();
        r
    }

    /// self mod 2^k.
    pub fn low_bits(&self, k: u32) -> Big {
        let (w, b) = ((k / 64) as usize, k % 64);
        if w >= self.limbs.len() {
            return self.clone();
        }
        let mut out = self.limbs[..w].to_vec();
        if b > 0 {
            out.push(self.limbs[w] & ((1u64 << b) - 1));
        }
        let mut r = Big { limbs: out };
        r.trim();
        r
    }

    fn divrem_u64(&self, d: u64) -> (Big, u64) {
        let mut q = vec![0u64; self.limbs.len()];
        let mut r = 0u128;
        for i in (0..self.limbs.len()).rev() {
            let cur = (r << 64) | self.limbs[i] as u128;
            q[i] = (cur / d as u128) as u64;
            r = cur % d as u128;
        }
        let mut qb = Big { limbs: q };
        qb.trim();
        (qb, r as u64)
    }

    /// (self / d, self % d), Knuth's algorithm D. Panics on d == 0.
    pub fn divrem(&self, d: &Big) -> (Big, Big) {
        assert!(!d.is_zero(), "Big::divrem by zero");
        if self < d {
            return (Big::zero(), self.clone());
        }
        if d.limbs.len() == 1 {
            let (q, r) = self.divrem_u64(d.limbs[0]);
            return (q, Big::from_u64(r));
        }
        let n = d.limbs.len();
        let m = self.limbs.len() - n;
        let s = d.limbs[n - 1].leading_zeros();
        let vn = d.shl(s).limbs;
        let mut un = self.shl(s).limbs;
        un.resize(self.limbs.len() + 1, 0);
        let mut q = vec![0u64; m + 1];
        let b: u128 = 1 << 64;
        for j in (0..=m).rev() {
            let num = ((un[j + n] as u128) << 64) | un[j + n - 1] as u128;
            let mut qhat = num / vn[n - 1] as u128;
            let mut rhat = num % vn[n - 1] as u128;
            while qhat >= b || qhat * vn[n - 2] as u128 > ((rhat << 64) | un[j + n - 2] as u128) {
                qhat -= 1;
                rhat += vn[n - 1] as u128;
                if rhat >= b {
                    break;
                }
            }
            let mut borrow: i128 = 0;
            let mut carry: u128 = 0;
            for i in 0..n {
                let p = qhat * vn[i] as u128 + carry;
                carry = p >> 64;
                let t = un[i + j] as i128 - (p as u64) as i128 + borrow;
                un[i + j] = t as u64;
                borrow = t >> 64;
            }
            let t = un[j + n] as i128 - carry as i128 + borrow;
            un[j + n] = t as u64;
            if t < 0 {
                qhat -= 1;
                let mut c = 0u128;
                for i in 0..n {
                    let s2 = un[i + j] as u128 + vn[i] as u128 + c;
                    un[i + j] = s2 as u64;
                    c = s2 >> 64;
                }
                un[j + n] = un[j + n].wrapping_add(c as u64);
            }
            q[j] = qhat as u64;
        }
        un.truncate(n);
        let mut r = Big { limbs: un };
        r.trim();
        let r = r.shr(s);
        let mut qb = Big { limbs: q };
        qb.trim();
        (qb, r)
    }

    pub fn div(&self, d: &Big) -> Big {
        self.divrem(d).0
    }

    pub fn rem(&self, d: &Big) -> Big {
        self.divrem(d).1
    }

    /// Lowercase hex without prefix ("0" for zero).
    pub fn to_hex(&self) -> alloc::string::String {
        use core::fmt::Write;
        let mut s = alloc::string::String::new();
        match self.limbs.last() {
            None => s.push('0'),
            Some(top) => {
                let _ = write!(s, "{top:x}");
                for l in self.limbs.iter().rev().skip(1) {
                    let _ = write!(s, "{l:016x}");
                }
            }
        }
        s
    }

    pub fn from_hex(s: &str) -> Option<Big> {
        let mut acc = Big::zero();
        for ch in s.bytes() {
            let v = (ch as char).to_digit(16)? as u64;
            acc = acc.shl(4).add_u64(v);
        }
        Some(acc)
    }
}

impl Ord for Big {
    fn cmp(&self, o: &Big) -> Ordering {
        if self.limbs.len() != o.limbs.len() {
            return self.limbs.len().cmp(&o.limbs.len());
        }
        for i in (0..self.limbs.len()).rev() {
            if self.limbs[i] != o.limbs[i] {
                return self.limbs[i].cmp(&o.limbs[i]);
            }
        }
        Ordering::Equal
    }
}

impl PartialOrd for Big {
    fn partial_cmp(&self, o: &Big) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl fmt::Display for Big {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_zero() {
            return f.write_str("0");
        }
        const CHUNK: u64 = 10_000_000_000_000_000_000;
        let mut parts = Vec::new();
        let mut cur = self.clone();
        while !cur.is_zero() {
            let (q, r) = cur.divrem_u64(CHUNK);
            parts.push(r);
            cur = q;
        }
        write!(f, "{}", parts[parts.len() - 1])?;
        for p in parts.iter().rev().skip(1) {
            write!(f, "{p:019}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Big {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Big({self})")
    }
}

/// Sum over i in [0, n) of floor((a*i + b) / m), for m >= 1 (AtCoder Library's
/// floor_sum_unsigned, a Euclid-like descent in O(log m) steps).
pub fn floor_sum(n: &Big, m: &Big, a: &Big, b: &Big) -> Big {
    let (mut n, mut m, mut a, mut b) = (n.clone(), m.clone(), a.clone(), b.clone());
    let mut ans = Big::zero();
    loop {
        if a >= m {
            let (q, r) = a.divrem(&m);
            if !n.is_zero() {
                let t = n.mul(&n.sub_u64(1)).shr(1);
                ans = ans.add(&t.mul(&q));
            }
            a = r;
        }
        if b >= m {
            let (q, r) = b.divrem(&m);
            ans = ans.add(&n.mul(&q));
            b = r;
        }
        let y_max = a.mul(&n).add(&b);
        if y_max < m {
            break;
        }
        let (q, r) = y_max.divrem(&m);
        n = q;
        b = r;
        core::mem::swap(&mut m, &mut a);
    }
    ans
}

/// Number of x in [x0, x1] with (a*x) mod m in [lo, hi], for 0 <= lo <= hi < m.
pub fn count_mod_window(a: &Big, m: &Big, x0: &Big, x1: &Big, lo: &Big, hi: &Big) -> Big {
    if x0 > x1 {
        return Big::zero();
    }
    debug_assert!(lo <= hi && hi < m);
    let n = x1.sub(x0).add_u64(1);
    let a = a.rem(m);
    let b = a.mul(x0);
    // [t >= lo] - [t > hi] with t = (a*x + b) mod m, written as a difference of
    // floor sums whose offsets stay non-negative.
    let up = floor_sum(&n, m, &a, &b.add(m).sub(lo));
    let down = floor_sum(&n, m, &a, &b.add(m).sub_u64(1).sub(hi));
    up.sub(&down)
}

/// Every x in [x0, x1] with (a*x) mod m in [lo, hi], by bisection on counts.
/// Stops after `limit` solutions and returns None if there are more.
pub fn solve_mod_window(a: &Big, m: &Big, x0: &Big, x1: &Big, lo: &Big, hi: &Big, limit: usize) -> Option<Vec<Big>> {
    let total = count_mod_window(a, m, x0, x1, lo, hi);
    if total > Big::from_u64(limit as u64) {
        return None;
    }
    let mut out = Vec::new();
    let mut stack = vec![(x0.clone(), x1.clone(), total)];
    while let Some((l, r, c)) = stack.pop() {
        if c.is_zero() {
            continue;
        }
        if l == r {
            out.push(l);
            continue;
        }
        let mid = l.add(&r).shr(1);
        let cl = count_mod_window(a, m, &l, &mid, lo, hi);
        let cr = c.sub(&cl);
        stack.push((mid.add_u64(1), r, cr));
        stack.push((l, mid, cl));
    }
    out.sort();
    Some(out)
}

/// Smallest `y >= 0` with `(a*y) mod m` in `[lo, hi]` (`1 <= m`, `lo <= hi < m`),
/// by the Euclid-like reduction with reflection: `O(log m)` steps.
fn first_mul_in(a: &Big, m: &Big, lo: &Big, hi: &Big) -> Option<Big> {
    if lo.is_zero() {
        return Some(Big::zero());
    }
    let a = a.rem(m);
    if a.is_zero() {
        return None;
    }
    // No wrap: the first multiple of a at or above lo.
    let (q, r) = lo.divrem(&a);
    let y1 = if r.is_zero() { q } else { q.add_u64(1) };
    if a.mul(&y1) <= *hi {
        return Some(y1);
    }
    // Reflection: (a y) mod m in [lo, hi] (never 0) iff ((m - a) y) mod m in [m - hi, m - lo].
    if a.shl(1) > *m {
        return first_mul_in(&m.sub(&a), m, &m.sub(hi), &m.sub(lo));
    }
    // a y = lo + m k + s, 0 <= s <= hi - lo, for the least k >= 1 with
    // (-lo - m k) mod a <= hi - lo; then y = ceil((lo + m k) / a).
    let neg = |v: &Big| {
        let r = v.rem(&a);
        if r.is_zero() { r } else { a.sub(&r) }
    };
    let k = first_affine_in(&neg(m), &neg(lo), &a, &Big::zero(), &hi.sub(lo))?;
    let t = lo.add(&m.mul(&k));
    let (q, r) = t.divrem(&a);
    Some(if r.is_zero() { q } else { q.add_u64(1) })
}

/// Smallest `y >= 0` with `(a*y + b) mod m` in `[lo, hi]` (`b < m`, `lo <= hi < m`).
pub fn first_affine_in(a: &Big, b: &Big, m: &Big, lo: &Big, hi: &Big) -> Option<Big> {
    if b >= lo && b <= hi {
        return Some(Big::zero());
    }
    if b < lo {
        first_mul_in(a, m, &lo.sub(b), &hi.sub(b))
    } else {
        first_mul_in(a, m, &lo.add(m).sub(b), &hi.add(m).sub(b))
    }
}

/// Smallest `x` in `[x0, x1]` with `x ≡ parity (mod 2)` and `(a*x) mod m` in
/// `[lo, hi]`, or None.
pub fn first_mod_window_parity(a: &Big, m: &Big, x0: &Big, x1: &Big, lo: &Big, hi: &Big, parity: bool) -> Option<Big> {
    let s0 = if x0.is_odd() == parity { x0.clone() } else { x0.add_u64(1) };
    if s0 > *x1 {
        return None;
    }
    let tmax = x1.sub(&s0).shr(1);
    let am = a.rem(m);
    let t = first_affine_in(&am.shl(1).rem(m), &am.mul(&s0).rem(m), m, lo, hi)?;
    if t > tmax { None } else { Some(s0.add(&t.shl(1))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    #[test]
    fn arithmetic_matches_u128() {
        let mut s = 0x1234_5678_9abc_def1u64;
        for _ in 0..20_000 {
            let a = (rng(&mut s) as u128) << (rng(&mut s) % 64) | rng(&mut s) as u128;
            let b = ((rng(&mut s) as u128) >> (rng(&mut s) % 64)) | 1;
            let (ba, bb) = (Big::from_u128(a), Big::from_u128(b));
            assert_eq!(ba.divrem(&bb), (Big::from_u128(a / b), Big::from_u128(a % b)));
            if let Some(p) = a.checked_mul(b) {
                assert_eq!(ba.mul(&bb), Big::from_u128(p));
            }
            if let Some(p) = a.checked_add(b) {
                assert_eq!(ba.add(&bb), Big::from_u128(p));
            }
            if a >= b {
                assert_eq!(ba.sub(&bb), Big::from_u128(a - b));
            }
            let k = (rng(&mut s) % 70) as u32;
            assert_eq!(ba.shr(k), Big::from_u128(a >> k));
            if a.leading_zeros() >= k {
                assert_eq!(ba.shl(k), Big::from_u128(a << k));
            }
            assert_eq!(ba.cmp(&bb), a.cmp(&b));
        }
    }

    #[test]
    fn division_identity_large() {
        let mut s = 0xdead_beef_cafe_f00du64;
        for _ in 0..2_000 {
            let mut a = Big::zero();
            for _ in 0..(rng(&mut s) % 20) {
                a = a.shl(64).add_u64(rng(&mut s));
            }
            let mut d = Big::zero();
            for _ in 0..(1 + rng(&mut s) % 12) {
                d = d.shl(64).add_u64(rng(&mut s) >> (rng(&mut s) % 64));
            }
            if d.is_zero() {
                continue;
            }
            let (q, r) = a.divrem(&d);
            assert!(r < d);
            assert_eq!(q.mul(&d).add(&r), a);
        }
    }

    #[test]
    fn pow_and_hex_and_decimal() {
        assert_eq!(Big::pow(10, 30).to_string(), "1000000000000000000000000000000");
        assert_eq!(Big::pow(5, 3), Big::from_u64(125));
        assert_eq!(Big::pow2(130).bits(), 131);
        let x = Big::pow(7, 90);
        assert_eq!(Big::from_hex(&x.to_hex()), Some(x.clone()));
        assert_eq!(x.low_bits(70), x.sub(&x.shr(70).shl(70)));
    }

    #[test]
    fn floor_sum_and_windows_match_brute_force() {
        let mut s = 0x0f0f_1234_5555_9999u64;
        for _ in 0..3_000 {
            let n = rng(&mut s) % 300;
            let m = 1 + rng(&mut s) % 500;
            let a = rng(&mut s) % 2000;
            let b = rng(&mut s) % 2000;
            let brute: u64 = (0..n).map(|i| (a * i + b) / m).sum();
            let fs = floor_sum(&Big::from_u64(n), &Big::from_u64(m), &Big::from_u64(a), &Big::from_u64(b));
            assert_eq!(fs, Big::from_u64(brute));
            let lo = rng(&mut s) % m;
            let hi = lo + rng(&mut s) % (m - lo);
            let x0 = rng(&mut s) % 400;
            let x1 = x0 + rng(&mut s) % 400;
            let sols: Vec<u64> = (x0..=x1).filter(|x| (a * x) % m >= lo && (a * x) % m <= hi).collect();
            let big = |v: u64| Big::from_u64(v);
            let c = count_mod_window(&big(a), &big(m), &big(x0), &big(x1), &big(lo), &big(hi));
            assert_eq!(c, big(sols.len() as u64));
            let got = solve_mod_window(&big(a), &big(m), &big(x0), &big(x1), &big(lo), &big(hi), 10_000).unwrap();
            assert_eq!(got, sols.iter().map(|&v| big(v)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn first_mod_window_parity_matches_brute_force() {
        let mut s = 0xfeed_beef_0123_4567u64;
        for _ in 0..20_000 {
            let m = 1 + rng(&mut s) % 500;
            let a = rng(&mut s) % (2 * m);
            let lo = rng(&mut s) % m;
            let hi = lo + rng(&mut s) % (m - lo);
            let x0 = rng(&mut s) % 300;
            let x1 = x0 + rng(&mut s) % 400;
            let parity = rng(&mut s) % 2 == 1;
            let want = (x0..=x1).find(|x| (x % 2 == 1) == parity && (a * x % m) >= lo && (a * x % m) <= hi);
            let b = Big::from_u64;
            let got = first_mod_window_parity(&b(a), &b(m), &b(x0), &b(x1), &b(lo), &b(hi), parity).map(|v| v.to_u64().unwrap());
            assert_eq!(got, want, "a={a} m={m} [{lo},{hi}] x in [{x0},{x1}] parity {parity}");
        }
    }
}
