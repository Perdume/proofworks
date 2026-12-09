//! Zero-dependency CBOR ([RFC 8949](https://www.rfc-editor.org/rfc/rfc8949))
//! decoder and **Core Deterministic** encoder.
//!
//! CBOR is the compact binary data format behind COSE, WebAuthn / FIDO2, CoAP,
//! and many embedded and IoT protocols. This crate decodes a CBOR item into a
//! [`Value`] tree and re-encodes any value in the **deterministic** form of
//! RFC 8949 §4.2.1: the shortest integer and floating-point encodings, definite
//! lengths, and map keys sorted in bytewise lexicographic order of their
//! encodings. Encoding is therefore canonical — equal values always produce
//! identical bytes, which is what signature schemes such as COSE rely on.
//!
//! The crate is `#![no_std]` (only `alloc` is required), forbids
//! non-memory-safe code, and has zero external dependencies. Every build checks
//! the official RFC 8949 Appendix A test vectors: each vector decodes, and
//! re-encoding reproduces the preferred bytes exactly (non-preferred inputs
//! canonicalize to their deterministic form).
//!
//! # Example
//! ```
//! use cbor::{decode, encode, Value};
//!
//! // 1.0 decodes from a half-float and re-encodes to the shortest float (half).
//! let v = decode(&[0xf9, 0x3c, 0x00]).unwrap();
//! assert_eq!(v, Value::Float(1.0));
//! assert_eq!(encode(&v), vec![0xf9, 0x3c, 0x00]);
//!
//! // Map keys are emitted in deterministic (bytewise) order.
//! let m = Value::Map(vec![
//!     (Value::text("b"), Value::Unsigned(2)),
//!     (Value::text("a"), Value::Unsigned(1)),
//! ]);
//! assert_eq!(encode(&m), vec![0xa2, 0x61, b'a', 0x01, 0x61, b'b', 0x02]);
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

/// A decoded CBOR data item (RFC 8949 §3).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Major type 0: an unsigned integer in `0..=2^64-1`.
    Unsigned(u64),
    /// Major type 1: a negative integer. Stores `n` where the value is
    /// `-1 - n`, so `n` in `0..=2^64-1` represents `-1 ..= -2^64`.
    Negative(u64),
    /// Major type 2: a byte string.
    ByteString(Vec<u8>),
    /// Major type 3: a UTF-8 text string.
    TextString(String),
    /// Major type 4: an array.
    Array(Vec<Value>),
    /// Major type 5: a map, in decoded / insertion order.
    Map(Vec<(Value, Value)>),
    /// Major type 6: a tagged value.
    Tag(u64, Box<Value>),
    /// Major type 7: a simple value other than `false`/`true`/`null`/`undefined`.
    Simple(u8),
    /// Major type 7: a boolean (simple 20 / 21).
    Bool(bool),
    /// Major type 7: null (simple 22).
    Null,
    /// Major type 7: undefined (simple 23).
    Undefined,
    /// Major type 7: a floating-point value (half/single/double all decode here).
    Float(f64),
}

impl Value {
    /// Convenience constructor for a text string.
    pub fn text(s: &str) -> Value {
        Value::TextString(String::from(s))
    }

    /// Convenience constructor for a byte string.
    pub fn bytes(b: &[u8]) -> Value {
        Value::ByteString(b.to_vec())
    }
}

/// A reason a byte string was not well-formed CBOR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Input ended in the middle of an item.
    Eof,
    /// An additional-information value of 28, 29 or 30 (reserved).
    ReservedAdditional,
    /// A break (`0xff`) appeared outside an indefinite-length item.
    UnexpectedBreak,
    /// An indefinite-length string chunk had the wrong major type.
    BadChunk,
    /// A text string (or chunk) was not valid UTF-8.
    InvalidUtf8,
    /// Bytes remained after a complete top-level item.
    TrailingData,
    /// Nesting exceeded the depth limit.
    TooDeep,
}

const MAX_DEPTH: u32 = 256;

// ---------------------------------------------------------------------------
// Decoding (RFC 8949 §3)
// ---------------------------------------------------------------------------

