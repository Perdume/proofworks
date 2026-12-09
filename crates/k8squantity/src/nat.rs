//! Arbitrary-precision natural numbers in base 10^9, and a signed
//! "factored" integer `±coef · 10^zeros` on top of them.
//!
//! Base 10^9 keeps decimal input/output and powers of ten cheap, which is
//! what Quantity arithmetic needs: almost every operation is "multiply or
//! divide by a power of ten" or "count trailing decimal zeros". Keeping the
//! power of ten symbolic (`zeros`) lets values such as `10^(2^31)` exist
//! without materializing two billion digits.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

const BASE: u64 = 1_000_000_000;
const POW10_U32: [u32; 10] = [1, 10, 100, 1_000, 10_000, 100_000, 1_000_000, 10_000_000, 100_000_000, 1_000_000_000];

/// A natural number, little-endian limbs in base 10^9, no high zero limbs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Nat {
    limbs: Vec<u32>,
}

impl Nat {
    pub(crate) fn zero() -> Nat {
        Nat { limbs: Vec::new() }
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    pub(crate) fn from_u64(mut v: u64) -> Nat {
        let mut limbs = Vec::new();
        while v != 0 {
            limbs.push((v % BASE) as u32);
            v /= BASE;
        }
        Nat { limbs }
    }

    /// `digits` must be ASCII `0`..=`9` (leading zeros allowed).
    pub(crate) fn from_ascii_digits(digits: &[u8]) -> Nat {
        let mut limbs = Vec::with_capacity(digits.len() / 9 + 1);
        let mut end = digits.len();
        while end > 0 {
            let start = end.saturating_sub(9);
            let mut v = 0u32;
            for &d in &digits[start..end] {
                v = v * 10 + u32::from(d - b'0');
            }
            limbs.push(v);
            end = start;
        }
        let mut n = Nat { limbs };
        n.trim();
        n
    }

    fn trim(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    pub(crate) fn to_u64(&self) -> Option<u64> {
        let mut v: u64 = 0;
        for &l in self.limbs.iter().rev() {
            v = v.checked_mul(BASE)?.checked_add(u64::from(l))?;
        }
        Some(v)
    }

    /// The value modulo 2^64.
    pub(crate) fn low_u64(&self) -> u64 {
        let mut v: u64 = 0;
        for &l in self.limbs.iter().rev() {
            v = v.wrapping_mul(BASE).wrapping_add(u64::from(l));
        }
        v
    }

    pub(crate) fn mul_small(&mut self, m: u32) {
        if m == 0 {
            self.limbs.clear();
            return;
        }
        let mut carry: u64 = 0;
        for l in self.limbs.iter_mut() {
            let t = u64::from(*l) * u64::from(m) + carry;
            *l = (t % BASE) as u32;
            carry = t / BASE;
        }
        while carry != 0 {
            self.limbs.push((carry % BASE) as u32);
            carry /= BASE;
        }
    }

    pub(crate) fn add_small(&mut self, a: u32) {
        let mut carry = u64::from(a);
        for l in self.limbs.iter_mut() {
            if carry == 0 {
                return;
            }
            let t = u64::from(*l) + carry;
            *l = (t % BASE) as u32;
            carry = t / BASE;
        }
        while carry != 0 {
            self.limbs.push((carry % BASE) as u32);
            carry /= BASE;
        }
    }

    /// `self /= d`, returns the remainder. `d` must be non-zero.
    pub(crate) fn divrem_small(&mut self, d: u32) -> u32 {
        let mut rem: u64 = 0;
        for l in self.limbs.iter_mut().rev() {
            let t = rem * BASE + u64::from(*l);
            *l = (t / u64::from(d)) as u32;
            rem = t % u64::from(d);
        }
        self.trim();
        rem as u32
    }

    pub(crate) fn rem_small(&self, d: u32) -> u32 {
        let mut rem: u64 = 0;
        for &l in self.limbs.iter().rev() {
            rem = (rem * BASE + u64::from(l)) % u64::from(d);
        }
        rem as u32
    }

    pub(crate) fn mul_pow2(&mut self, mut e: u32) {
        while e >= 30 {
            self.mul_small(1 << 30);
            e -= 30;
        }
        self.mul_small(1 << e);
    }

    /// `self *= 10^k`. Callers bound `k`; this materializes the digits.
    pub(crate) fn mul_pow10(&mut self, k: u64) {
        if self.is_zero() || k == 0 {
            return;
        }
        let whole = (k / 9) as usize;
        let part = (k % 9) as usize;
        if whole > 0 {
            let mut v = vec![0u32; whole];
            v.extend_from_slice(&self.limbs);
            self.limbs = v;
        }
        if part > 0 {
            self.mul_small(POW10_U32[part]);
        }
    }

    /// `self = floor(self / 10^k)`; returns whether the remainder was non-zero.
    pub(crate) fn div_pow10(&mut self, k: u64) -> bool {
        if self.is_zero() || k == 0 {
            return false;
        }
        if k >= self.digit_count() {
            self.limbs.clear();
            return true;
        }
        let whole = (k / 9) as usize;
        let part = (k % 9) as usize;
        let mut inexact = self.limbs[..whole].iter().any(|&l| l != 0);
        self.limbs.drain(..whole);
        if part > 0 {
            inexact |= self.divrem_small(POW10_U32[part]) != 0;
        }
        self.trim();
        inexact
    }

    /// Number of trailing decimal zeros of a non-zero value (0 for zero).
    pub(crate) fn trailing_zeros10(&self) -> u64 {
        let mut n = 0u64;
        for &l in &self.limbs {
            if l == 0 {
                n += 9;
                continue;
            }
            let mut l = l;
            while l % 10 == 0 {
                l /= 10;
                n += 1;
            }
            return n;
        }
        0
    }

    /// Number of decimal digits (0 for zero).
    pub(crate) fn digit_count(&self) -> u64 {
        match self.limbs.last() {
            None => 0,
            Some(&top) => {
                let mut d = 1;
                let mut t = top;
                while t >= 10 {
                    t /= 10;
                    d += 1;
                }
                (self.limbs.len() as u64 - 1) * 9 + d
            }
        }
    }

    pub(crate) fn add_assign(&mut self, o: &Nat) {
        if self.limbs.len() < o.limbs.len() {
            self.limbs.resize(o.limbs.len(), 0);
        }
        let mut carry = 0u32;
        for i in 0..self.limbs.len() {
            let t = self.limbs[i] + o.limbs.get(i).copied().unwrap_or(0) + carry;
            if t >= BASE as u32 {
                self.limbs[i] = t - BASE as u32;
                carry = 1;
            } else {
                self.limbs[i] = t;
                carry = 0;
                if i >= o.limbs.len() {
                    break;
                }
            }
        }
        if carry != 0 {
            self.limbs.push(1);
        }
    }

    /// `self -= o`; requires `self >= o`.
    pub(crate) fn sub_assign(&mut self, o: &Nat) {
        let mut borrow = 0i64;
        for i in 0..self.limbs.len() {
            let mut t = i64::from(self.limbs[i]) - i64::from(o.limbs.get(i).copied().unwrap_or(0)) - borrow;
            if t < 0 {
                t += BASE as i64;
                borrow = 1;
            } else {
                borrow = 0;
            }
            self.limbs[i] = t as u32;
            if borrow == 0 && i >= o.limbs.len() {
                break;
            }
        }
        debug_assert_eq!(borrow, 0);
        self.trim();
    }

    pub(crate) fn mul(&self, o: &Nat) -> Nat {
        if self.is_zero() || o.is_zero() {
            return Nat::zero();
        }
        let mut acc = vec![0u64; self.limbs.len() + o.limbs.len() + 1];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in o.limbs.iter().enumerate() {
                let t = acc[i + j] + u64::from(a) * u64::from(b) + carry;
                acc[i + j] = t % BASE;
                carry = t / BASE;
            }
            let mut k = i + o.limbs.len();
            while carry != 0 {
                let t = acc[k] + carry;
                acc[k] = t % BASE;
                carry = t / BASE;
                k += 1;
            }
        }
        let mut n = Nat { limbs: acc.into_iter().map(|v| v as u32).collect() };
        n.trim();
        n
    }

    pub(crate) fn cmp_nat(&self, o: &Nat) -> Ordering {
        match self.limbs.len().cmp(&o.limbs.len()) {
            Ordering::Equal => {}
            other => return other,
        }
        for i in (0..self.limbs.len()).rev() {
            match self.limbs[i].cmp(&o.limbs[i]) {
                Ordering::Equal => {}
                other => return other,
            }
        }
        Ordering::Equal
    }

    pub(crate) fn write_decimal(&self, out: &mut String) {
        match self.limbs.last() {
            None => out.push('0'),
            Some(&top) => {
                push_u32(out, top, false);
                for &l in self.limbs.iter().rev().skip(1) {
                    push_u32(out, l, true);
                }
            }
        }
    }

    /// Binary limbs (base 2^32, little-endian) of the value.
    pub(crate) fn to_base2_32(&self) -> Vec<u32> {
        let mut n = self.clone();
        let mut out = Vec::new();
        while !n.is_zero() {
            // divide by 2^32 in two steps of 2^16 to stay within u64.
            let lo = n.divrem_small(1 << 16);
            let hi = n.divrem_small(1 << 16);
            out.push(lo | (hi << 16));
        }
        out
    }
}

fn push_u32(out: &mut String, v: u32, pad9: bool) {
    let mut buf = [b'0'; 9];
    let mut i = 9;
    let mut v = v;
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    let start = if pad9 { 0 } else { i };
    for &b in &buf[start..] {
        out.push(b as char);
    }
}

/// `10^k mod 2^64`.
pub(crate) fn pow10_mod64(mut k: u64) -> u64 {
    let mut base: u64 = 10;
    let mut acc: u64 = 1;
    while k > 0 {
        if k & 1 == 1 {
            acc = acc.wrapping_mul(base);
        }
        base = base.wrapping_mul(base);
        k >>= 1;
        if acc == 0 {
            return 0;
        }
    }
    acc
}

/// A signed integer `±coef · 10^zeros`. Zero is always `coef = 0, zeros = 0, neg = false`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Big {
    pub(crate) neg: bool,
    pub(crate) coef: Nat,
    pub(crate) zeros: u64,
}

