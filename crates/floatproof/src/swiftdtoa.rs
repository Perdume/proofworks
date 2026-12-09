//! Integer model of Swift's shortest float printer (SwiftDtoa v2) for binary64
//! and Intel float80.
//!
//! Transcribed from `swift_dtoa_optimal_binary64_p`, `swift_dtoa_optimal_float80_p`
//! and `_swift_dtoa_256bit_backend` of `stdlib/public/runtime/SwiftDtoa.cpp`
//! (swift-6.2.4-RELEASE, the last release with the C file) and checked against
//! `_Float64ToASCII`, `_Float80ToASCII` and `_backend_256bit` of
//! `stdlib/public/core/FloatingPointToString.swift` (swift-6.4.3-RELEASE, the
//! Swift port that replaced it in 6.3). Both are pinned by SHA-256 in
//! `research/floatproof/swiftdtoa/`. The two versions differ in the decision
//! code at one place (binary64, "too many digits" branch, the midpoint of a
//! power of two: C tests `isBoundary`, Swift tests `d.significand == 0`, which
//! is never true for a nonzero value); [`Version`] selects it. The float80
//! model follows the C file (the certificate for float80 is about the C file).
//! The model also reports arithmetic events (a lost carry, a shift count out of
//! range), so the certificate can show they do not happen where it relies on
//! that.
//!
//! Layer 1 ([`scale64`], [`scale80`]) turns the bits into the scaled interval
//! `(u, l)` exactly as the code does (directed rounding of the power of ten and
//! of the products). Layer 2 ([`digits64`], [`digits80`]) is the digit
//! generation and last-digit adjustment on `(u, l)`. [`Out`] holds the digit
//! bytes as the code writes them, and [`Out::text`] applies the code's
//! `finishFormatting`.

use alloc::string::String;
use alloc::vec::Vec;

use crate::swiftdtoa_tables::{BINARY128, BINARY64, EXACT128};

/// Which source the model follows where they differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    /// `SwiftDtoa.cpp`, swift-6.2.4-RELEASE (compiled on a 64-bit target, so
    /// `HAVE_UINT128_T` is 1).
    C624,
    /// `FloatingPointToString.swift`, swift-6.4.3-RELEASE.
    Swift643,
}

/// Arithmetic events that make the versions differ or the code misbehave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Events {
    /// The 256-bit `multiply256xu32` lost a carry out of the top word (C wraps;
    /// Swift only `assert`s, which release builds drop).
    pub wrap256: bool,
    /// The 128-bit `l *= 10` / `u *= 10` / `delta * 10^8` wrapped.
    pub wrap128: bool,
    /// A shift count outside the range where C and Swift agree.
    pub bad_shift: bool,
    /// `upper.low += 2` of the 256-bit power-of-ten interval wrapped the low word.
    pub pow_wrap: bool,
}

/// What the digit generation wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Out {
    pub negative: bool,
    /// The byte in the "leading zero" slot before the digits; `b'0'` unless a
    /// carry reached it.
    pub lead: u8,
    /// The digit bytes after the slot, as written (a defect could leave a
    /// non-digit byte).
    pub digits: Vec<u8>,
    /// `base10Exponent`: the first digit stands for `10^exp10`.
    pub exp10: i32,
    pub force_exponential: bool,
    pub events: Events,
}

/// A decimal `digits * 10^exp` with no trailing zeros, wide enough for float80.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Dec {
    pub digits: u128,
    pub exp: i32,
}

impl Dec {
    pub fn normalized(mut self) -> Dec {
        if self.digits == 0 {
            return Dec { digits: 0, exp: 0 };
        }
        while self.digits % 10 == 0 {
            self.digits /= 10;
            self.exp += 1;
        }
        self
    }
    /// `"<digits>e<exp>"`, the certificate notation.
    pub fn tag(&self) -> String {
        alloc::format!("{}e{}", self.digits, self.exp)
    }
}

