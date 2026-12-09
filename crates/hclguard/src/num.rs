//! Arbitrary-precision binary floating point with the exact semantics of Go's
//! `math/big.Float` (rounding mode `ToNearestEven`), as used by go-cty for
//! every HCL number.
//!
//! Terraform's numbers are `*big.Float` values with a per-value precision
//! (512 bits for parsed literals, 64 bits for loop indexes, and whatever the
//! arithmetic rules derive). Results depend on that precision, on Go's
//! decimal parsing algorithm (which is not correctly rounded: it multiplies by
//! a rounded power of five), and on Go's "shortest" formatting, which uses
//! symmetric half-ulp bounds. This module mirrors the Go algorithms
//! operation by operation; the layout (64-bit words, mantissa normalised so
//! that the top word's high bit is set, value = 0.mant × 2^exp) is kept
//! because Go's quotient and rounding steps depend on it.
//!
//! Ported from the Go standard library (`src/math/big/float.go`,
//! `floatconv.go`, `ftoa.go`, `decimal.go`), Copyright 2014 The Go Authors,
//! BSD-3-Clause.

use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

type Nat = Vec<u64>;
const W: u32 = 64;
/// `math/big.MinExp`
const MIN_EXP: i64 = i32::MIN as i64;
/// `math/big.MaxExp`
const MAX_EXP: i64 = i32::MAX as i64;

// ---------------------------------------------------------------------------
// natural numbers (little-endian u64 words, no high zero words)

fn norm(mut z: Nat) -> Nat {
    while z.last() == Some(&0) {
        z.pop();
    }
    z
}

fn nat_cmp(x: &[u64], y: &[u64]) -> Ordering {
    if x.len() != y.len() {
        return x.len().cmp(&y.len());
    }
    for i in (0..x.len()).rev() {
        if x[i] != y[i] {
            return x[i].cmp(&y[i]);
        }
    }
    Ordering::Equal
}

fn nat_add(x: &[u64], y: &[u64]) -> Nat {
    let (a, b) = if x.len() >= y.len() { (x, y) } else { (y, x) };
    let mut z = Vec::with_capacity(a.len() + 1);
    let mut c = 0u64;
    for i in 0..a.len() {
        let (s1, c1) = a[i].overflowing_add(if i < b.len() { b[i] } else { 0 });
        let (s2, c2) = s1.overflowing_add(c);
        z.push(s2);
        c = (c1 as u64) + (c2 as u64);
    }
    if c != 0 {
        z.push(c);
    }
    norm(z)
}

/// x - y, requires x >= y
fn nat_sub(x: &[u64], y: &[u64]) -> Nat {
    let mut z = Vec::with_capacity(x.len());
    let mut b = 0u64;
    for i in 0..x.len() {
        let (d1, b1) = x[i].overflowing_sub(if i < y.len() { y[i] } else { 0 });
        let (d2, b2) = d1.overflowing_sub(b);
        z.push(d2);
        b = (b1 as u64) + (b2 as u64);
    }
    debug_assert!(b == 0);
    norm(z)
}

fn nat_shl(x: &[u64], s: u64) -> Nat {
    if x.is_empty() {
        return Vec::new();
    }
    let words = (s / 64) as usize;
    let bits = (s % 64) as u32;
    let mut z = vec![0u64; words];
    if bits == 0 {
        z.extend_from_slice(x);
    } else {
        let mut carry = 0u64;
        for &w in x {
            z.push((w << bits) | carry);
            carry = w >> (64 - bits);
        }
        z.push(carry);
    }
    norm(z)
}

fn nat_shr(x: &[u64], s: u64) -> Nat {
    let words = (s / 64) as usize;
    if words >= x.len() {
        return Vec::new();
    }
    let bits = (s % 64) as u32;
    let src = &x[words..];
    let mut z = Vec::with_capacity(src.len());
    if bits == 0 {
        z.extend_from_slice(src);
    } else {
        for i in 0..src.len() {
            let hi = if i + 1 < src.len() {
                src[i + 1] << (64 - bits)
            } else {
                0
            };
            z.push((src[i] >> bits) | hi);
        }
    }
    norm(z)
}

fn nat_mul(x: &[u64], y: &[u64]) -> Nat {
    if x.is_empty() || y.is_empty() {
        return Vec::new();
    }
    let mut z = vec![0u64; x.len() + y.len()];
    for (i, &a) in x.iter().enumerate() {
        let mut carry: u128 = 0;
        for (j, &b) in y.iter().enumerate() {
            let t = (a as u128) * (b as u128) + (z[i + j] as u128) + carry;
            z[i + j] = t as u64;
            carry = t >> 64;
        }
        let mut k = i + y.len();
        while carry != 0 {
            let t = (z[k] as u128) + carry;
            z[k] = t as u64;
            carry = t >> 64;
            k += 1;
        }
    }
    norm(z)
}