/// A computation would need more digits than [`crate::MAX_DIGITS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TooLarge;

impl Big {
    pub(crate) fn zero() -> Big {
        Big::default()
    }

    pub(crate) fn from_i64(v: i64) -> Big {
        Big { neg: v < 0, coef: Nat::from_u64(v.unsigned_abs()), zeros: 0 }
    }

    pub(crate) fn from_nat(neg: bool, coef: Nat) -> Big {
        let neg = neg && !coef.is_zero();
        Big { neg, coef, zeros: 0 }
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.coef.is_zero()
    }

    pub(crate) fn sign(&self) -> i32 {
        if self.is_zero() {
            0
        } else if self.neg {
            -1
        } else {
            1
        }
    }

    pub(crate) fn negated(mut self) -> Big {
        if !self.is_zero() {
            self.neg = !self.neg;
        }
        self
    }

    pub(crate) fn abs(mut self) -> Big {
        self.neg = false;
        self
    }

    pub(crate) fn mul_pow10(&mut self, k: u64) {
        if !self.is_zero() {
            self.zeros = self.zeros.saturating_add(k);
        }
    }

    /// Truncating division by 10^k (toward zero); returns whether inexact.
    pub(crate) fn div_pow10_trunc(&mut self, k: u64) -> bool {
        if self.is_zero() {
            return false;
        }
        if self.zeros >= k {
            self.zeros -= k;
            return false;
        }
        let rest = k - self.zeros;
        self.zeros = 0;
        let inexact = self.coef.div_pow10(rest);
        if self.coef.is_zero() {
            self.neg = false;
        }
        inexact
    }