struct Dec<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Dec<'a> {
    fn byte(&mut self) -> Result<u8, Error> {
        let c = *self.b.get(self.i).ok_or(Error::Eof)?;
        self.i += 1;
        Ok(c)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.i.checked_add(n).ok_or(Error::Eof)?;
        if end > self.b.len() {
            return Err(Error::Eof);
        }
        let s = &self.b[self.i..end];
        self.i = end;
        Ok(s)
    }

    /// Read the argument for a given additional-information value (0..=27).
    /// Returns `None` for ai == 31 (indefinite / break marker).
    fn argument(&mut self, ai: u8) -> Result<Option<u64>, Error> {
        match ai {
            0..=23 => Ok(Some(ai as u64)),
            24 => Ok(Some(self.byte()? as u64)),
            25 => {
                let s = self.take(2)?;
                Ok(Some(u16::from_be_bytes([s[0], s[1]]) as u64))
            }
            26 => {
                let s = self.take(4)?;
                Ok(Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as u64))
            }
            27 => {
                let s = self.take(8)?;
                let mut v = [0u8; 8];
                v.copy_from_slice(s);
                Ok(Some(u64::from_be_bytes(v)))
            }
            31 => Ok(None),
            _ => Err(Error::ReservedAdditional),
        }
    }

    fn item(&mut self, depth: u32) -> Result<Value, Error> {
        if depth > MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        let ib = self.byte()?;
        let major = ib >> 5;
        let ai = ib & 0x1f;
        match major {
            0 => Ok(Value::Unsigned(self.argument(ai)?.ok_or(Error::ReservedAdditional)?)),
            1 => Ok(Value::Negative(self.argument(ai)?.ok_or(Error::ReservedAdditional)?)),
            2 => Ok(Value::ByteString(self.string_bytes(2, ai)?)),
            3 => {
                let bytes = self.string_bytes(3, ai)?;
                match String::from_utf8(bytes) {
                    Ok(s) => Ok(Value::TextString(s)),
                    Err(_) => Err(Error::InvalidUtf8),
                }
            }
            4 => self.array(ai, depth),
            5 => self.map(ai, depth),
            6 => {
                let tag = self.argument(ai)?.ok_or(Error::ReservedAdditional)?;
                let inner = self.item(depth + 1)?;
                Ok(Value::Tag(tag, Box::new(inner)))
            }
            7 => self.simple_or_float(ai),
            _ => unreachable!(),
        }
    }

    /// Byte/text string body for the given outer major type (2 or 3): definite
    /// (one run) or indefinite (concatenated definite chunks of the same major
    /// type until a break).
    fn string_bytes(&mut self, major: u8, ai: u8) -> Result<Vec<u8>, Error> {
        match self.argument(ai)? {
            Some(len) => Ok(self.take(len as usize)?.to_vec()),
            None => {
                let mut out = Vec::new();
                loop {
                    let ib = self.byte()?;
                    if ib == 0xff {
                        return Ok(out);
                    }
                    // Each chunk must be a definite-length string of the same
                    // major type; nested indefinite chunks are not permitted.
                    if ib >> 5 != major {
                        return Err(Error::BadChunk);
                    }
                    let len = self.argument(ib & 0x1f)?.ok_or(Error::BadChunk)?;
                    out.extend_from_slice(self.take(len as usize)?);
                }
            }
        }
    }

    fn array(&mut self, ai: u8, depth: u32) -> Result<Value, Error> {
        match self.argument(ai)? {
            Some(n) => {
                let mut v = Vec::new();
                for _ in 0..n {
                    v.push(self.item(depth + 1)?);
                }
                Ok(Value::Array(v))
            }
            None => {
                let mut v = Vec::new();
                loop {
                    if *self.b.get(self.i).ok_or(Error::Eof)? == 0xff {
                        self.i += 1;
                        return Ok(Value::Array(v));
                    }
                    v.push(self.item(depth + 1)?);
                }
            }
        }
    }

    fn map(&mut self, ai: u8, depth: u32) -> Result<Value, Error> {
        match self.argument(ai)? {
            Some(n) => {
                let mut v = Vec::new();
                for _ in 0..n {
                    let k = self.item(depth + 1)?;
                    let val = self.item(depth + 1)?;
                    v.push((k, val));
                }
                Ok(Value::Map(v))
            }
            None => {
                let mut v = Vec::new();
                loop {
                    if *self.b.get(self.i).ok_or(Error::Eof)? == 0xff {
                        self.i += 1;
                        return Ok(Value::Map(v));
                    }
                    let k = self.item(depth + 1)?;
                    let val = self.item(depth + 1)?;
                    v.push((k, val));
                }
            }
        }
    }

    fn simple_or_float(&mut self, ai: u8) -> Result<Value, Error> {
        match ai {
            0..=19 => Ok(Value::Simple(ai)),
            20 => Ok(Value::Bool(false)),
            21 => Ok(Value::Bool(true)),
            22 => Ok(Value::Null),
            23 => Ok(Value::Undefined),
            24 => Ok(Value::Simple(self.byte()?)),
            25 => {
                let s = self.take(2)?;
                Ok(Value::Float(half_to_f64(u16::from_be_bytes([s[0], s[1]]))))
            }
            26 => {
                let s = self.take(4)?;
                Ok(Value::Float(f32::from_bits(u32::from_be_bytes([s[0], s[1], s[2], s[3]])) as f64))
            }
            27 => {
                let s = self.take(8)?;
                let mut v = [0u8; 8];
                v.copy_from_slice(s);
                Ok(Value::Float(f64::from_bits(u64::from_be_bytes(v))))
            }
            31 => Err(Error::UnexpectedBreak),
            _ => Err(Error::ReservedAdditional),
        }
    }
}