impl Out {
    /// The decimal the bytes denote, or `None` if a byte is not a digit or
    /// the leading slot is not `0`.
    pub fn decimal(&self) -> Option<Dec> {
        if self.lead != b'0' || self.digits.is_empty() {
            return None;
        }
        let mut d: u128 = 0;
        for &b in &self.digits {
            if !b.is_ascii_digit() {
                return None;
            }
            d = d.checked_mul(10)?.checked_add((b - b'0') as u128)?;
        }
        if d == 0 {
            return None;
        }
        let n = self.digits.len() as i32;
        Some(Dec { digits: d, exp: self.exp10 + 1 - n }.normalized())
    }

    /// `finishFormatting` of SwiftDtoa.cpp applied to the bytes (the sign in
    /// front). Swift 6.4.3's `_finishFormatting` writes the same text; the link
    /// harness checks that on every value it runs.
    pub fn text(&self) -> String {
        // buf = [lead, digits...] as in C, firstOutputChar = buf[0].
        let mut buf: Vec<u8> = Vec::with_capacity(48);
        buf.push(self.lead);
        buf.extend_from_slice(&self.digits);
        let digit_count = buf.len() as i32 - 1;
        let mut e = self.exp10;
        let mut out: Vec<u8> = Vec::new();
        if self.negative {
            out.push(b'-');
        }
        if e < -4 || self.force_exponential {
            buf[0] = buf[1];
            if digit_count > 1 {
                buf[1] = b'.';
            } else {
                buf.pop();
            }
            buf.push(b'e');
            if e < 0 {
                buf.push(b'-');
                e = -e;
            } else {
                buf.push(b'+');
            }
            if e > 99 {
                if e > 999 {
                    let h = e / 100;
                    buf.push(b'0' + (h / 10) as u8);
                    buf.push(b'0' + (h % 10) as u8);
                } else {
                    buf.push(b'0' + (e / 100) as u8);
                }
                e %= 100;
            }
            buf.push(b'0' + (e / 10) as u8);
            buf.push(b'0' + (e % 10) as u8);
        } else if e < 0 {
            // memmove(first - e, first, len); memset(first, '0', -e); first[1] = '.'
            let z = (-e) as usize;
            let mut nb = alloc::vec![b'0'; z];
            nb.extend_from_slice(&buf);
            nb[1] = b'.';
            buf = nb;
        } else if e + 1 < digit_count {
            let k = (e + 1) as usize;
            let mut nb: Vec<u8> = buf[1..=k].to_vec();
            nb.push(b'.');
            nb.extend_from_slice(&buf[k + 1..]);
            buf = nb;
        } else {
            let mut nb: Vec<u8> = buf[1..].to_vec();
            for _ in 0..(e - digit_count + 1) {
                nb.push(b'0');
            }
            nb.push(b'.');
            nb.push(b'0');
            buf = nb;
        }
        out.extend_from_slice(&buf);
        String::from_utf8_lossy(&out).into_owned()
    }
}

/// `binaryExponentFor10ToThe(p)`.
pub fn binary_exponent_for_10_to_the(p: i32) -> i32 {
    (((p as i64) * 55_732_705) >> 24) as i32 + 1
}

/// `decimalExponentFor2ToThe(e)`.
pub fn decimal_exponent_for_2_to_the(e: i32) -> i32 {
    (((e as i64) * 20_201_781) >> 26) as i32
}

/// `intervalContainingPowerOf10_Binary64(p)`: `(lower, upper, exponent)` with
/// `lower * 2^(exponent-128) <= 10^p <= upper * 2^(exponent-128)` (checked per
/// section by the certificate, not assumed).
pub fn pow10_64(p: i32) -> (u128, u128, i32) {
    pow10_64_m(p, 0)
}

