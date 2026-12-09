//! Zero-dependency **strict** [RFC 4648](https://www.rfc-editor.org/rfc/rfc4648)
//! base32 and base32hex codec.
//!
//! Encoding is the ordinary RFC 4648 scheme (uppercase alphabet, `=` padding).
//! Decoding is *canonical-form only*: for every byte string there is exactly
//! one string this crate accepts, and [`decode`] is a bijection onto that set.
//! Concretely, decoding rejects
//!
//! * characters outside the alphabet (lowercase included — RFC 4648 §6),
//! * a total length that is not a multiple of 8,
//! * `=` anywhere but a trailing run of the final block,
//! * a padding run whose length is not one of `{0, 1, 3, 4, 6}`, and
//! * **non-zero trailing bits** in the last data character.
//!
//! The last point is the point. The bits of a partial block do not fill a whole
//! number of base32 characters, so the final character has spare low bits; RFC
//! 4648 §3.5 requires them to be zero, but the two most common decoders do not
//! enforce it. `MY======` and `MZ======` both decode to the byte `0x66` under
//! CPython `base64.b32decode` *and* Go `encoding/base32` — the encoding is
//! **malleable**. This crate accepts only `MY======`. For TOTP/2FA secrets,
//! content addressing, and anything that signs or de-duplicates base32 text,
//! that single canonical form is the property you want.
//!
//! The crate is `#![no_std]` (only `alloc` is required), forbids
//! non-memory-safe code, and has zero external dependencies.
//!
//! # Example
//! ```
//! use base32::{encode, decode, decode_hex, DecodeError};
//! assert_eq!(encode(b"foobar"), "MZXW6YTBOI======");
//! assert_eq!(decode("MZXW6YTBOI======").unwrap(), b"foobar");
//! // malleable alias of "MY======" (byte 0x66): rejected.
//! assert_eq!(decode("MZ======"), Err(DecodeError::NonZeroTrailingBits));
//! assert_eq!(decode_hex("CPNMUOJ1E8======").unwrap(), b"foobar");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

const STD_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const HEX_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";

const fn rev_table(alpha: &[u8; 32]) -> [i8; 256] {
    let mut t = [-1i8; 256];
    let mut i = 0;
    while i < 32 {
        t[alpha[i] as usize] = i as i8;
        i += 1;
    }
    t
}

const STD_REV: [i8; 256] = rev_table(STD_ALPHABET);
const HEX_REV: [i8; 256] = rev_table(HEX_ALPHABET);

/// Why a string is not a canonical RFC 4648 base32 encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Total length is not a multiple of 8.
    BadLength,
    /// A character is outside the alphabet (lowercase counts as outside).
    BadChar,
    /// `=` appears before the final block, or inside the data of a block.
    MisplacedPadding,
    /// The final block's padding run has a length other than 0, 1, 3, 4 or 6.
    BadPadding,
    /// The last data character carries spare low bits that are not zero
    /// (RFC 4648 §3.5); the encoding is non-canonical / malleable.
    NonZeroTrailingBits,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let s = match self {
            DecodeError::BadLength => "length is not a multiple of 8",
            DecodeError::BadChar => "character outside the base32 alphabet",
            DecodeError::MisplacedPadding => "misplaced '=' padding",
            DecodeError::BadPadding => "invalid padding length",
            DecodeError::NonZeroTrailingBits => "non-zero trailing bits (non-canonical)",
        };
        f.write_str(s)
    }
}

impl core::error::Error for DecodeError {}

/// Encode bytes as RFC 4648 base32 (uppercase `A-Z2-7`, `=` padded).
pub fn encode(data: &[u8]) -> String {
    encode_with(STD_ALPHABET, data)
}

/// Encode bytes as RFC 4648 base32hex (`0-9A-V`, `=` padded).
pub fn encode_hex(data: &[u8]) -> String {
    encode_with(HEX_ALPHABET, data)
}

/// Strictly decode canonical RFC 4648 base32. See [`DecodeError`].
pub fn decode(s: &str) -> Result<Vec<u8>, DecodeError> {
    decode_with(&STD_REV, s)
}

/// Strictly decode canonical RFC 4648 base32hex. See [`DecodeError`].
pub fn decode_hex(s: &str) -> Result<Vec<u8>, DecodeError> {
    decode_with(&HEX_REV, s)
}

/// `true` iff `s` is the one canonical base32 encoding of some byte string.
pub fn is_canonical(s: &str) -> bool {
    decode(s).is_ok()
}

/// `true` iff `s` is the one canonical base32hex encoding of some byte string.
pub fn is_canonical_hex(s: &str) -> bool {
    decode_hex(s).is_ok()
}

fn encode_with(alpha: &[u8; 32], data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(5) * 8);
    for chunk in data.chunks(5) {
        let n = chunk.len();
        let mut buf = [0u8; 5];
        buf[..n].copy_from_slice(chunk);
        let b = ((buf[0] as u64) << 32)
            | ((buf[1] as u64) << 24)
            | ((buf[2] as u64) << 16)
            | ((buf[3] as u64) << 8)
            | (buf[4] as u64);
        let out_chars = match n {
            1 => 2,
            2 => 4,
            3 => 5,
            4 => 7,
            _ => 8,
        };
        for i in 0..out_chars {
            let shift = 35 - 5 * i;
            let idx = ((b >> shift) & 0x1f) as usize;
            out.push(alpha[idx] as char);
        }
        for _ in out_chars..8 {
            out.push('=');
        }
    }
    out
}

fn decode_with(rev: &[i8; 256], s: &str) -> Result<Vec<u8>, DecodeError> {
    let bytes = s.as_bytes();
    if bytes.len() % 8 != 0 {
        return Err(DecodeError::BadLength);
    }
    let nblocks = bytes.len() / 8;
    let mut out = Vec::with_capacity(nblocks * 5);
    for blk in 0..nblocks {
        let block = &bytes[blk * 8..blk * 8 + 8];
        let mut pad = 0usize;
        while pad < 8 && block[7 - pad] == b'=' {
            pad += 1;
        }
        let is_last = blk == nblocks - 1;
        if !is_last && pad != 0 {
            return Err(DecodeError::MisplacedPadding);
        }
        let nbytes = match pad {
            0 => 5,
            1 => 4,
            3 => 3,
            4 => 2,
            6 => 1,
            _ => return Err(DecodeError::BadPadding),
        };
        let dchars = 8 - pad;
        let mut acc: u64 = 0;
        for &c in &block[..dchars] {
            if c == b'=' {
                return Err(DecodeError::MisplacedPadding);
            }
            let v = rev[c as usize];
            if v < 0 {
                return Err(DecodeError::BadChar);
            }
            acc = (acc << 5) | (v as u64);
        }
        let trailing = dchars * 5 - nbytes * 8;
        if trailing > 0 {
            let mask = (1u64 << trailing) - 1;
            if acc & mask != 0 {
                return Err(DecodeError::NonZeroTrailingBits);
            }
            acc >>= trailing;
        }
        for k in 0..nbytes {
            let shift = (nbytes - 1 - k) * 8;
            out.push(((acc >> shift) & 0xff) as u8);
        }
    }
    Ok(out)
}
