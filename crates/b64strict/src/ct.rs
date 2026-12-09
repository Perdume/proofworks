//! Constant-time encoding and decoding, for secrets (private keys, shared secrets, session
//! keys) that should not leak through which cache lines a lookup table touched or through
//! branches.
//!
//! The symbol maps below use only arithmetic, comparisons turned into masks, and bitwise
//! selection: no table indexed by data and no branch on data. The loops run over the length,
//! which is public, and the position of trailing `=`, which the decoded length reveals anyway.
//! An invalid input is reported through the ordinary (variable-time) checker, so only valid
//! inputs get the constant-time guarantee; for those the result equals the table decoder's,
//! which `tests/ct.rs` checks on every symbol and on random inputs. "Constant time" here is a
//! property of the source; the crate does not inspect the machine code a compiler emits.

use crate::codec::{Alphabet, Codec, DecodeError, EncodeError, Padding};

/// `0xFFFF` if `a < b` else 0, for `a, b < 0x8000`.
#[inline(always)]
fn lt(a: u16, b: u16) -> u16 {
    0u16.wrapping_sub(a.wrapping_sub(b) >> 15)
}

/// `0xFFFF` if `a == b` else 0, for `a, b < 0x8000`.
#[inline(always)]
fn eq(a: u16, b: u16) -> u16 {
    0u16.wrapping_sub((a ^ b).wrapping_sub(1) >> 15)
}

#[inline(always)]
fn specials(alphabet: Alphabet) -> (u16, u16) {
    let s = alphabet.symbols();
    (s[62] as u16, s[63] as u16)
}

/// The value of symbol `c` (low 6 bits) and a mask that is `0xFFFF` if `c` is not a symbol.
#[inline(always)]
pub fn ct_value(c: u8, s62: u16, s63: u16) -> (u16, u16) {
    let c = c as u16;
    let up = !lt(c, b'A' as u16) & lt(c, b'Z' as u16 + 1);
    let lo = !lt(c, b'a' as u16) & lt(c, b'z' as u16 + 1);
    let dg = !lt(c, b'0' as u16) & lt(c, b'9' as u16 + 1);
    let p = eq(c, s62);
    let s = eq(c, s63);
    let v = (up & c.wrapping_sub(65)) | (lo & c.wrapping_sub(71)) | (dg & c.wrapping_add(4)) | (p & 62) | (s & 63);
    (v & 63, !(up | lo | dg | p | s))
}

/// The symbol for value `x` (`x < 64`).
#[inline(always)]
pub fn ct_symbol(x: u16, s62: u16, s63: u16) -> u8 {
    let up = lt(x, 26);
    let lo = !up & lt(x, 52);
    let dg = !lt(x, 52) & lt(x, 62);
    let p = eq(x, 62);
    let s = eq(x, 63);
    ((up & (x + 65)) | (lo & (x + 71)) | (dg & x.wrapping_sub(4)) | (p & s62) | (s & s63)) as u8
}

impl Codec {
    /// [`Codec::encode_slice`] without data-dependent table lookups or branches.
    pub fn encode_ct_slice(&self, input: &[u8], out: &mut [u8]) -> Result<usize, EncodeError> {
        let needed = self.encoded_len(input.len()).ok_or(EncodeError { needed: None })?;
        if out.len() < needed {
            return Err(EncodeError { needed: Some(needed) });
        }
        let (s62, s63) = specials(self.alphabet());
        let sym = |x: u32| ct_symbol((x & 63) as u16, s62, s63);
        let mut o = 0;
        let mut chunks = input.chunks_exact(3);
        for c in chunks.by_ref() {
            let x = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
            out[o] = sym(x >> 18);
            out[o + 1] = sym(x >> 12);
            out[o + 2] = sym(x >> 6);
            out[o + 3] = sym(x);
            o += 4;
        }
        match *chunks.remainder() {
            [] => {}
            [a] => {
                let x = (a as u32) << 16;
                out[o] = sym(x >> 18);
                out[o + 1] = sym(x >> 12);
                o += 2;
            }
            [a, b] => {
                let x = (a as u32) << 16 | (b as u32) << 8;
                out[o] = sym(x >> 18);
                out[o + 1] = sym(x >> 12);
                out[o + 2] = sym(x >> 6);
                o += 3;
            }
            _ => unreachable!(),
        }
        while o < needed {
            out[o] = b'=';
            o += 1;
        }
        Ok(needed)
    }