/// [`pow10_64`] with an injected defect (`m != 0`, certificate mutation gate
/// only): mutation 1 drops the `+ 2` / `+ 1` of the upper bound.
pub fn pow10_64_m(p: i32, m: u8) -> (u128, u128, i32) {
    if (0..=55).contains(&p) {
        let i = p as usize;
        let exact = ((EXACT128[2 * i + 1] as u128) << 64) | EXACT128[2 * i] as u128;
        return (exact, exact, binary_exponent_for_10_to_the(p));
    }
    let index = p + 400;
    let main = index / 28;
    let base = ((BINARY64[2 * main as usize + 1] as u128) << 64) | BINARY64[2 * main as usize] as u128;
    let extra = index - main * 28;
    let mut e = binary_exponent_for_10_to_the(p - extra);
    let widen = |v: u128, w: u128| if m == 1 { v } else { v.wrapping_add(w) };
    if extra == 0 {
        (base, widen(base, 1), e)
    } else {
        let x = EXACT128[2 * extra as usize + 1];
        e += binary_exponent_for_10_to_the(extra);
        let lower = mul128x64_down(base, x);
        (lower, widen(lower, 2), e)
    }
}

/// `multiply128x64RoundingDown`: `floor(lhs * rhs / 2^64)`.
pub fn mul128x64_down(lhs: u128, rhs: u64) -> u128 {
    let h = (lhs >> 64) * rhs as u128;
    let l = (lhs as u64 as u128) * rhs as u128;
    h + (l >> 64)
}

/// `multiply128x64RoundingUp`: `h + ((l + 2^64 - 1) >> 64)`, i.e. the ceiling.
pub fn mul128x64_up(lhs: u128, rhs: u64) -> u128 {
    let h = (lhs >> 64) * rhs as u128;
    let l = (lhs as u64 as u128) * rhs as u128;
    h + ((l + ((1u128 << 64) - 1)) >> 64)
}

/// Decomposed finite nonzero binary64 as the code sees it.
#[derive(Clone, Copy, Debug)]
pub struct In64 {
    pub negative: bool,
    pub binary_exponent: i32,
    pub significand: u64,
    pub is_boundary: bool,
    pub is_odd: bool,
}

/// Step 0-1 of `swift_dtoa_optimal_binary64_p`; `None` for zero, inf, NaN.
pub fn decompose64(bits: u64) -> Option<In64> {
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let sig = bits & ((1u64 << 52) - 1);
    let negative = bits >> 63 != 0;
    if exp == 0x7ff || (exp == 0 && sig == 0) {
        return None;
    }
    let (binary_exponent, significand) =
        if exp == 0 { (1 - 1022, sig << 11) } else { (exp - 1022, (sig + (1u64 << 52)) << 11) };
    Some(In64 { negative, binary_exponent, significand, is_boundary: sig == 0, is_odd: sig & 1 != 0 })
}

/// Scaled interval of the binary64 path (Steps 2-5).
#[derive(Clone, Copy, Debug)]
pub struct Scaled64 {
    pub u: u128,
    pub l: u128,
    /// `base10Exponent` before Step 6.
    pub b0: i32,
    /// `p` passed to the power-of-ten function (`6 - b0`).
    pub p: i32,
    pub pow_lower: u128,
    pub pow_upper: u128,
    pub pow_exp: i32,
    /// `integerBits - extraBits`.
    pub shift: i32,
    pub events: Events,
}

pub fn scale64(x: &In64) -> Scaled64 {
    scale64_m(x, 0)
}

/// [`scale64`] with an injected defect (mutation gate only): 1 as in
/// [`pow10_64_m`], 5 doubles the half-ulp, 6 underestimates `base10Exponent`.
pub fn scale64_m(x: &In64, m: u8) -> Scaled64 {
    let half: u64 = if m == 5 { 1 << 11 } else { 1 << 10 };
    let quarter: u64 = half >> 1;
    let upper_mid = x.significand + half;
    let lower_mid = x.significand - if x.is_boundary { quarter } else { half };
    let b0 = decimal_exponent_for_2_to_the(x.binary_exponent) - (m == 6) as i32;
    let p = -b0 + 7 - 1;
    let (pd, pu, pe) = pow10_64_m(p, m);
    let extra = x.binary_exponent + pe;
    let shift = 32 - extra;
    let mut ev = Events::default();
    if !(0..64).contains(&shift) {
        ev.bad_shift = true;
    }
    let s = (shift & 127) as u32;
    let bias: u128 = ((1u64 << (shift & 63)) - 1) as u128;
    let (u, l);
    if x.is_odd {
        u = mul128x64_down(pd, upper_mid) >> s;
        let l1 = mul128x64_up(pu, lower_mid);
        let (sum, of) = l1.overflowing_add(bias);
        ev.wrap128 |= of;
        l = sum >> s;
    } else {
        let u1 = mul128x64_up(pu, upper_mid);
        let (sum, of) = u1.overflowing_add(bias);
        ev.wrap128 |= of;
        u = sum >> s;
        l = mul128x64_down(pd, lower_mid) >> s;
    }
    Scaled64 { u, l, b0, p, pow_lower: pd, pow_upper: pu, pow_exp: pe, shift, events: ev }
}