/// z = x * m + a for single words
fn nat_mul_add_ww(x: &[u64], m: u64, a: u64) -> Nat {
    let mut z = Vec::with_capacity(x.len() + 1);
    let mut carry = a as u128;
    for &w in x {
        let t = (w as u128) * (m as u128) + carry;
        z.push(t as u64);
        carry = t >> 64;
    }
    if carry != 0 {
        z.push(carry as u64);
    }
    norm(z)
}

/// (q, r) with x = q*y + r, for a single word divisor
fn nat_divw(x: &[u64], y: u64) -> (Nat, u64) {
    let mut q = vec![0u64; x.len()];
    let mut r: u128 = 0;
    for i in (0..x.len()).rev() {
        let cur = (r << 64) | x[i] as u128;
        q[i] = (cur / y as u128) as u64;
        r = cur % y as u128;
    }
    (norm(q), r as u64)
}

/// Knuth algorithm D: (q, r) with u = q*v + r, v != 0
fn nat_divmod(u: &[u64], v: &[u64]) -> (Nat, Nat) {
    assert!(!v.is_empty(), "division by zero");
    if nat_cmp(u, v) == Ordering::Less {
        return (Vec::new(), u.to_vec());
    }
    if v.len() == 1 {
        let (q, r) = nat_divw(u, v[0]);
        return (q, norm(vec![r]));
    }
    let s = v[v.len() - 1].leading_zeros() as u64;
    let vn = nat_shl(v, s);
    let mut un = nat_shl(u, s);
    if un.len() == u.len() {
        un.push(0);
    }
    if un.len() < u.len() + 1 {
        un.resize(u.len() + 1, 0);
    }
    let n = vn.len();
    let m = un.len() - n - 1;
    let mut q = vec![0u64; m + 1];
    let b: u128 = 1 << 64;
    for j in (0..=m).rev() {
        let num = ((un[j + n] as u128) << 64) | un[j + n - 1] as u128;
        let mut qhat = num / vn[n - 1] as u128;
        let mut rhat = num % vn[n - 1] as u128;
        while qhat >= b || qhat * (vn[n - 2] as u128) > ((rhat << 64) | un[j + n - 2] as u128) {
            qhat -= 1;
            rhat += vn[n - 1] as u128;
            if rhat >= b {
                break;
            }
        }
        // multiply and subtract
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
            let mut c: u128 = 0;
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
    (norm(q), nat_shr(&norm(un), s))
}

fn nat_bitlen(x: &[u64]) -> u64 {
    match x.last() {
        None => 0,
        Some(&top) => (x.len() as u64 - 1) * 64 + (64 - top.leading_zeros() as u64),
    }
}

fn nat_trailing_zeros(x: &[u64]) -> u64 {
    for (i, &w) in x.iter().enumerate() {
        if w != 0 {
            return i as u64 * 64 + w.trailing_zeros() as u64;
        }
    }
    0
}

fn nat_bit(x: &[u64], i: u64) -> u64 {
    let w = (i / 64) as usize;
    if w >= x.len() {
        0
    } else {
        (x[w] >> (i % 64)) & 1
    }
}

/// 1 if any bit below position i is set
fn nat_sticky(x: &[u64], i: u64) -> u64 {
    let j = (i / 64) as usize;
    if j >= x.len() {
        return if x.iter().any(|&w| w != 0) { 1 } else { 0 };
    }
    if x[..j].iter().any(|&w| w != 0) {
        return 1;
    }
    let bits = i % 64;
    if bits > 0 && x[j] << (64 - bits) != 0 {
        1
    } else {
        0
    }
}

const TEN19: u64 = 10_000_000_000_000_000_000;

/// Decimal digits of x (no leading zeros; "0" for zero).
fn nat_to_decimal(x: &[u64]) -> Vec<u8> {
    if x.is_empty() {
        return vec![b'0'];
    }
    let mut chunks = Vec::new();
    let mut cur = x.to_vec();
    while !cur.is_empty() {
        let (q, r) = nat_divw(&cur, TEN19);
        chunks.push(r);
        cur = q;
    }
    let mut s = Vec::with_capacity(chunks.len() * 19);
    let top = chunks.pop().unwrap();
    s.extend_from_slice(alloc::format!("{}", top).as_bytes());
    for c in chunks.iter().rev() {
        s.extend_from_slice(alloc::format!("{:019}", c).as_bytes());
    }
    s
}

fn nat_pow5(k: u64) -> Nat {
    let mut result: Nat = vec![1];
    let mut base: Nat = vec![5];
    let mut e = k;
    while e > 0 {
        if e & 1 == 1 {
            result = nat_mul(&result, &base);
        }
        e >>= 1;
        if e > 0 {
            base = nat_mul(&base, &base);
        }
    }
    result
}

/// Shift left so that the top word's high bit is set; returns the shift.
fn fnorm(m: &mut Nat) -> i64 {
    let s = m[m.len() - 1].leading_zeros();
    if s > 0 {
        let mut carry = 0u64;
        for w in m.iter_mut() {
            let nw = (*w << s) | carry;
            carry = *w >> (64 - s);
            *w = nw;
        }
    }
    s as i64
}

// ---------------------------------------------------------------------------
// big.Float

/// Error raised where Go's `math/big` panics with `ErrNaN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NaN;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Form {
    Zero,
    Finite,
    Inf,
}

