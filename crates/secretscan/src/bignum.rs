//! Unsigned big integers (little-endian `u32` limbs), just enough to check
//! RSA private keys: multiply, divide with remainder (Knuth's algorithm D),
//! subtract, compare, and modular exponentiation for tests that make keys.

use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

/// A non-negative integer; no trailing zero limbs.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Big(pub Vec<u32>);

impl Ord for Big {
    fn cmp(&self, o: &Big) -> Ordering {
        if self.0.len() != o.0.len() {
            return self.0.len().cmp(&o.0.len());
        }
        for i in (0..self.0.len()).rev() {
            if self.0[i] != o.0[i] {
                return self.0[i].cmp(&o.0[i]);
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

impl Big {
    fn norm(mut v: Vec<u32>) -> Big {
        while v.last() == Some(&0) {
            v.pop();
        }
        Big(v)
    }
    /// From a small number.
    pub fn from_u64(x: u64) -> Big {
        Big::norm(vec![x as u32, (x >> 32) as u32])
    }
    /// From big-endian bytes.
    pub fn from_be(b: &[u8]) -> Big {
        let mut v = Vec::with_capacity(b.len() / 4 + 1);
        let mut i = b.len();
        while i > 0 {
            let lo = i.saturating_sub(4);
            let mut w = 0u32;
            for &x in &b[lo..i] {
                w = (w << 8) | x as u32;
            }
            v.push(w);
            i = lo;
        }
        Big::norm(v)
    }
    /// Minimal big-endian bytes (empty for zero).
    pub fn to_be(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.0.len() * 4);
        for w in self.0.iter().rev() {
            out.extend_from_slice(&w.to_be_bytes());
        }
        let z = out.iter().take_while(|&&x| x == 0).count();
        out.drain(..z);
        out
    }
    /// Zero?
    pub fn is_zero(&self) -> bool {
        self.0.is_empty()
    }
    /// One?
    pub fn is_one(&self) -> bool {
        self.0.len() == 1 && self.0[0] == 1
    }
    /// Number of bits.
    pub fn bits(&self) -> usize {
        match self.0.last() {
            None => 0,
            Some(&w) => self.0.len() * 32 - w.leading_zeros() as usize,
        }
    }
    /// Bit `i`.
    pub fn bit(&self, i: usize) -> bool {
        self.0.get(i / 32).is_some_and(|w| (w >> (i % 32)) & 1 == 1)
    }
    /// `self + o`.
    pub fn add(&self, o: &Big) -> Big {
        let n = self.0.len().max(o.0.len());
        let mut v = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let s = *self.0.get(i).unwrap_or(&0) as u64 + *o.0.get(i).unwrap_or(&0) as u64 + carry;
            v.push(s as u32);
            carry = s >> 32;
        }
        v.push(carry as u32);
        Big::norm(v)
    }
    /// `self - o`, `None` if negative.
    pub fn sub(&self, o: &Big) -> Option<Big> {
        if self.cmp(o) == Ordering::Less {
            return None;
        }
        let mut v = self.0.clone();
        let mut borrow = 0i64;
        for (i, x) in v.iter_mut().enumerate() {
            let d = *x as i64 - *o.0.get(i).unwrap_or(&0) as i64 - borrow;
            if d < 0 {
                *x = (d + (1i64 << 32)) as u32;
                borrow = 1;
            } else {
                *x = d as u32;
                borrow = 0;
            }
        }
        Some(Big::norm(v))
    }
    /// `self - 1` (`None` for zero).
    pub fn dec(&self) -> Option<Big> {
        self.sub(&Big::from_u64(1))
    }
    /// `self * o`.
    pub fn mul(&self, o: &Big) -> Big {
        if self.is_zero() || o.is_zero() {
            return Big::default();
        }
        let mut v = vec![0u32; self.0.len() + o.0.len()];
        for (i, &a) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in o.0.iter().enumerate() {
                let t = a as u64 * b as u64 + v[i + j] as u64 + carry;
                v[i + j] = t as u32;
                carry = t >> 32;
            }
            v[i + o.0.len()] = carry as u32;
        }
        Big::norm(v)
    }
    /// `(self / d, self % d)`; `None` when `d` is zero.
    pub fn divrem(&self, d: &Big) -> Option<(Big, Big)> {
        if d.is_zero() {
            return None;
        }
        if self.cmp(d) == Ordering::Less {
            return Some((Big::default(), self.clone()));
        }
        if d.0.len() == 1 {
            let dv = d.0[0] as u64;
            let mut q = vec![0u32; self.0.len()];
            let mut r = 0u64;
            for i in (0..self.0.len()).rev() {
                let cur = (r << 32) | self.0[i] as u64;
                q[i] = (cur / dv) as u32;
                r = cur % dv;
            }
            return Some((Big::norm(q), Big::from_u64(r)));
        }
        // Knuth D: normalize so the divisor's top limb has its high bit set.
        let s = d.0.last().unwrap().leading_zeros();
        let n = d.0.len();
        let vn = shl(&d.0, s, n);
        let mut un = shl(&self.0, s, self.0.len() + 1);
        let m = self.0.len() - n;
        let mut q = vec![0u32; m + 1];
        let b: u64 = 1 << 32;
        for j in (0..=m).rev() {
            let num = ((un[j + n] as u64) << 32) | un[j + n - 1] as u64;
            let mut qhat = num / vn[n - 1] as u64;
            let mut rhat = num % vn[n - 1] as u64;
            while qhat >= b || qhat * vn[n - 2] as u64 > ((rhat << 32) | un[j + n - 2] as u64) {
                qhat -= 1;
                rhat += vn[n - 1] as u64;
                if rhat >= b {
                    break;
                }
            }
            // multiply and subtract
            let mut borrow: i64 = 0;
            let mut carry: u64 = 0;
            for i in 0..n {
                let p = qhat * vn[i] as u64 + carry;
                carry = p >> 32;
                let t = un[i + j] as i64 - borrow - (p & 0xFFFF_FFFF) as i64;
                un[i + j] = t as u32;
                borrow = if t < 0 { 1 } else { 0 };
            }
            let t = un[j + n] as i64 - borrow - carry as i64;
            un[j + n] = t as u32;
            if t < 0 {
                // add back
                qhat -= 1;
                let mut c: u64 = 0;
                for i in 0..n {
                    let s2 = un[i + j] as u64 + vn[i] as u64 + c;
                    un[i + j] = s2 as u32;
                    c = s2 >> 32;
                }
                un[j + n] = un[j + n].wrapping_add(c as u32);
            }
            q[j] = qhat as u32;
        }
        let r = shr(&un[..n], s);
        Some((Big::norm(q), Big::norm(r)))
    }
    /// `self mod m`.
    pub fn rem(&self, m: &Big) -> Option<Big> {
        self.divrem(m).map(|x| x.1)
    }
    /// `self^e mod m`.
    pub fn modpow(&self, e: &Big, m: &Big) -> Big {
        let mut r = Big::from_u64(1).rem(m).unwrap_or_default();
        let base = self.rem(m).unwrap_or_default();
        for i in (0..e.bits()).rev() {
            r = r.mul(&r).rem(m).unwrap_or_default();
            if e.bit(i) {
                r = r.mul(&base).rem(m).unwrap_or_default();
            }
        }
        r
    }
}

/// `v << s` (s < 32) in exactly `len` limbs (`len` >= v.len()).
fn shl(v: &[u32], s: u32, len: usize) -> Vec<u32> {
    let mut out = vec![0u32; len];
    let mut carry = 0u32;
    for (i, &w) in v.iter().enumerate() {
        out[i] = (w << s) | carry;
        carry = if s == 0 { 0 } else { w >> (32 - s) };
    }
    if v.len() < len {
        out[v.len()] = carry;
    }
    out
}

fn shr(v: &[u32], s: u32) -> Vec<u32> {
    if s == 0 {
        return v.to_vec();
    }
    let mut out = vec![0u32; v.len()];
    for i in 0..v.len() {
        let hi = if i + 1 < v.len() {
            v[i + 1] << (32 - s)
        } else {
            0
        };
        out[i] = (v[i] >> s) | hi;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn divrem_matches_u128() {
        let mut x: u64 = 0x1234_5678_9abc_def1;
        for _ in 0..20000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let a = (x as u128) << 64 | x.rotate_left(17) as u128;
            let mut d = (x.rotate_left(29) as u128) >> (x % 64);
            if x % 3 == 0 {
                d |= (x as u128) << 40;
            }
            if d == 0 {
                continue;
            }
            let ab = Big::from_be(&a.to_be_bytes());
            let db = Big::from_be(&d.to_be_bytes());
            let (q, r) = ab.divrem(&db).unwrap();
            assert_eq!(q, Big::from_be(&(a / d).to_be_bytes()), "{a} / {d}");
            assert_eq!(r, Big::from_be(&(a % d).to_be_bytes()), "{a} % {d}");
            assert_eq!(q.mul(&db).add(&r), ab);
        }
    }
}
