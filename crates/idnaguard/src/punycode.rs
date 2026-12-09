//! Punycode (RFC 3492), with overflow checks on every step.
//!
//! `decode` follows the RFC's sample decoder exactly: the basic code points
//! are the ones before the *last* `-`, and when there is no `-` (or it is
//! the first character) every character is an extended digit. So `"-"` and
//! `"0"` are errors, while `""` decodes to the empty string.

use alloc::string::String;
use alloc::vec::Vec;

const BASE: u32 = 36;
const TMIN: u32 = 1;
const TMAX: u32 = 26;
const SKEW: u32 = 38;
const DAMP: u32 = 700;
const INITIAL_BIAS: u32 = 72;
const INITIAL_N: u32 = 128;

/// Why a Punycode conversion failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PunycodeError {
    /// A character that is not a Punycode digit, or a non-ASCII basic code point.
    BadInput,
    /// The input ends in the middle of a variable-length integer.
    Truncated,
    /// An intermediate value does not fit in 32 bits.
    Overflow,
    /// A decoded value is not a Unicode scalar value (a surrogate or above U+10FFFF).
    NotScalar,
}

impl core::fmt::Display for PunycodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            PunycodeError::BadInput => "invalid Punycode digit",
            PunycodeError::Truncated => "truncated Punycode",
            PunycodeError::Overflow => "Punycode overflow",
            PunycodeError::NotScalar => "Punycode decodes to a non-scalar value",
        })
    }
}

#[inline]
fn adapt(mut delta: u32, numpoints: u32, first: bool) -> u32 {
    delta = if first { delta / DAMP } else { delta / 2 };
    delta += delta / numpoints;
    let mut k = 0;
    while delta > ((BASE - TMIN) * TMAX) / 2 {
        delta /= BASE - TMIN;
        k += BASE;
    }
    k + (BASE - TMIN + 1) * delta / (delta + SKEW)
}

#[inline]
fn digit_value(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32 + 26),
        b'A'..=b'Z' => Some((b - b'A') as u32),
        b'a'..=b'z' => Some((b - b'a') as u32),
        _ => None,
    }
}

#[inline]
fn digit_char(d: u32) -> char {
    // 0..25 -> a..z, 26..35 -> 0..9 (lowercase output, RFC 3492 section 5)
    if d < 26 {
        (b'a' + d as u8) as char
    } else {
        (b'0' + (d - 26) as u8) as char
    }
}

/// Decodes Punycode `input` (without the `xn--` prefix) into code points.
pub fn decode_to_vec(input: &str, out: &mut Vec<char>) -> Result<(), PunycodeError> {
    if !input.is_ascii() {
        return Err(PunycodeError::BadInput);
    }
    decode_core(input.len(), |i| input.as_bytes()[i], out)
}

/// Decodes Punycode given as code points (without the `xn--` prefix).
pub fn decode_chars(input: &[char], out: &mut Vec<char>) -> Result<(), PunycodeError> {
    if input.iter().any(|c| !c.is_ascii()) {
        return Err(PunycodeError::BadInput);
    }
    decode_core(input.len(), |i| input[i] as u8, out)
}

fn decode_core(
    len: usize,
    at: impl Fn(usize) -> u8,
    out: &mut Vec<char>,
) -> Result<(), PunycodeError> {
    let b = (0..len).rev().find(|&i| at(i) == b'-').unwrap_or(0);
    let start = out.len();
    for i in 0..b {
        out.push(at(i) as char);
    }
    let mut n = INITIAL_N;
    let mut i: u32 = 0;
    let mut bias = INITIAL_BIAS;
    let mut pos = if b > 0 { b + 1 } else { 0 };
    while pos < len {
        let oldi = i;
        let mut w: u32 = 1;
        let mut k = BASE;
        loop {
            if pos >= len {
                return Err(PunycodeError::Truncated);
            }
            let digit = digit_value(at(pos)).ok_or(PunycodeError::BadInput)?;
            pos += 1;
            i = digit
                .checked_mul(w)
                .and_then(|x| i.checked_add(x))
                .ok_or(PunycodeError::Overflow)?;
            let t = if k <= bias {
                TMIN
            } else if k >= bias + TMAX {
                TMAX
            } else {
                k - bias
            };
            if digit < t {
                break;
            }
            w = w.checked_mul(BASE - t).ok_or(PunycodeError::Overflow)?;
            k += BASE;
        }
        let count = (out.len() - start) as u32 + 1;
        bias = adapt(i - oldi, count, oldi == 0);
        n = n.checked_add(i / count).ok_or(PunycodeError::Overflow)?;
        i %= count;
        let c = char::from_u32(n).ok_or(PunycodeError::NotScalar)?;
        out.insert(start + i as usize, c);
        i += 1;
    }
    Ok(())
}