/// A Go `big.Float` (always `ToNearestEven`).
#[derive(Clone, Debug)]
pub struct BigFloat {
    prec: u32,
    form: Form,
    neg: bool,
    mant: Nat,
    exp: i32,
}

/// Rounding accuracy of a conversion (Go `big.Accuracy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accuracy {
    /// result < exact value
    Below,
    /// result == exact value
    Exact,
    /// result > exact value
    Above,
}

fn make_acc(above: bool) -> Accuracy {
    if above {
        Accuracy::Above
    } else {
        Accuracy::Below
    }
}

/// A signed big integer (result of [`BigFloat::int`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BigInt {
    neg: bool,
    abs: Nat,
}

impl BigInt {
    /// Zero.
    pub fn zero() -> Self {
        BigInt {
            neg: false,
            abs: Vec::new(),
        }
    }
    /// Comparison.
    #[allow(clippy::should_implement_trait)]
    pub fn cmp(&self, o: &BigInt) -> Ordering {
        match (self.neg, o.neg) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => nat_cmp(&self.abs, &o.abs),
            (true, true) => nat_cmp(&o.abs, &self.abs),
        }
    }
    /// Value as i64 if it fits.
    pub fn to_i64(&self) -> Option<i64> {
        if self.abs.len() > 1 {
            return None;
        }
        let m = self.abs.first().copied().unwrap_or(0);
        if self.neg {
            if m <= 1u64 << 63 {
                Some((m as i64).wrapping_neg())
            } else {
                None
            }
        } else if m < 1u64 << 63 {
            Some(m as i64)
        } else {
            None
        }
    }
}

impl BigFloat {
    fn zero_with_prec(prec: u32) -> Self {
        BigFloat {
            prec,
            form: Form::Zero,
            neg: false,
            mant: Vec::new(),
            exp: 0,
        }
    }

    /// `new(big.Float)` (precision 0, value +0).
    pub fn new() -> Self {
        Self::zero_with_prec(0)
    }

    /// `new(big.Float).SetInt64(v)` (precision 64), e.g. `cty.NumberIntVal`.
    pub fn from_i64(v: i64) -> Self {
        let mut z = Self::new();
        z.set_bits64(v < 0, v.unsigned_abs());
        z
    }

    /// `new(big.Float).SetPrec(prec).SetUint64(v)`
    fn from_u64_prec(v: u64, prec: u32) -> Self {
        let mut z = Self::zero_with_prec(prec);
        z.set_bits64(false, v);
        z
    }

    /// Positive or negative infinity with precision 0.
    pub fn inf(neg: bool) -> Self {
        BigFloat {
            prec: 0,
            form: Form::Inf,
            neg,
            mant: Vec::new(),
            exp: 0,
        }
    }

    fn set_bits64(&mut self, neg: bool, x: u64) {
        if self.prec == 0 {
            self.prec = 64;
        }
        self.neg = neg;
        if x == 0 {
            self.form = Form::Zero;
            return;
        }
        self.form = Form::Finite;
        let s = x.leading_zeros();
        self.mant = vec![x << s];
        self.exp = 64 - s as i32;
        if self.prec < 64 {
            self.round(0);
        }
    }

    /// Precision in bits.
    pub fn prec(&self) -> u32 {
        self.prec
    }
    /// True for ±Inf.
    pub fn is_inf(&self) -> bool {
        self.form == Form::Inf
    }
    /// True for ±0.
    pub fn is_zero(&self) -> bool {
        self.form == Form::Zero
    }
    /// Sign bit (also set for -0).
    pub fn signbit(&self) -> bool {
        self.neg
    }
    /// -1, 0, +1
    pub fn sign(&self) -> i32 {
        match self.form {
            Form::Zero => 0,
            _ if self.neg => -1,
            _ => 1,
        }
    }

    /// `MinPrec`: bits needed to represent the value exactly.
    pub fn min_prec(&self) -> u32 {
        if self.form != Form::Finite {
            return 0;
        }
        (self.mant.len() as u64 * 64 - nat_trailing_zeros(&self.mant)) as u32
    }