/// Decode a single CBOR item, requiring that it consumes all of `input`.
pub fn decode(input: &[u8]) -> Result<Value, Error> {
    let mut d = Dec { b: input, i: 0 };
    let v = d.item(0)?;
    if d.i != input.len() {
        return Err(Error::TrailingData);
    }
    Ok(v)
}

/// Decode one CBOR item from the front of `input`, returning the value and the
/// number of bytes consumed. Useful for CBOR sequences (RFC 8742).
pub fn decode_prefix(input: &[u8]) -> Result<(Value, usize), Error> {
    let mut d = Dec { b: input, i: 0 };
    let v = d.item(0)?;
    Ok((v, d.i))
}

// ---------------------------------------------------------------------------
// Core Deterministic encoding (RFC 8949 §4.2.1)
// ---------------------------------------------------------------------------

/// Encode a value in RFC 8949 Core Deterministic form.
pub fn encode(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    enc(v, &mut out);
    out
}

fn enc(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Unsigned(n) => enc_head(0, *n, out),
        Value::Negative(n) => enc_head(1, *n, out),
        Value::ByteString(b) => {
            enc_head(2, b.len() as u64, out);
            out.extend_from_slice(b);
        }
        Value::TextString(s) => {
            enc_head(3, s.len() as u64, out);
            out.extend_from_slice(s.as_bytes());
        }
        Value::Array(a) => {
            enc_head(4, a.len() as u64, out);
            for item in a {
                enc(item, out);
            }
        }
        Value::Map(m) => {
            enc_head(5, m.len() as u64, out);
            // Deterministic order: sort by the bytewise encoding of each key.
            let mut encoded: Vec<(Vec<u8>, Vec<u8>)> = Vec::with_capacity(m.len());
            for (k, val) in m {
                let mut kb = Vec::new();
                enc(k, &mut kb);
                let mut vb = Vec::new();
                enc(val, &mut vb);
                encoded.push((kb, vb));
            }
            encoded.sort_by(|a, b| a.0.cmp(&b.0));
            for (kb, vb) in encoded {
                out.extend_from_slice(&kb);
                out.extend_from_slice(&vb);
            }
        }
        Value::Tag(t, inner) => {
            enc_head(6, *t, out);
            enc(inner, out);
        }
        Value::Simple(n) => {
            if *n <= 23 {
                out.push(0xe0 | *n);
            } else {
                out.push(0xf8);
                out.push(*n);
            }
        }
        Value::Bool(false) => out.push(0xf4),
        Value::Bool(true) => out.push(0xf5),
        Value::Null => out.push(0xf6),
        Value::Undefined => out.push(0xf7),
        Value::Float(x) => enc_float(*x, out),
    }
}

/// Encode an initial byte plus the minimal-width argument (§4.2.1).
fn enc_head(major: u8, arg: u64, out: &mut Vec<u8>) {
    let m = major << 5;
    if arg < 24 {
        out.push(m | arg as u8);
    } else if arg <= 0xff {
        out.push(m | 24);
        out.push(arg as u8);
    } else if arg <= 0xffff {
        out.push(m | 25);
        out.extend_from_slice(&(arg as u16).to_be_bytes());
    } else if arg <= 0xffff_ffff {
        out.push(m | 26);
        out.extend_from_slice(&(arg as u32).to_be_bytes());
    } else {
        out.push(m | 27);
        out.extend_from_slice(&arg.to_be_bytes());
    }
}

/// Encode a float as the shortest of half/single/double that preserves its
/// exact value (§4.2.1), with NaN emitted as the canonical half `0xf9 7e00`.
fn enc_float(x: f64, out: &mut Vec<u8>) {
    if x.is_nan() {
        out.extend_from_slice(&[0xf9, 0x7e, 0x00]);
        return;
    }
    if let Some(h) = f64_to_f16_exact(x) {
        out.push(0xf9);
        out.extend_from_slice(&h.to_be_bytes());
        return;
    }
    let f = x as f32;
    if (f as f64).to_bits() == x.to_bits() {
        out.push(0xfa);
        out.extend_from_slice(&f.to_bits().to_be_bytes());
        return;
    }
    out.push(0xfb);
    out.extend_from_slice(&x.to_bits().to_be_bytes());
}

// ---------------------------------------------------------------------------
// Half-precision (float16) helpers
// ---------------------------------------------------------------------------