/// Decodes Punycode `input` (without the `xn--` prefix).
pub fn decode(input: &str) -> Result<String, PunycodeError> {
    let mut v = Vec::with_capacity(input.len());
    decode_to_vec(input, &mut v)?;
    Ok(v.into_iter().collect())
}

/// Encodes `input` as Punycode (without the `xn--` prefix), appending to `out`.
pub fn encode_into<I>(input: I, out: &mut String) -> Result<(), PunycodeError>
where
    I: Iterator<Item = char> + Clone,
{
    let mut input_len: u32 = 0;
    let mut basic: u32 = 0;
    for c in input.clone() {
        input_len = input_len.checked_add(1).ok_or(PunycodeError::Overflow)?;
        if c.is_ascii() {
            out.push(c);
            basic += 1;
        }
    }
    let mut h = basic;
    if basic > 0 {
        out.push('-');
    }
    let mut n = INITIAL_N;
    let mut delta: u32 = 0;
    let mut bias = INITIAL_BIAS;
    while h < input_len {
        let m = input
            .clone()
            .map(|c| c as u32)
            .filter(|&c| c >= n)
            .min()
            .unwrap_or(n);
        delta = (m - n)
            .checked_mul(h + 1)
            .and_then(|x| delta.checked_add(x))
            .ok_or(PunycodeError::Overflow)?;
        n = m;
        for c in input.clone() {
            let c = c as u32;
            if c < n {
                delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        TMIN
                    } else if k >= bias + TMAX {
                        TMAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out.push(digit_char(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(digit_char(q));
                bias = adapt(delta, h + 1, h == basic);
                delta = 0;
                h += 1;
            }
        }
        delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
        n = n.checked_add(1).ok_or(PunycodeError::Overflow)?;
    }
    Ok(())
}

/// Encodes code points as Punycode (without the `xn--` prefix), appending to `out`.
pub fn encode_slice(input: &[char], out: &mut String) -> Result<(), PunycodeError> {
    let input_len = u32::try_from(input.len()).map_err(|_| PunycodeError::Overflow)?;
    let mut basic: u32 = 0;
    for &c in input {
        if c.is_ascii() {
            out.push(c);
            basic += 1;
        }
    }
    let mut h = basic;
    if basic > 0 {
        out.push('-');
    }
    // the distinct non-basic code points, ascending: the values of `m`
    // (on the stack for labels of up to 64 code points, as DNS labels are)
    let mut stack = [0u32; 64];
    let mut heap: Vec<u32>;
    let todo: &mut [u32] = if input.len() <= stack.len() {
        let mut k = 0;
        for &c in input {
            if c as u32 >= INITIAL_N {
                stack[k] = c as u32;
                k += 1;
            }
        }
        &mut stack[..k]
    } else {
        heap = input
            .iter()
            .map(|&c| c as u32)
            .filter(|&c| c >= INITIAL_N)
            .collect();
        &mut heap
    };
    todo.sort_unstable();
    let mut n = INITIAL_N;
    let mut delta: u32 = 0;
    let mut bias = INITIAL_BIAS;
    let mut prev = u32::MAX;
    for &mut m in todo {
        if m == prev {
            continue;
        }
        prev = m;
        delta = (m - n)
            .checked_mul(h + 1)
            .and_then(|x| delta.checked_add(x))
            .ok_or(PunycodeError::Overflow)?;
        n = m;
        for &c in input {
            let c = c as u32;
            if c < n {
                delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
            } else if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        TMIN
                    } else if k >= bias + TMAX {
                        TMAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out.push(digit_char(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(digit_char(q));
                bias = adapt(delta, h + 1, h == basic);
                delta = 0;
                h += 1;
            }
        }
        delta = delta.checked_add(1).ok_or(PunycodeError::Overflow)?;
        n = n.checked_add(1).ok_or(PunycodeError::Overflow)?;
    }
    debug_assert_eq!(h, input_len);
    Ok(())
}

/// Encodes `input` as Punycode (without the `xn--` prefix).
pub fn encode(input: &str) -> Result<String, PunycodeError> {
    let mut s = String::with_capacity(input.len() + 8);
    encode_into(input.chars(), &mut s)?;
    Ok(s)
}