    /// `IsInt`
    pub fn is_int(&self) -> bool {
        if self.form != Form::Finite {
            return self.form == Form::Zero;
        }
        if self.exp <= 0 {
            return false;
        }
        self.prec <= self.exp as u32 || self.min_prec() <= self.exp as u32
    }

    fn round(&mut self, mut sbit: u64) {
        if self.form != Form::Finite {
            return;
        }
        let m = self.mant.len() as u32;
        let bits = m * W;
        if bits <= self.prec {
            return;
        }
        let r = (bits - self.prec - 1) as u64;
        let rbit = nat_bit(&self.mant, r);
        if sbit == 0 {
            // ToNearestEven needs the sticky bit whatever rbit is
            sbit = nat_sticky(&self.mant, r);
        }
        sbit &= 1;
        let n = self.prec.div_ceil(W);
        if m > n {
            let drop = (m - n) as usize;
            self.mant.drain(..drop);
        }
        let ntz = n * W - self.prec;
        let lsb: u64 = 1u64 << ntz;
        if rbit | sbit != 0 {
            let inc = rbit != 0 && (sbit != 0 || self.mant[0] & lsb != 0);
            if inc {
                // add lsb with carry
                let mut carry = lsb;
                for w in self.mant.iter_mut() {
                    let (s, c) = w.overflowing_add(carry);
                    *w = s;
                    carry = c as u64;
                    if carry == 0 {
                        break;
                    }
                }
                if carry != 0 {
                    if self.exp as i64 >= MAX_EXP {
                        self.form = Form::Inf;
                        return;
                    }
                    self.exp += 1;
                    // shift right by one and set msb
                    let len = self.mant.len();
                    for i in 0..len {
                        let hi = if i + 1 < len {
                            self.mant[i + 1] << 63
                        } else {
                            0
                        };
                        self.mant[i] = (self.mant[i] >> 1) | hi;
                    }
                    self.mant[len - 1] |= 1u64 << 63;
                }
            }
        }
        self.mant[0] &= !(lsb - 1);
    }

    fn set_exp_and_round(&mut self, exp: i64, sbit: u64) {
        if exp < MIN_EXP {
            self.form = Form::Zero;
            return;
        }
        if exp > MAX_EXP {
            self.form = Form::Inf;
            return;
        }
        self.form = Form::Finite;
        self.exp = exp as i32;
        self.round(sbit);
    }

    /// `SetPrec`
    pub fn set_prec(&mut self, prec: u32) {
        if prec == 0 {
            self.prec = 0;
            if self.form == Form::Finite {
                self.form = Form::Zero;
            }
            return;
        }
        let old = self.prec;
        self.prec = prec;
        if self.prec < old {
            self.round(0);
        }
    }

    /// `z.Set(x)` on a receiver with precision `zprec` (0 = take x's).
    fn set_from(zprec: u32, x: &BigFloat) -> BigFloat {
        let mut z = x.clone();
        if zprec == 0 {
            z.prec = x.prec;
        } else {
            z.prec = zprec;
            if zprec < x.prec {
                z.round(0);
            }
        }
        z
    }

    fn uadd(z: &mut BigFloat, x: &BigFloat, y: &BigFloat) {
        let mut ex = x.exp as i64 - x.mant.len() as i64 * 64;
        let ey = y.exp as i64 - y.mant.len() as i64 * 64;
        z.mant = match ex.cmp(&ey) {
            Ordering::Less => nat_add(&x.mant, &nat_shl(&y.mant, (ey - ex) as u64)),
            Ordering::Equal => nat_add(&x.mant, &y.mant),
            Ordering::Greater => {
                let t = nat_add(&nat_shl(&x.mant, (ex - ey) as u64), &y.mant);
                ex = ey;
                t
            }
        };
        let len = z.mant.len() as i64;
        let s = fnorm(&mut z.mant);
        z.set_exp_and_round(ex + len * 64 - s, 0);
    }

    fn usub(z: &mut BigFloat, x: &BigFloat, y: &BigFloat) {
        let mut ex = x.exp as i64 - x.mant.len() as i64 * 64;
        let ey = y.exp as i64 - y.mant.len() as i64 * 64;
        z.mant = match ex.cmp(&ey) {
            Ordering::Less => nat_sub(&x.mant, &nat_shl(&y.mant, (ey - ex) as u64)),
            Ordering::Equal => nat_sub(&x.mant, &y.mant),
            Ordering::Greater => {
                let t = nat_sub(&nat_shl(&x.mant, (ex - ey) as u64), &y.mant);
                ex = ey;
                t
            }
        };
        if z.mant.is_empty() {
            z.form = Form::Zero;
            z.neg = false;
            return;
        }
        let len = z.mant.len() as i64;
        let s = fnorm(&mut z.mant);
        z.set_exp_and_round(ex + len * 64 - s, 0);
    }