const MASK96: u128 = (1u128 << 96) - 1;

fn push2(v: &mut Vec<u8>, n: u32) {
    v.push(b'0' + (n / 10) as u8);
    v.push(b'0' + (n % 10) as u8);
}

/// Steps 6-8 of the binary64 path on a scaled interval.
pub fn digits64(x: &In64, s: &Scaled64, ver: Version) -> Out {
    digits64_m(x, s, ver, 0)
}

/// [`digits64`] with an injected defect (mutation gate only): 2 adjusts the
/// last digit without the two-candidates guard, 3 drops the halving of the
/// skew, 4 normalizes to eight integer digits instead of seven.
pub fn digits64_m(x: &In64, s: &Scaled64, ver: Version, m: u8) -> Out {
    let mut ev = s.events;
    let (mut u, mut l) = (s.u, s.l);
    let mut b = s.b0;
    let min_u: u128 = if m == 4 { 10_000_000u128 << 96 } else { 1_000_000u128 << 96 };
    while u < min_u {
        b -= 1;
        let (l2, o1) = l.overflowing_mul(10);
        let (u2, o2) = u.overflowing_mul(10);
        ev.wrap128 |= o1 | o2;
        l = l2;
        u = u2;
        if u == 0 {
            break;
        }
    }
    let mut t = u;
    let mut delta = u.wrapping_sub(l);
    let d12345678 = (t >> 96) as u32;
    t &= MASK96;
    let mut lead = b'0';
    let mut digits: Vec<u8> = Vec::with_capacity(24);
    if delta >= t {
        // "Too many digits": back out with 32-bit arithmetic.
        let u_high = (u >> 64) as u64;
        let mut l_high = (l >> 64) as u64;
        if l as u64 != 0 {
            l_high += 1;
        }
        let boundary_mid = match ver {
            Version::C624 => x.is_boundary,
            // `d.significand == 0` (the significand in [1, 2)) is false for
            // every nonzero value.
            Version::Swift643 => false,
        };
        let t_high = if boundary_mid { (u_high + l_high * 2) / 3 } else { (u_high + l_high) / 2 };
        let mut u0 = (u_high >> 32) as u32;
        let mut l0 = (l_high >> 32) as u32;
        if l_high & 0xffff_ffff != 0 {
            l0 = l0.wrapping_add(1);
        }
        let mut t0 = (t_high >> 32) as u32;
        let mut t0digits: i32 = 8;
        let mut u1 = u0 / 10;
        let mut l1 = l0.wrapping_add(9) / 10;
        let mut trailing_zeros = t == 0;
        let mut dropped = ((t_high.wrapping_mul(10)) >> 32) % 10;
        while u1 >= l1 && u1 != 0 {
            u0 = u1;
            l0 = l1;
            trailing_zeros &= dropped == 0;
            dropped = (t0 % 10) as u64;
            t0 /= 10;
            t0digits -= 1;
            u1 = u0 / 10;
            l1 = l0.wrapping_add(9) / 10;
        }
        if dropped > 5 || (dropped == 5 && !trailing_zeros) {
            t0 = t0.wrapping_add(1);
        } else if dropped == 5 && trailing_zeros {
            t0 = t0.wrapping_add(1);
            t0 &= !1;
        }
        // Write t0digits digits back to front, two at a time, as C does. A
        // value of t0digits or more digits (a carry) is not representable: C
        // loses the top pair or writes a non-digit, Swift's eight-digit store
        // drops it before `firstDigit`. Either way `lead` is not '0' then.
        let n = t0digits as usize;
        let mut bytes = alloc::vec![b'0'; n];
        let mut i = n;
        let mut v = t0;
        while i > 1 {
            i -= 2;
            let pair = v % 100;
            bytes[i] = b'0' + (pair / 10) as u8;
            bytes[i + 1] = b'0' + (pair % 10) as u8;
            v /= 100;
        }
        if i > 0 {
            bytes[0] = (b'0' as u32).wrapping_add(v) as u8;
        } else if v != 0 {
            bytes[0] = b'^';
        }
        if t0 >= 10u32.pow((t0digits - 1) as u32) {
            bytes[0] = b'^';
        }
        lead = bytes[0];
        digits.extend_from_slice(&bytes[1..]);
    } else {
        if d12345678 >= 10_000_000 {
            // Eight significant digits in the integer part: the two-digit table
            // would be read past its end. Flag it as a non-digit.
            lead = b'?';
        }
        let d = d12345678 % 100_000_000;
        let mut first8: Vec<u8> = Vec::with_capacity(8);
        push2(&mut first8, d / 1_000_000);
        push2(&mut first8, (d / 10_000) % 100);
        push2(&mut first8, (d / 100) % 100);
        push2(&mut first8, d % 100);
        if lead == b'0' {
            lead = first8[0];
        }
        digits.extend_from_slice(&first8[1..]);
        let (d0, o1) = delta.overflowing_mul(100_000_000);
        let (mut t0, o2) = t.overflowing_mul(100_000_000);
        ev.wrap128 |= o1 | o2;
        let bulk = (t0 >> 96) as u32;
        t0 &= MASK96;
        if d0 < t0 {
            push2(&mut digits, bulk / 1_000_000);
            push2(&mut digits, (bulk / 10_000) % 100);
            push2(&mut digits, (bulk / 100) % 100);
            push2(&mut digits, bulk % 100);
            t = t0;
            delta = d0;
        }
        while delta < t {
            let (d2, o1) = delta.overflowing_mul(10);
            let (t2, o2) = t.overflowing_mul(10);
            ev.wrap128 |= o1 | o2;
            delta = d2;
            t = t2;
            digits.push((b'0' as u32).wrapping_add((t >> 96) as u32) as u8);
            t &= MASK96;
        }
        let delta_high = (delta >> 36) as u64;
        let t_high = (t >> 36) as u64;
        let one: u64 = 1 << 60;
        if delta_high >= t_high + one || m == 2 {
            let skew = if x.is_boundary {
                delta_high.wrapping_sub(delta_high / 3).wrapping_sub(t_high)
            } else if m == 3 {
                delta_high.wrapping_sub(t_high)
            } else {
                (delta_high / 2).wrapping_sub(t_high)
            };
            adjust_last(&mut digits, skew, 60);
        }
    }
    let force = x.binary_exponent > 54 || (x.binary_exponent == 54 && !x.is_boundary);
    Out { negative: x.negative, lead, digits, exp10: b, force_exponential: force, events: ev }
}