    pub(crate) fn mul_small(&mut self, m: u32) {
        self.coef.mul_small(m);
        if self.coef.is_zero() {
            *self = Big::zero();
        }
    }

    pub(crate) fn mul_i64(&self, y: i64) -> Big {
        let coef = self.coef.mul(&Nat::from_u64(y.unsigned_abs()));
        if coef.is_zero() {
            return Big::zero();
        }
        Big { neg: self.neg != (y < 0), coef, zeros: self.zeros }
    }

    /// Strip all factors of ten: returns (coef without trailing zeros, count).
    pub(crate) fn strip10(&self) -> (Big, u64) {
        if self.is_zero() {
            return (Big::zero(), 0);
        }
        let tz = self.coef.trailing_zeros10();
        let mut c = self.coef.clone();
        c.div_pow10(tz);
        (Big { neg: self.neg, coef: c, zeros: 0 }, tz.saturating_add(self.zeros))
    }

    /// The value with `zeros` folded into `coef`, if it has at most `limit` digits.
    pub(crate) fn materialize(&self, limit: u64) -> Result<Big, TooLarge> {
        if self.zeros == 0 {
            return Ok(self.clone());
        }
        if self.coef.digit_count().saturating_add(self.zeros) > limit {
            return Err(TooLarge);
        }
        let mut c = self.coef.clone();
        c.mul_pow10(self.zeros);
        Ok(Big { neg: self.neg, coef: c, zeros: 0 })
    }