    fn umul(z: &mut BigFloat, x: &BigFloat, y: &BigFloat) {
        let e = x.exp as i64 + y.exp as i64;
        z.mant = nat_mul(&x.mant, &y.mant);
        let s = fnorm(&mut z.mant);
        z.set_exp_and_round(e - s, 0);
    }

    fn uquo(z: &mut BigFloat, x: &BigFloat, y: &BigFloat) {
        let n = (z.prec / W) as i64 + 1;
        let mut xadj = x.mant.clone();
        let dpad = n - x.mant.len() as i64 + y.mant.len() as i64;
        if dpad > 0 {
            let mut t = vec![0u64; dpad as usize];
            t.extend_from_slice(&x.mant);
            xadj = t;
        }
        let d = xadj.len() as i64 - y.mant.len() as i64;
        let (q, r) = nat_divmod(&xadj, &y.mant);
        z.mant = q;
        let e = x.exp as i64 - y.exp as i64 - (d - z.mant.len() as i64) * 64;
        let sbit = if r.is_empty() { 0 } else { 1 };
        let s = fnorm(&mut z.mant);
        z.set_exp_and_round(e - s, sbit);
    }

    fn ucmp(&self, y: &BigFloat) -> Ordering {
        if self.exp != y.exp {
            return self.exp.cmp(&y.exp);
        }
        let (mut i, mut j) = (self.mant.len(), y.mant.len());
        while i > 0 || j > 0 {
            let xm = if i > 0 {
                i -= 1;
                self.mant[i]
            } else {
                0
            };
            let ym = if j > 0 {
                j -= 1;
                y.mant[j]
            } else {
                0
            };
            if xm != ym {
                return xm.cmp(&ym);
            }
        }
        Ordering::Equal
    }

    /// `z.Add(x, y)` with `z.prec == zprec` beforehand (0 for `new(big.Float)`).
    pub fn add_prec(zprec: u32, x: &BigFloat, y: &BigFloat) -> Result<BigFloat, NaN> {
        let mut z = Self::zero_with_prec(if zprec == 0 {
            x.prec.max(y.prec)
        } else {
            zprec
        });
        if x.form == Form::Finite && y.form == Form::Finite {
            z.neg = x.neg;
            if x.neg == y.neg {
                Self::uadd(&mut z, x, y);
            } else if x.ucmp(y) == Ordering::Greater {
                Self::usub(&mut z, x, y);
            } else {
                z.neg = !z.neg;
                Self::usub(&mut z, y, x);
            }
            return Ok(z);
        }
        if x.form == Form::Inf && y.form == Form::Inf && x.neg != y.neg {
            return Err(NaN);
        }
        if x.form == Form::Zero && y.form == Form::Zero {
            z.neg = x.neg && y.neg;
            return Ok(z);
        }
        if x.form == Form::Inf || y.form == Form::Zero {
            return Ok(Self::set_from(z.prec, x));
        }
        Ok(Self::set_from(z.prec, y))
    }

    /// `new(big.Float).Add(x, y)`
    pub fn add(x: &BigFloat, y: &BigFloat) -> Result<BigFloat, NaN> {
        Self::add_prec(0, x, y)
    }

    /// `z.Sub(x, y)` with `z.prec == zprec` beforehand.
    pub fn sub_prec(zprec: u32, x: &BigFloat, y: &BigFloat) -> Result<BigFloat, NaN> {
        let mut z = Self::zero_with_prec(if zprec == 0 {
            x.prec.max(y.prec)
        } else {
            zprec
        });
        if x.form == Form::Finite && y.form == Form::Finite {
            z.neg = x.neg;
            if x.neg != y.neg {
                Self::uadd(&mut z, x, y);
            } else if x.ucmp(y) == Ordering::Greater {
                Self::usub(&mut z, x, y);
            } else {
                z.neg = !z.neg;
                Self::usub(&mut z, y, x);
            }
            return Ok(z);
        }
        if x.form == Form::Inf && y.form == Form::Inf && x.neg == y.neg {
            return Err(NaN);
        }
        if x.form == Form::Zero && y.form == Form::Zero {
            z.neg = x.neg && !y.neg;
            return Ok(z);
        }
        if x.form == Form::Inf || y.form == Form::Zero {
            return Ok(Self::set_from(z.prec, x));
        }
        let mut r = Self::set_from(z.prec, y);
        r.neg = !r.neg;
        Ok(r)
    }

    /// `z.Mul(x, y)` with `z.prec == zprec` beforehand.
    pub fn mul_prec(zprec: u32, x: &BigFloat, y: &BigFloat) -> Result<BigFloat, NaN> {
        let mut z = Self::zero_with_prec(if zprec == 0 {
            x.prec.max(y.prec)
        } else {
            zprec
        });
        z.neg = x.neg != y.neg;
        if x.form == Form::Finite && y.form == Form::Finite {
            Self::umul(&mut z, x, y);
            return Ok(z);
        }
        if x.form == Form::Zero && y.form == Form::Inf
            || x.form == Form::Inf && y.form == Form::Zero
        {
            return Err(NaN);
        }
        if x.form == Form::Inf || y.form == Form::Inf {
            z.form = Form::Inf;
            return Ok(z);
        }
        z.form = Form::Zero;
        Ok(z)
    }