/// `2.0_f64.powi(k)` computed exactly from the IEEE-754 bit pattern, so the
/// crate stays `no_std` (the `powi` method lives in `std`). Exact for the half
/// -> double exponent range we use (`-24 ..= 15`).
fn pow2(k: i32) -> f64 {
    f64::from_bits(((1023 + k) as u64) << 52)
}

fn half_to_f64(h: u16) -> f64 {
    let sign = (h >> 15) & 1;
    let exp = (h >> 10) & 0x1f;
    let mant = h & 0x3ff;
    let signf = if sign == 1 { -1.0f64 } else { 1.0f64 };
    if exp == 0 {
        // zero or subnormal: value = mant * 2^-24
        signf * (mant as f64) * pow2(-24)
    } else if exp == 0x1f {
        if mant == 0 {
            signf * f64::INFINITY
        } else {
            f64::NAN
        }
    } else {
        // normal: (1 + mant/1024) * 2^(exp-15)
        let m = 1.0f64 + (mant as f64) / 1024.0;
        signf * m * pow2(exp as i32 - 15)
    }
}

/// Return the half-precision bits of `x` iff `x` is exactly representable as a
/// half-float. NaN is handled by the caller.
fn f64_to_f16_exact(x: f64) -> Option<u16> {
    let bits = x.to_bits();
    let sign = ((bits >> 63) & 1) as u16;
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let mant = bits & 0x000f_ffff_ffff_ffff;
    if exp == 0 {
        // f64 zero (mant 0) or subnormal; only ±0 is representable in f16.
        if mant == 0 {
            return Some(sign << 15);
        }
        return None;
    }
    if exp == 0x7ff {
        // Infinity (mant 0); NaN is handled before this is called.
        if mant == 0 {
            return Some((sign << 15) | 0x7c00);
        }
        return None;
    }
    let e = exp - 1023; // unbiased
    if e > 15 {
        return None; // magnitude too large for a finite half
    }
    if e >= -14 {
        // Normal half: need the low 42 mantissa bits to be zero (fits 10 bits).
        if mant & ((1u64 << 42) - 1) != 0 {
            return None;
        }
        let m10 = (mant >> 42) as u16;
        let exp16 = (e + 15) as u16;
        return Some((sign << 15) | (exp16 << 10) | m10);
    }
    // Subnormal half: smallest magnitude is 2^-24.
    if e < -24 {
        return None;
    }
    let sig = (1u64 << 52) | mant; // significand, value = sig * 2^(e-52)
    let rs = (52 - (e + 24)) as u32; // value = (sig >> rs) * 2^-24, exact iff no low bits
    if rs >= 64 {
        return None;
    }
    if sig & ((1u64 << rs) - 1) != 0 {
        return None;
    }
    let m = sig >> rs;
    if m == 0 || m > 0x3ff {
        return None;
    }
    Some((sign << 15) | (m as u16))
}

// ---------------------------------------------------------------------------
// Diagnostic notation (RFC 8949 §8) — for the decoded value
// ---------------------------------------------------------------------------

/// Render a value in CBOR Extended Diagnostic Notation (the decoded-value form:
/// indefinite-length inputs are shown as the value they decode to).
pub fn diagnostic(v: &Value) -> String {
    let mut s = String::new();
    diag(v, &mut s);
    s
}

fn diag(v: &Value, out: &mut String) {
    match v {
        Value::Unsigned(n) => {
            let _ = write!(out, "{n}");
        }
        Value::Negative(n) => {
            // value = -1 - n; render without overflow for n == u64::MAX.
            out.push('-');
            let _ = write!(out, "{}", (*n as u128) + 1);
        }
        Value::ByteString(b) => {
            out.push_str("h'");
            for byte in b {
                let _ = write!(out, "{byte:02x}");
            }
            out.push('\'');
        }
        Value::TextString(s) => {
            out.push('"');
            for ch in s.chars() {
                match ch {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    _ => out.push(ch),
                }
            }
            out.push('"');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, item) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                diag(item, out);
            }
            out.push(']');
        }
        Value::Map(m) => {
            out.push('{');
            for (i, (k, val)) in m.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                diag(k, out);
                out.push_str(": ");
                diag(val, out);
            }
            out.push('}');
        }
        Value::Tag(t, inner) => {
            let _ = write!(out, "{t}(");
            diag(inner, out);
            out.push(')');
        }
        Value::Simple(n) => {
            let _ = write!(out, "simple({n})");
        }
        Value::Bool(false) => out.push_str("false"),
        Value::Bool(true) => out.push_str("true"),
        Value::Null => out.push_str("null"),
        Value::Undefined => out.push_str("undefined"),
        Value::Float(x) => {
            if x.is_nan() {
                out.push_str("NaN");
            } else if x.is_infinite() {
                out.push_str(if *x < 0.0 { "-Infinity" } else { "Infinity" });
            } else {
                let _ = write!(out, "{x}");
            }
        }
    }
}