/// The last-digit adjustment shared by both paths (`fb` fraction bits).
fn adjust_last(digits: &mut [u8], skew: u64, fb: u32) {
    let one: u64 = 1 << fb;
    let half = one >> 1;
    let last = digits.last_mut().expect("at least one digit");
    if skew & (one - 1) == half {
        let adjust = (skew >> fb) as u8;
        *last = last.wrapping_sub(adjust) & !1;
    } else {
        let adjust = (skew.wrapping_add(half) >> fb) as u8;
        *last = last.wrapping_sub(adjust);
    }
}

/// The full binary64 model.
pub fn model64(bits: u64, ver: Version) -> Option<Out> {
    model64_m(bits, ver, 0)
}

/// [`model64`] with injected defect `m` (0 = none; mutation gate only).
pub fn model64_m(bits: u64, ver: Version, m: u8) -> Option<Out> {
    let x = decompose64(bits)?;
    let s = scale64_m(&x, m);
    Some(digits64_m(&x, &s, ver, m))
}

// ---------------------------------------------------------------- float80

/// 256-bit unsigned integer, four 64-bit words, low word first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct U256(pub [u64; 4]);

impl U256 {
    pub fn high(&self) -> u64 {
        self.0[3]
    }
    fn lt(&self, o: &U256) -> bool {
        for i in (0..4).rev() {
            if self.0[i] != o.0[i] {
                return self.0[i] < o.0[i];
            }
        }
        false
    }
    fn sub(&self, o: &U256) -> U256 {
        let mut r = [0u64; 4];
        let mut borrow = 0u64;
        for (i, slot) in r.iter_mut().enumerate() {
            let (a, b1) = self.0[i].overflowing_sub(o.0[i]);
            let (a, b2) = a.overflowing_sub(borrow);
            *slot = a;
            borrow = (b1 | b2) as u64;
        }
        U256(r)
    }
    /// `multiply256xu32`; returns whether a carry left the top word.
    fn mul_u32(&mut self, k: u32) -> bool {
        let mut carry: u128 = 0;
        for w in self.0.iter_mut() {
            let t = (*w as u128) * k as u128 + carry;
            *w = t as u64;
            carry = t >> 64;
        }
        carry != 0
    }
    /// `extractIntegerPart256(.., bits)`.
    fn extract(&mut self, bits: u32) -> u64 {
        let ip = self.0[3] >> (64 - bits);
        self.0[3] &= (1u64 << (64 - bits)) - 1;
        ip
    }
    fn is_zero(&self) -> bool {
        self.0 == [0; 4]
    }
}