    /// `z.Quo(x, y)` with `z.prec == zprec` beforehand.
    pub fn quo_prec(zprec: u32, x: &BigFloat, y: &BigFloat) -> Result<BigFloat, NaN> {
        let mut z = Self::zero_with_prec(if zprec == 0 {
            x.prec.max(y.prec)
        } else {
            zprec
        });
        z.neg = x.neg != y.neg;
        if x.form == Form::Finite && y.form == Form::Finite {
            Self::uquo(&mut z, x, y);
            return Ok(z);
        }
        if x.form == Form::Zero && y.form == Form::Zero
            || x.form == Form::Inf && y.form == Form::Inf
        {
            return Err(NaN);
        }
        if x.form == Form::Zero || y.form == Form::Inf {
            z.form = Form::Zero;
            return Ok(z);
        }
        z.form = Form::Inf;
        Ok(z)
    }

    /// `new(big.Float).Neg(x)`
    pub fn neg(x: &BigFloat) -> BigFloat {
        let mut z = x.clone();
        z.neg = !z.neg;
        z
    }

    /// `Cmp` (a total order on non-NaN values; Go's `big.Float.Cmp`).
    #[allow(clippy::should_implement_trait)]
    pub fn cmp(&self, y: &BigFloat) -> Ordering {
        let mx = self.ord();
        let my = y.ord();
        if mx != my {
            return mx.cmp(&my);
        }
        match mx {
            -1 => y.ucmp(self),
            1 => self.ucmp(y),
            _ => Ordering::Equal,
        }
    }

    fn ord(&self) -> i32 {
        let m = match self.form {
            Form::Finite => 1,
            Form::Zero => return 0,
            Form::Inf => 2,
        };
        if self.neg { -m } else { m }
    }

    /// `Int(nil)`: truncation toward zero; `None` for infinities.
    pub fn int(&self) -> (Option<BigInt>, Accuracy) {
        match self.form {
            Form::Finite => {
                let mut acc = make_acc(self.neg);
                if self.exp <= 0 {
                    return (Some(BigInt::zero()), acc);
                }
                let all_bits = self.mant.len() as u64 * 64;
                let exp = self.exp as u64;
                if self.min_prec() as u64 <= exp {
                    acc = Accuracy::Exact;
                }
                let abs = match exp.cmp(&all_bits) {
                    Ordering::Greater => nat_shl(&self.mant, exp - all_bits),
                    Ordering::Equal => self.mant.clone(),
                    Ordering::Less => nat_shr(&self.mant, all_bits - exp),
                };
                (Some(BigInt { neg: self.neg, abs }), acc)
            }
            Form::Zero => (Some(BigInt::zero()), Accuracy::Exact),
            Form::Inf => (None, make_acc(self.neg)),
        }
    }

    /// `SetInt` on a receiver of precision `zprec` (0 = new Float).
    pub fn set_int(zprec: u32, x: &BigInt) -> BigFloat {
        let bits = nat_bitlen(&x.abs) as u32;
        let mut z = Self::zero_with_prec(if zprec == 0 { bits.max(64) } else { zprec });
        z.neg = x.neg;
        if x.abs.is_empty() {
            z.form = Form::Zero;
            return z;
        }
        z.mant = x.abs.clone();
        fnorm(&mut z.mant);
        z.set_exp_and_round(bits as i64, 0);
        z
    }

    /// `Copy(x)` then `SetInt(i)`: the receiver keeps x's precision and
    /// x's sign/form are overwritten.
    pub fn copy_set_int(x: &BigFloat, i: &BigInt) -> BigFloat {
        Self::set_int(x.prec, i)
    }

    // -----------------------------------------------------------------------
    // parsing (Float.Parse with base 10)

