//! Zero-dependency [RFC 3492](https://www.rfc-editor.org/rfc/rfc3492) **Punycode**
//! (Bootstring) transcoding — the ASCII-compatible encoding used by
//! Internationalized Domain Names (the `xn--` form).
//!
//! [`encode`] maps a Unicode string to its Punycode form and [`decode`] reverses
//! it, so a round trip is the identity. This is the *transcoding* layer that
//! `punycode.js` and CPython's `str.encode("punycode")` provide; it does not do
//! the UTS-46 case-folding and validation of full IDNA (that is a separate
//! concern). RFC 3492's optional uppercase/lowercase *case-flag* feature is not
//! used — like every mainstream implementation (CPython IDNA, punycode.js, Go
//! `x/net/idna`), encoding emits lowercase extended digits and the literal part
//! is preserved verbatim.
//!
//! The crate is `#![no_std]` (only `alloc` is required), forbids
//! non-memory-safe code, and has zero external dependencies. All arithmetic is
//! overflow-checked, so hostile input yields [`PunyError::Overflow`] rather than
//! a wrong answer.
//!
//! # Example
//! ```
//! use punycode::{encode, decode};
//! assert_eq!(encode("bücher").unwrap(), "bcher-kva");
//! assert_eq!(decode("bcher-kva").unwrap(), "bücher");
//! // RFC 3492 section 7.1 (Chinese "why can't they speak Chinese?")
//! assert_eq!(decode("ihqwcrb4cv8a8dqg056pqjye").unwrap(), "他们为什么不说中文");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

const BASE: u32 = 36;
const TMIN: u32 = 1;
const TMAX: u32 = 26;
const SKEW: u32 = 38;
const DAMP: u32 = 700;
const INITIAL_BIAS: u32 = 72;
const INITIAL_N: u32 = 0x80;

/// A reason Punycode [`encode`] or [`decode`] failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PunyError {
    /// Overflow of the 32-bit Bootstring state (malformed or hostile input).
    Overflow,
    /// A truncated extended sequence or a character that is not a base-36 digit.
    BadInput,
    /// A code point >= U+0080 appears in the literal (basic) section on decode.
    NonBasicInBasic,
    /// A decoded value is a surrogate or beyond U+10FFFF.
    InvalidCodePoint,
}

impl core::fmt::Display for PunyError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            PunyError::Overflow => "punycode arithmetic overflow",
            PunyError::BadInput => "invalid punycode input",
            PunyError::NonBasicInBasic => "non-ASCII code point in the basic section",
            PunyError::InvalidCodePoint => "decoded value is not a Unicode scalar",
        })
    }
}

impl core::error::Error for PunyError {}

fn adapt(mut delta: u32, numpoints: u32, firsttime: bool) -> u32 {
    delta = if firsttime { delta / DAMP } else { delta / 2 };
    delta += delta / numpoints;
    let mut k = 0;
    while delta > ((BASE - TMIN) * TMAX) / 2 {
        delta /= BASE - TMIN;
        k += BASE;
    }
    k + (BASE - TMIN + 1) * delta / (delta + SKEW)
}

fn threshold(k: u32, bias: u32) -> u32 {
    if k <= bias {
        TMIN
    } else if k >= bias + TMAX {
        TMAX
    } else {
        k - bias
    }
}

fn digit_char(d: u32) -> char {
    // 0..=25 -> 'a'..='z', 26..=35 -> '0'..='9'
    if d < 26 {
        (b'a' + d as u8) as char
    } else {
        (b'0' + (d - 26) as u8) as char
    }
}

fn digit_value(c: char) -> Option<u32> {
    match c {
        'a'..='z' => Some(c as u32 - 'a' as u32),
        'A'..='Z' => Some(c as u32 - 'A' as u32),
        '0'..='9' => Some(c as u32 - '0' as u32 + 26),
        _ => None,
    }
}

/// Encode a Unicode string as Punycode (no `xn--` prefix). Pure ASCII input
/// comes back unchanged except for a trailing `-` delimiter.
pub fn encode(input: &str) -> Result<String, PunyError> {
    let codepoints: Vec<u32> = input.chars().map(|c| c as u32).collect();
    let mut output = String::new();

    let mut b = 0u32;
    for &c in &codepoints {
        if c < INITIAL_N {
            output.push(c as u8 as char);
            b += 1;
        }
    }
    let mut h = b;
    if b > 0 {
        output.push('-');
    }

    let input_len = codepoints.len() as u32;
    let mut n = INITIAL_N;
    let mut delta = 0u32;
    let mut bias = INITIAL_BIAS;

    while h < input_len {
        let mut m = u32::MAX;
        for &c in &codepoints {
            if c >= n && c < m {
                m = c;
            }
        }
        delta = delta
            .checked_add((m - n).checked_mul(h + 1).ok_or(PunyError::Overflow)?)
            .ok_or(PunyError::Overflow)?;
        n = m;
        for &c in &codepoints {
            if c < n {
                delta = delta.checked_add(1).ok_or(PunyError::Overflow)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = threshold(k, bias);
                    if q < t {
                        break;
                    }
                    output.push(digit_char(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                output.push(digit_char(q));
                bias = adapt(delta, h + 1, h == b);
                delta = 0;
                h += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Ok(output)
}

/// Decode Punycode (no `xn--` prefix) back to a Unicode string.
pub fn decode(input: &str) -> Result<String, PunyError> {
    let chars: Vec<char> = input.chars().collect();
    let last_delim = chars.iter().rposition(|&c| c == '-');
    let (basic, mut pos) = match last_delim {
        Some(idx) => (&chars[..idx], idx + 1),
        None => (&chars[..0], 0usize),
    };

    let mut output: Vec<u32> = Vec::with_capacity(chars.len());
    for &c in basic {
        if (c as u32) >= INITIAL_N {
            return Err(PunyError::NonBasicInBasic);
        }
        output.push(c as u32);
    }

    let mut n = INITIAL_N;
    let mut i = 0u32;
    let mut bias = INITIAL_BIAS;

    while pos < chars.len() {
        let oldi = i;
        let mut w = 1u32;
        let mut k = BASE;
        loop {
            if pos >= chars.len() {
                return Err(PunyError::BadInput);
            }
            let digit = digit_value(chars[pos]).ok_or(PunyError::BadInput)?;
            pos += 1;
            i = i
                .checked_add(digit.checked_mul(w).ok_or(PunyError::Overflow)?)
                .ok_or(PunyError::Overflow)?;
            let t = threshold(k, bias);
            if digit < t {
                break;
            }
            w = w.checked_mul(BASE - t).ok_or(PunyError::Overflow)?;
            k += BASE;
        }
        let out_len = output.len() as u32 + 1;
        bias = adapt(i - oldi, out_len, oldi == 0);
        n = n.checked_add(i / out_len).ok_or(PunyError::Overflow)?;
        i %= out_len;
        if n > 0x10FFFF || (0xD800..=0xDFFF).contains(&n) {
            return Err(PunyError::InvalidCodePoint);
        }
        output.insert(i as usize, n);
        i += 1;
    }

    let mut s = String::with_capacity(output.len());
    for cp in output {
        s.push(char::from_u32(cp).ok_or(PunyError::InvalidCodePoint)?);
    }
    Ok(s)
}