/// Exact floor (`up = false`) or ceiling of `a * m / 2^128` for a 256-bit `a`
/// and 128-bit `m` (`multiply256x128RoundingDown/Up`; both C and Swift compute
/// exactly this, the rounding-up version by adding `2^128 - 1`).
pub fn mul256x128(a: &U256, m: u128, up: bool) -> U256 {
    let mw = [m as u64, (m >> 64) as u64];
    let mut prod = [0u64; 6];
    for (i, &ai) in a.0.iter().enumerate() {
        let mut carry: u128 = 0;
        for (j, &mj) in mw.iter().enumerate() {
            let t = (ai as u128) * (mj as u128) + prod[i + j] as u128 + carry;
            prod[i + j] = t as u64;
            carry = t >> 64;
        }
        let mut k = i + 2;
        while carry != 0 && k < 6 {
            let t = prod[k] as u128 + carry;
            prod[k] = t as u64;
            carry = t >> 64;
            k += 1;
        }
    }
    if up && (prod[0] != 0 || prod[1] != 0) {
        // + (2^128 - 1) then floor: adds one to word 2 when the low half is nonzero
        let mut k = 2;
        loop {
            let (v, o) = prod[k].overflowing_add(1);
            prod[k] = v;
            if !o || k == 5 {
                break;
            }
            k += 1;
        }
    }
    U256([prod[2], prod[3], prod[4], prod[5]])
}

/// `intervalContainingPowerOf10_Binary128(p)` with C's `upper->low += 2` (no
/// carry); the flag reports a wrap of that word.
pub fn pow10_80(p: i32) -> (U256, U256, i32, bool) {
    if (0..=55).contains(&p) {
        let i = p as usize;
        let v = U256([0, 0, EXACT128[2 * i], EXACT128[2 * i + 1]]);
        return (v, v, binary_exponent_for_10_to_the(p), false);
    }
    let index = p + 4984;
    let o = (index / 56) as usize * 4;
    let mut lower = U256([BINARY128[o], BINARY128[o + 1], BINARY128[o + 2], BINARY128[o + 3]]);
    let extra = index % 56;
    let mut e = binary_exponent_for_10_to_the(p - extra);
    if extra > 0 {
        let x = ((EXACT128[2 * extra as usize + 1] as u128) << 64) | EXACT128[2 * extra as usize] as u128;
        lower = mul256x128(&lower, x, false);
        e += binary_exponent_for_10_to_the(extra);
    }
    let mut upper = lower;
    let (w, wrap) = upper.0[0].overflowing_add(2);
    upper.0[0] = w;
    (lower, upper, e, wrap)
}