    /// `big.ParseFloat(s, 10, prec, big.ToNearestEven)`; `None` on error.
    pub fn parse(s: &[u8], prec: u32) -> Option<BigFloat> {
        if s == b"Inf" || s == b"inf" {
            let mut z = Self::inf(false);
            z.prec = prec;
            return Some(z);
        }
        if s.len() == 4
            && (s[0] == b'+' || s[0] == b'-')
            && (&s[1..] == b"Inf" || &s[1..] == b"inf")
        {
            let mut z = Self::inf(s[0] == b'-');
            z.prec = prec;
            return Some(z);
        }
        let mut i = 0;
        let mut neg = false;
        if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
            neg = s[i] == b'-';
            i += 1;
        } else if s.is_empty() {
            return None;
        }
        // mantissa
        let mut mant: Nat = Vec::new();
        let mut di: u64 = 0;
        let mut ndig = 0u32;
        let mut count: i64 = 0;
        let mut dp: i64 = -1;
        let mut frac_ok = true;
        while i < s.len() {
            let ch = s[i];
            if ch == b'.' && frac_ok {
                frac_ok = false;
                dp = count;
            } else if ch.is_ascii_digit() {
                count += 1;
                di = di * 10 + (ch - b'0') as u64;
                ndig += 1;
                if ndig == 19 {
                    mant = nat_mul_add_ww(&mant, TEN19, di);
                    di = 0;
                    ndig = 0;
                }
            } else {
                break;
            }
            i += 1;
        }
        if count == 0 {
            return None;
        }
        if ndig > 0 {
            mant = nat_mul_add_ww(&mant, 10u64.pow(ndig), di);
        }
        let fcount = if dp >= 0 { dp - count } else { count };
        // exponent
        let mut exp: i64 = 0;
        let mut ebase = 10;
        if i < s.len() {
            match s[i] {
                b'e' | b'E' => ebase = 10,
                b'p' | b'P' => ebase = 2,
                _ => return None,
            }
            i += 1;
            let mut digits: Vec<u8> = Vec::new();
            if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
                if s[i] == b'-' {
                    digits.push(b'-');
                }
                i += 1;
            }
            let start = i;
            while i < s.len() && s[i].is_ascii_digit() {
                digits.push(s[i]);
                i += 1;
            }
            if i == start {
                return None;
            }
            exp = parse_i64(&digits)?;
        }
        if i != s.len() {
            return None;
        }
        let mut z = Self::zero_with_prec(prec);
        z.neg = neg;
        if mant.is_empty() {
            z.form = Form::Zero;
            return Some(z);
        }
        let len = mant.len() as i64;
        let s_norm = fnorm(&mut mant);
        let mut exp2: i64 = len * 64 - s_norm;
        let mut exp5: i64 = 0;
        if fcount < 0 {
            exp5 = fcount;
            exp2 += fcount;
        }
        if ebase == 10 {
            exp5 = exp5.checked_add(exp)?;
        }
        exp2 = exp2.checked_add(exp)?;
        if !(MIN_EXP..=MAX_EXP).contains(&exp2) {
            return None;
        }
        z.form = Form::Finite;
        z.mant = mant;
        z.exp = exp2 as i32;
        if exp5 == 0 {
            z.round(0);
            return Some(z);
        }
        let p = Self::pow5(exp5.unsigned_abs(), z.prec + 64);
        let r = if exp5 < 0 {
            Self::quo_prec(z.prec, &z, &p).ok()?
        } else {
            Self::mul_prec(z.prec, &z, &p).ok()?
        };
        Some(r)
    }

    /// Go's `(*Float).pow5` on a receiver of precision `prec`.
    fn pow5(n: u64, prec: u32) -> BigFloat {
        const M: u64 = 27;
        if n <= M {
            return Self::from_u64_prec(5u64.pow(n as u32), prec);
        }
        let mut z = Self::from_u64_prec(5u64.pow(M as u32), prec);
        let mut n = n - M;
        let mut f = Self::from_u64_prec(5, prec + 64);
        while n > 0 {
            if n & 1 != 0 {
                z = Self::mul_prec(z.prec, &z, &f).expect("finite");
            }
            f = Self::mul_prec(f.prec, &f, &f).expect("finite");
            n >>= 1;
        }
        z
    }

    // -----------------------------------------------------------------------
    // formatting

    /// `Text('f', -1)`, or `None` when the exact decimal expansion would
    /// exceed `max_bits` bits of binary exponent (a guard against
    /// pathological literals such as `1e999999`, whose expansion has a
    /// million digits).
    pub fn text_f_shortest(&self, max_bits: u64) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        if self.neg {
            out.push(b'-');
        }
        if self.form == Form::Inf {
            if !self.neg {
                out.push(b'+');
            }
            out.extend_from_slice(b"Inf");
            return Some(out);
        }
        let mut d = Decimal::default();
        if self.form == Form::Finite {
            let shift = self.exp as i64 - nat_bitlen(&self.mant) as i64;
            if shift.unsigned_abs() > max_bits {
                return None;
            }
            d = Decimal::init(&self.mant, shift);
            self.round_shortest(&mut d, max_bits)?;
        }
        let prec = (d.mant.len() as i64 - d.exp).max(0);
        // fmtF
        if d.exp > 0 {
            let m = (d.mant.len() as i64).min(d.exp) as usize;
            out.extend_from_slice(&d.mant[..m]);
            out.resize(out.len() + (d.exp - m as i64) as usize, b'0');
        } else {
            out.push(b'0');
        }
        if prec > 0 {
            out.push(b'.');
            for i in 0..prec {
                out.push(d.at(d.exp + i));
            }
        }
        Some(out)
    }

    fn round_shortest(&self, d: &mut Decimal, max_bits: u64) -> Option<()> {
        if d.mant.is_empty() {
            return Some(());
        }
        let mut mant = self.mant.clone();
        let mut exp = self.exp as i64 - nat_bitlen(&mant) as i64;
        let s = nat_bitlen(&mant) as i64 - (self.prec as i64 + 1);
        if s < 0 {
            mant = nat_shl(&mant, (-s) as u64);
        } else if s > 0 {
            mant = nat_shr(&mant, s as u64);
        }
        exp += s;
        if exp.unsigned_abs() > max_bits + 2 * 64 {
            return None;
        }
        let lower = Decimal::init(&nat_sub(&mant, &[1]), exp);
        let upper = Decimal::init(&nat_add(&mant, &[1]), exp);
        let inclusive = mant.first().copied().unwrap_or(0) & 2 == 0;
        for i in 0..d.mant.len() {
            let m = d.mant[i];
            let l = lower.at(i as i64);
            let u = upper.at(i as i64);
            let okdown = l != m || inclusive && i + 1 == lower.mant.len();
            let okup = m != u && (inclusive || m + 1 < u || i + 1 < upper.mant.len());
            if okdown && okup {
                d.round(i + 1);
                return Some(());
            } else if okdown {
                d.round_down(i + 1);
                return Some(());
            } else if okup {
                d.round_up(i + 1);
                return Some(());
            }
        }
        Some(())
    }
}