    /// Number of decimal digits of |self| (0 for zero).
    pub(crate) fn digit_count(&self) -> u64 {
        if self.is_zero() { 0 } else { self.coef.digit_count().saturating_add(self.zeros) }
    }

    /// Go's `big.Int.Int64()`: low 64 bits of |x|, negated if x < 0.
    pub(crate) fn go_int64(&self) -> i64 {
        if self.is_zero() {
            return 0;
        }
        let v = self.coef.low_u64().wrapping_mul(pow10_mod64(self.zeros)) as i64;
        if self.neg { v.wrapping_neg() } else { v }
    }

    /// Exact value as i64, if it fits.
    pub(crate) fn to_i64(&self) -> Option<i64> {
        if self.is_zero() {
            return Some(0);
        }
        if self.digit_count() > 19 {
            return None;
        }
        let m = self.materialize(19).ok()?;
        let mag = m.coef.to_u64()?;
        if self.neg {
            if mag <= 1u64 << 63 { Some((mag as i64).wrapping_neg()) } else { None }
        } else {
            i64::try_from(mag).ok()
        }
    }

    fn cmp_abs(&self, o: &Big) -> Ordering {
        match (self.is_zero(), o.is_zero()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        let da = self.digit_count();
        let db = o.digit_count();
        if da != db {
            return da.cmp(&db);
        }
        // Same number of digits: compare the coefficients left-aligned.
        let la = self.coef.digit_count();
        let lb = o.coef.digit_count();
        let mut a = self.coef.clone();
        let mut b = o.coef.clone();
        if la < lb {
            a.mul_pow10(lb - la);
        } else {
            b.mul_pow10(la - lb);
        }
        a.cmp_nat(&b)
    }

    pub(crate) fn cmp_big(&self, o: &Big) -> Ordering {
        match self.sign().cmp(&o.sign()) {
            Ordering::Equal => {}
            other => return other,
        }
        let c = self.cmp_abs(o);
        if self.neg { c.reverse() } else { c }
    }

    /// Exact sum. Fails when aligning the operands needs more than `limit` digits.
    pub(crate) fn add(&self, o: &Big, limit: u64) -> Result<Big, TooLarge> {
        if self.is_zero() {
            return Ok(o.clone());
        }
        if o.is_zero() {
            return Ok(self.clone());
        }
        let z = self.zeros.min(o.zeros);
        let mut a = Big { neg: self.neg, coef: self.coef.clone(), zeros: self.zeros - z }.materialize(limit)?;
        let mut b = Big { neg: o.neg, coef: o.coef.clone(), zeros: o.zeros - z }.materialize(limit)?;
        let mut out = if a.neg == b.neg {
            a.coef.add_assign(&b.coef);
            a
        } else {
            match a.coef.cmp_nat(&b.coef) {
                Ordering::Equal => return Ok(Big::zero()),
                Ordering::Greater => {
                    a.coef.sub_assign(&b.coef);
                    a
                }
                Ordering::Less => {
                    b.coef.sub_assign(&a.coef);
                    b
                }
            }
        };
        out.zeros = z;
        Ok(out)
    }

    /// Decimal string of the full value (Go `big.Int.String()`).
    pub(crate) fn write_decimal(&self, out: &mut String) {
        if self.neg {
            out.push('-');
        }
        self.coef.write_decimal(out);
        if !self.is_zero() {
            for _ in 0..self.zeros {
                out.push('0');
            }
        }
    }

    /// Floor division by 10^k (Go `big.Int.DivMod`, Euclidean for a positive
    /// divisor) returning (quotient, remainder != 0).
    pub(crate) fn div_pow10_floor(&self, k: u64) -> (Big, bool) {
        let mut q = self.clone();
        let inexact = q.div_pow10_trunc(k);
        if inexact && self.neg {
            // trunc toward zero -> floor: one more away from zero.
            if q.is_zero() {
                q = Big::from_i64(-1);
            } else {
                let mut m = q.materialize(u64::MAX).unwrap_or_else(|_| q.clone());
                m.coef.add_small(1);
                q = m;
            }
        }
        (q, inexact)
    }
}