/// Exact `floor(a / 2^s)` (`shiftRightRoundingDown256`, `0 <= s < 64`).
fn shr_down(a: &U256, s: u32) -> U256 {
    if s == 0 {
        return *a;
    }
    let mut r = [0u64; 4];
    for i in 0..4 {
        let hi = if i < 3 { a.0[i + 1] << (64 - s) } else { 0 };
        r[i] = (a.0[i] >> s) | hi;
    }
    U256(r)
}

/// `shiftRightRoundingUp256` of the C file: the exact ceiling of `a / 2^s`.
fn shr_up(a: &U256, s: u32) -> U256 {
    let bias: u64 = (1u64 << s) - 1;
    let low_all = a.0[0] & bias;
    let mut r = shr_down(a, s);
    if low_all != 0 {
        for w in r.0.iter_mut() {
            let (v, o) = w.overflowing_add(1);
            *w = v;
            if !o {
                break;
            }
        }
    }
    r
}

/// Decomposed finite nonzero float80.
#[derive(Clone, Copy, Debug)]
pub struct In80 {
    pub negative: bool,
    pub binary_exponent: i32,
    pub significand: u64,
    pub is_boundary: bool,
    pub is_odd: bool,
}

/// Step 0-1 of `swift_dtoa_optimal_float80_p` for the 16-bit sign/exponent
/// word and the 64-bit significand; `None` for zero, infinities, NaNs and the
/// invalid encodings the code prints as `nan` (unnormals, pseudo-NaN).
pub fn decompose80(se: u16, sig: u64) -> Option<In80> {
    let exp = (se & 0x7fff) as i32;
    let negative = se >> 15 != 0;
    if exp == 0x7fff {
        return None;
    }
    let is_boundary = sig & 0x7fff_ffff_ffff_ffff == 0;
    let binary_exponent = if exp == 0 {
        if sig == 0 {
            return None;
        }
        1 - 16382
    } else if sig >> 63 != 0 {
        exp - 16382
    } else {
        return None;
    };
    Some(In80 { negative, binary_exponent, significand: sig, is_boundary, is_odd: sig & 1 != 0 })
}

/// Scaled interval of the float80 path (Steps 2-5 of the 256-bit backend).
#[derive(Clone, Copy, Debug)]
pub struct Scaled80 {
    pub u: U256,
    pub l: U256,
    pub b0: i32,
    pub pow_lower: U256,
    pub pow_upper: U256,
    pub pow_exp: i32,
    pub shift: i32,
    pub events: Events,
}

pub fn scale80(x: &In80) -> Scaled80 {
    let half: u64 = 1 << 63;
    let quarter = half >> 1;
    let upper_mid: u128 = ((x.significand as u128) << 64) | half as u128;
    let lower_mid: u128 = (((x.significand - 1) as u128) << 64) | if x.is_boundary { (half + quarter) as u128 } else { half as u128 };
    let b0 = decimal_exponent_for_2_to_the(x.binary_exponent);
    let (pd, pu, pe, wrap) = pow10_80(-b0);
    let extra = x.binary_exponent + pe;
    let shift = 14 - extra;
    let mut ev = Events { pow_wrap: wrap, ..Events::default() };
    if !(0..32).contains(&shift) {
        ev.bad_shift = true;
    }
    let s = (shift & 63) as u32;
    let (u, l);
    if x.is_odd {
        u = shr_down(&mul256x128(&pd, upper_mid, false), s);
        l = shr_up(&mul256x128(&pu, lower_mid, true), s);
    } else {
        u = shr_up(&mul256x128(&pu, upper_mid, true), s);
        l = shr_down(&mul256x128(&pd, lower_mid, false), s);
    }
    Scaled80 { u, l, b0, pow_lower: pd, pow_upper: pu, pow_exp: pe, shift, events: ev }
}