impl Default for BigFloat {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_i64(digits: &[u8]) -> Option<i64> {
    let (neg, ds) = match digits.first() {
        Some(b'-') => (true, &digits[1..]),
        _ => (false, digits),
    };
    let mut v: i64 = 0;
    for &c in ds {
        v = v.checked_mul(10)?;
        let d = (c - b'0') as i64;
        v = if neg {
            v.checked_sub(d)?
        } else {
            v.checked_add(d)?
        };
    }
    Some(v)
}

/// Go's `big.decimal`: value = 0.mant × 10^exp, mant without trailing zeros.
#[derive(Default, Debug)]
struct Decimal {
    mant: Vec<u8>,
    exp: i64,
}

impl Decimal {
    /// Exact decimal of m × 2^shift.
    fn init(m: &[u64], shift: i64) -> Decimal {
        if m.is_empty() {
            return Decimal::default();
        }
        let mut m = m.to_vec();
        let mut shift = shift;
        if shift < 0 {
            let ntz = nat_trailing_zeros(&m);
            let s = ((-shift) as u64).min(ntz);
            m = nat_shr(&m, s);
            shift += s as i64;
        }
        if shift > 0 {
            m = nat_shl(&m, shift as u64);
            shift = 0;
        }
        // m × 2^shift with shift <= 0: m × 5^k / 10^k
        let k = (-shift) as u64;
        let digits_int = if k > 0 {
            nat_to_decimal(&nat_mul(&m, &nat_pow5(k)))
        } else {
            nat_to_decimal(&m)
        };
        let n = digits_int.len() as i64;
        let mut mant = digits_int;
        while mant.last() == Some(&b'0') {
            mant.pop();
        }
        let exp = if mant.is_empty() { 0 } else { n - k as i64 };
        Decimal { mant, exp }
    }

    fn at(&self, i: i64) -> u8 {
        if 0 <= i && (i as usize) < self.mant.len() {
            self.mant[i as usize]
        } else {
            b'0'
        }
    }

    fn should_round_up(&self, n: usize) -> bool {
        if self.mant[n] == b'5' && n + 1 == self.mant.len() {
            return n > 0 && (self.mant[n - 1] - b'0') & 1 != 0;
        }
        self.mant[n] >= b'5'
    }

    fn round(&mut self, n: usize) {
        if n >= self.mant.len() {
            return;
        }
        if self.should_round_up(n) {
            self.round_up(n);
        } else {
            self.round_down(n);
        }
    }

    fn round_up(&mut self, n: usize) {
        if n >= self.mant.len() {
            return;
        }
        let mut n = n;
        while n > 0 && self.mant[n - 1] >= b'9' {
            n -= 1;
        }
        if n == 0 {
            self.mant[0] = b'1';
            self.mant.truncate(1);
            self.exp += 1;
            return;
        }
        self.mant[n - 1] += 1;
        self.mant.truncate(n);
    }

    fn round_down(&mut self, n: usize) {
        if n >= self.mant.len() {
            return;
        }
        self.mant.truncate(n);
        while self.mant.last() == Some(&b'0') {
            self.mant.pop();
        }
        if self.mant.is_empty() {
            self.exp = 0;
        }
    }
}