    /// [`Codec::decode_slice`] without data-dependent table lookups or branches for valid
    /// input. Same results and errors. On error the contents of `out` are unspecified.
    pub fn decode_ct_slice(&self, input: &[u8], out: &mut [u8]) -> Result<usize, DecodeError> {
        let n = input.len();
        // Trailing '=' count: public (it is fixed by the decoded length).
        let pads = if self.padding() == Padding::Required && n >= 2 {
            let last = eq(input[n - 1] as u16, b'=' as u16) & 1;
            let prev = eq(input[n - 2] as u16, b'=' as u16) & last;
            (last + prev) as usize
        } else {
            0
        };
        let data = n - pads;
        let shape_ok = match self.padding() {
            Padding::Required => n % 4 == 0 && data % 4 != 1 && (pads == 0 || data % 4 == 4 - pads),
            Padding::Forbidden => data % 4 != 1,
        };
        let needed = data / 4 * 3 + [0, 0, 1, 2][data % 4];
        if !shape_ok || out.len() < needed {
            return Err(self.slow_error(input, out.len()));
        }
        let (s62, s63) = specials(self.alphabet());
        let mut bad: u16 = 0;
        let mut o = 0;
        let mut chunks = input[..data].chunks_exact(4);
        for c in chunks.by_ref() {
            let (a, ea) = ct_value(c[0], s62, s63);
            let (b, eb) = ct_value(c[1], s62, s63);
            let (cc, ec) = ct_value(c[2], s62, s63);
            let (d, ed) = ct_value(c[3], s62, s63);
            bad |= ea | eb | ec | ed;
            let x = (a as u32) << 18 | (b as u32) << 12 | (cc as u32) << 6 | d as u32;
            out[o] = (x >> 16) as u8;
            out[o + 1] = (x >> 8) as u8;
            out[o + 2] = x as u8;
            o += 3;
        }
        match *chunks.remainder() {
            [] => {}
            [c0, c1] => {
                let (a, ea) = ct_value(c0, s62, s63);
                let (b, eb) = ct_value(c1, s62, s63);
                bad |= ea | eb | !eq(b & 0x0F, 0);
                out[o] = (a << 2 | b >> 4) as u8;
            }
            [c0, c1, c2] => {
                let (a, ea) = ct_value(c0, s62, s63);
                let (b, eb) = ct_value(c1, s62, s63);
                let (c, ec) = ct_value(c2, s62, s63);
                bad |= ea | eb | ec | !eq(c & 0x03, 0);
                out[o] = (a << 2 | b >> 4) as u8;
                out[o + 1] = ((b & 0x0F) << 4 | c >> 2) as u8;
            }
            _ => unreachable!("data % 4 != 1"),
        }
        if bad != 0 {
            return Err(self.slow_error(input, out.len()));
        }
        Ok(needed)
    }

    /// [`Codec::encode`] through [`Codec::encode_ct_slice`].
    #[cfg(feature = "alloc")]
    pub fn encode_ct(&self, input: impl AsRef<[u8]>) -> alloc::string::String {
        let input = input.as_ref();
        let len = self.encoded_len(input.len()).expect("base64 encoded length overflows usize");
        let mut out = alloc::vec![0u8; len];
        self.encode_ct_slice(input, &mut out).expect("sized above");
        alloc::string::String::from_utf8(out).expect("base64 is ASCII")
    }

    /// [`Codec::decode`] through [`Codec::decode_ct_slice`].
    #[cfg(feature = "alloc")]
    pub fn decode_ct(&self, input: impl AsRef<[u8]>) -> Result<alloc::vec::Vec<u8>, DecodeError> {
        let input = input.as_ref();
        let mut out = alloc::vec![0u8; input.len() / 4 * 3 + 2];
        let n = self.decode_ct_slice(input, &mut out)?;
        out.truncate(n);
        Ok(out)
    }
}