/// Steps 6-8 of the 256-bit backend.
pub fn digits80(x: &In80, s: &Scaled80, ver: Version) -> Out {
    let mut ev = s.events;
    let (mut u, mut l) = (s.u, s.l);
    let mut b = s.b0;
    while u.high() < (1u64 << 50) {
        b -= 1;
        ev.wrap256 |= l.mul_u32(10);
        ev.wrap256 |= u.mul_u32(10);
        if u.is_zero() {
            break;
        }
    }
    let mut t = u;
    let mut delta = u.sub(&l);
    let mut digits: Vec<u8> = Vec::with_capacity(28);
    digits.push((b'0' as u64).wrapping_add(t.extract(14)) as u8);
    let four = match ver {
        Version::C624 => true,
        // Swift guards the four-digit and one-digit loops with `delta < t`.
        Version::Swift643 => delta.lt(&t),
    };
    if four {
        let mut d0 = delta;
        let mut t0 = t;
        ev.wrap256 |= d0.mul_u32(10_000);
        ev.wrap256 |= t0.mul_u32(10_000);
        let mut d1234 = t0.extract(14);
        while d0.lt(&t0) {
            let d12 = d1234 / 100;
            let d34 = d1234 % 100;
            digits.push(b'0' + (d12 / 10) as u8);
            digits.push(b'0' + (d12 % 10) as u8);
            digits.push(b'0' + (d34 / 10) as u8);
            digits.push(b'0' + (d34 % 10) as u8);
            t = t0;
            delta = d0;
            ev.wrap256 |= d0.mul_u32(10_000);
            ev.wrap256 |= t0.mul_u32(10_000);
            d1234 = t0.extract(14);
        }
        while delta.lt(&t) {
            ev.wrap256 |= delta.mul_u32(10);
            ev.wrap256 |= t.mul_u32(10);
            digits.push((b'0' as u64).wrapping_add(t.extract(14)) as u8);
        }
    }
    let delta_high = delta.high();
    let t_high = t.high();
    let one: u64 = 1 << 50;
    if delta_high >= t_high.wrapping_add(one) {
        let skew = if x.is_boundary {
            delta_high.wrapping_sub(delta_high / 3).wrapping_sub(t_high)
        } else {
            (delta_high / 2).wrapping_sub(t_high)
        };
        adjust_last(&mut digits, skew, 50);
    }
    let force = x.binary_exponent > 65 || (x.binary_exponent == 65 && !x.is_boundary);
    Out { negative: x.negative, lead: b'0', digits, exp10: b, force_exponential: force, events: ev }
}

/// The full float80 model.
pub fn model80(se: u16, sig: u64, ver: Version) -> Option<Out> {
    let x = decompose80(se, sig)?;
    let s = scale80(&x);
    Some(digits80(&x, &s, ver))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_texts() {
        let t = |x: f64| model64(x.to_bits(), Version::C624).unwrap().text();
        assert_eq!(t(1.0), "1.0");
        assert_eq!(t(0.1), "0.1");
        assert_eq!(t(-2.5), "-2.5");
        assert_eq!(t(1e23), "1e+23");
        assert_eq!(t(5e-324), "5e-324");
        assert_eq!(t(123456.0), "123456.0");
        assert_eq!(t(2.2250738585072014e-308), "2.2250738585072014e-308");
        assert_eq!(t(549755813888.15625), "549755813888.1562");
        assert_eq!(t(1.7976931348623157e308), "1.7976931348623157e+308");
        assert_eq!(t(0.0001), "0.0001");
        assert_eq!(t(0.00001), "1e-05");
    }

    #[test]
    fn mul256_matches_u128_on_small() {
        let a = U256([0x1234_5678_9abc_def0, 0xfedc_ba98_7654_3210, 7, 0]);
        let m: u128 = 0xffff_ffff_ffff_ffff_0000_0000_0000_0001;
        let d = mul256x128(&a, m, false);
        let u = mul256x128(&a, m, true);
        // ceil - floor is 1 exactly when the low 128 bits of the product are nonzero
        let diff = u.sub(&d);
        assert!(diff == U256([1, 0, 0, 0]) || diff == U256([0, 0, 0, 0]));
    }
}
