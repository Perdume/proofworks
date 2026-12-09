//! The strict codec: RFC 4648 base64 that accepts exactly one spelling of every byte string.
//!
//! A decoder of a [`Codec`] accepts a string if and only if the encoder of the same codec
//! produces it, and then returns the bytes the encoder started from. So `decode` and `encode`
//! are inverse bijections between byte strings and accepted strings: there is no second
//! spelling of any value (RFC 4648 §3.5 "canonical encoding"), no whitespace, no characters of
//! the other alphabet, no optional padding. `tests/bijection.rs` checks this exhaustively.
//!
//! Errors carry the offset of the first problem, found in this order (see [`ErrorKind`]):
//! the first byte that is not a symbol of the alphabet (a stray byte, a symbol of the other
//! alphabet, or misplaced or excess padding), then the length, then the unused bits.

use core::fmt;

/// One of the two RFC 4648 alphabets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Alphabet {
    /// RFC 4648 §4: `A–Z a–z 0–9 + /`.
    Standard,
    /// RFC 4648 §5 "URL and filename safe": `A–Z a–z 0–9 - _`.
    UrlSafe,
}

/// What to do with `=` padding. There is no "optional" mode: it would give every value two
/// spellings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Padding {
    /// The encoder pads the last quantum to four symbols; the decoder requires exactly that.
    Required,
    /// The encoder writes no `=`; the decoder rejects any `=`.
    Forbidden,
}

/// A base64 codec: an alphabet and a padding rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Codec {
    alphabet: Alphabet,
    padding: Padding,
}

/// RFC 4648 §4 base64 with padding (MIME, PEM bodies, HTTP Basic, most APIs).
pub const STANDARD: Codec = Codec::new(Alphabet::Standard, Padding::Required);
/// RFC 4648 §4 alphabet without padding.
pub const STANDARD_NO_PAD: Codec = Codec::new(Alphabet::Standard, Padding::Forbidden);
/// RFC 4648 §5 URL-safe alphabet with padding.
pub const URL_SAFE: Codec = Codec::new(Alphabet::UrlSafe, Padding::Required);
/// RFC 4648 §5 URL-safe alphabet without padding: JWS/JWT segments (RFC 7515 §2), WebAuthn,
/// many tokens.
pub const URL_SAFE_NO_PAD: Codec = Codec::new(Alphabet::UrlSafe, Padding::Forbidden);

/// The four codecs, in a fixed order.
pub const ALL: [Codec; 4] = [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD];

pub(crate) const INVALID: u8 = 0xFF;

const STD_SYMBOLS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_SYMBOLS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const fn decode_table(symbols: &[u8; 64]) -> [u8; 256] {
    let mut t = [INVALID; 256];
    let mut i = 0;
    while i < 64 {
        t[symbols[i] as usize] = i as u8;
        i += 1;
    }
    t
}

static STD_TABLE: [u8; 256] = decode_table(STD_SYMBOLS);
static URL_TABLE: [u8; 256] = decode_table(URL_SYMBOLS);

impl Alphabet {
    /// The 64 symbols, value 0 first.
    pub const fn symbols(self) -> &'static [u8; 64] {
        match self {
            Alphabet::Standard => STD_SYMBOLS,
            Alphabet::UrlSafe => URL_SYMBOLS,
        }
    }

    /// The value of `byte` in this alphabet, or `None` if it is not one of its 64 symbols.
    pub fn value(self, byte: u8) -> Option<u8> {
        match self.table()[byte as usize] {
            INVALID => None,
            v => Some(v),
        }
    }

    /// The other alphabet.
    pub const fn other(self) -> Alphabet {
        match self {
            Alphabet::Standard => Alphabet::UrlSafe,
            Alphabet::UrlSafe => Alphabet::Standard,
        }
    }

    pub(crate) fn table(self) -> &'static [u8; 256] {
        match self {
            Alphabet::Standard => &STD_TABLE,
            Alphabet::UrlSafe => &URL_TABLE,
        }
    }
}

/// Why a string was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// A byte that is in neither alphabet and is not `=` (whitespace included).
    InvalidByte(u8),
    /// A symbol of the other alphabet: `-`/`_` given to a standard codec, `+`/`/` to a URL-safe one.
    WrongAlphabet(u8),
    /// `=` given to a codec without padding.
    UnexpectedPadding,
    /// `=` where padding cannot be: at the start of a quantum, followed by data, or more `=`
    /// than the last quantum needs (the offset is the first excess `=`).
    InvalidPadding,
    /// The number of symbols is one more than a multiple of four, which no byte string encodes
    /// to (the offset is where the symbols end).
    InvalidLength,
    /// A padded codec got a last quantum of two or three symbols without its `=`.
    MissingPadding,
    /// The last symbol has unused low bits set (RFC 4648 §3.5): another spelling of the same
    /// bytes. The offset is that symbol.
    NonCanonical,
    /// The output buffer is shorter than the decoded value. The input itself is valid.
    OutputTooSmall {
        /// Bytes the decoded value needs.
        needed: usize,
    },
}

/// A rejected input: what is wrong and where (a byte offset into the input).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DecodeError {
    /// What is wrong.
    pub kind: ErrorKind,
    /// Byte offset of the problem in the input.
    pub offset: usize,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = self.offset;
        match self.kind {
            ErrorKind::InvalidByte(b) => match b {
                b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c => {
                    write!(f, "whitespace 0x{b:02x} at offset {at} (whitespace is not base64)")
                }
                0x21..=0x7e => write!(f, "invalid byte '{}' at offset {at}", b as char),
                _ => write!(f, "invalid byte 0x{b:02x} at offset {at}"),
            },
            ErrorKind::WrongAlphabet(b) => {
                write!(f, "'{}' at offset {at} belongs to the other base64 alphabet", b as char)
            }
            ErrorKind::UnexpectedPadding => write!(f, "padding '=' at offset {at}, but this codec has no padding"),
            ErrorKind::InvalidPadding => write!(f, "misplaced or excess padding '=' at offset {at}"),
            ErrorKind::InvalidLength => {
                write!(f, "{at} symbols: one more than a multiple of 4 is not a possible length")
            }
            ErrorKind::MissingPadding => write!(f, "missing '=' padding at offset {at}"),
            ErrorKind::NonCanonical => {
                write!(f, "non-canonical: unused bits of the symbol at offset {at} are not zero (RFC 4648 §3.5)")
            }
            ErrorKind::OutputTooSmall { needed } => write!(f, "output buffer too small: {needed} bytes needed"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for DecodeError {}

/// The output buffer given to an `encode_*_slice` function is too short.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EncodeError {
    /// Bytes the encoding needs (`None` if that overflows `usize`).
    pub needed: Option<usize>,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.needed {
            Some(n) => write!(f, "output buffer too small: {n} bytes needed"),
            None => f.write_str("encoded length overflows usize"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for EncodeError {}

const fn err(kind: ErrorKind, offset: usize) -> DecodeError {
    DecodeError { kind, offset }
}

impl Codec {
    /// A codec from its parts.
    pub const fn new(alphabet: Alphabet, padding: Padding) -> Codec {
        Codec { alphabet, padding }
    }

    /// The alphabet.
    pub const fn alphabet(&self) -> Alphabet {
        self.alphabet
    }

    /// The padding rule.
    pub const fn padding(&self) -> Padding {
        self.padding
    }

    /// A short name: `standard`, `standard-no-pad`, `url-safe`, `url-safe-no-pad`.
    pub const fn name(&self) -> &'static str {
        match (self.alphabet, self.padding) {
            (Alphabet::Standard, Padding::Required) => "standard",
            (Alphabet::Standard, Padding::Forbidden) => "standard-no-pad",
            (Alphabet::UrlSafe, Padding::Required) => "url-safe",
            (Alphabet::UrlSafe, Padding::Forbidden) => "url-safe-no-pad",
        }
    }

    /// Length of the encoding of `bytes` bytes, or `None` if it overflows `usize`.
    pub const fn encoded_len(&self, bytes: usize) -> Option<usize> {
        let full = bytes / 3;
        let rem = bytes % 3;
        let tail = match (self.padding, rem) {
            (_, 0) => 0,
            (Padding::Required, _) => 4,
            (Padding::Forbidden, r) => r + 1,
        };
        match full.checked_mul(4) {
            Some(x) => x.checked_add(tail),
            None => None,
        }
    }

    /// Encodes `input` into the front of `out` and returns the length written.
    pub fn encode_slice(&self, input: &[u8], out: &mut [u8]) -> Result<usize, EncodeError> {
        let needed = self.encoded_len(input.len()).ok_or(EncodeError { needed: None })?;
        if out.len() < needed {
            return Err(EncodeError { needed: Some(needed) });
        }
        let sym = self.alphabet.symbols();
        let full = input.len() / 3 * 3;
        let (body, tail) = input.split_at(full);
        let (obody, otail) = out[..needed].split_at_mut(full / 3 * 4);
        // 24 bytes -> 32 symbols per step (four overlapping 8-byte big-endian loads, 48 bits
        // used of each), then 6 -> 8, then a possible single quantum.
        let put8 = |o: &mut [u8], x: u64| {
            o[0] = sym[(x >> 58) as usize];
            o[1] = sym[(x >> 52) as usize & 63];
            o[2] = sym[(x >> 46) as usize & 63];
            o[3] = sym[(x >> 40) as usize & 63];
            o[4] = sym[(x >> 34) as usize & 63];
            o[5] = sym[(x >> 28) as usize & 63];
            o[6] = sym[(x >> 22) as usize & 63];
            o[7] = sym[(x >> 16) as usize & 63];
        };
        let load = |b: &[u8]| u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        let mut ip = 0;
        let mut op = 0;
        // Each 24-byte block reads up to byte 26, so stop while 2 bytes of slack remain.
        while ip + 26 <= body.len() {
            let (i, o) = (&body[ip..ip + 26], &mut obody[op..op + 32]);
            put8(&mut o[0..8], load(&i[0..8]));
            put8(&mut o[8..16], load(&i[6..14]));
            put8(&mut o[16..24], load(&i[12..20]));
            put8(&mut o[24..32], load(&i[18..26]));
            ip += 24;
            op += 32;
        }
        let mut ich = body[ip..].chunks_exact(6);
        let mut och = obody[op..].chunks_exact_mut(8);
        for (i, o) in ich.by_ref().zip(och.by_ref()) {
            put8(o, u64::from_be_bytes([i[0], i[1], i[2], i[3], i[4], i[5], 0, 0]));
        }
        let i = ich.remainder();
        if !i.is_empty() {
            let o = och.into_remainder();
            let x = (i[0] as u32) << 16 | (i[1] as u32) << 8 | i[2] as u32;
            o[0] = sym[(x >> 18) as usize & 63];
            o[1] = sym[(x >> 12) as usize & 63];
            o[2] = sym[(x >> 6) as usize & 63];
            o[3] = sym[x as usize & 63];
        }
        match *tail {
            [] => {}
            [a] => {
                otail[0] = sym[(a >> 2) as usize];
                otail[1] = sym[((a & 3) << 4) as usize];
                if self.padding == Padding::Required {
                    otail[2] = b'=';
                    otail[3] = b'=';
                }
            }
            [a, b] => {
                otail[0] = sym[(a >> 2) as usize];
                otail[1] = sym[((a & 3) << 4 | b >> 4) as usize];
                otail[2] = sym[((b & 15) << 2) as usize];
                if self.padding == Padding::Required {
                    otail[3] = b'=';
                }
            }
            _ => unreachable!(),
        }
        Ok(needed)
    }

    /// Checks `input` without decoding it: `Ok(())` exactly when [`Codec::decode_slice`] would
    /// succeed with a large enough buffer.
    pub fn validate(&self, input: &[u8]) -> Result<(), DecodeError> {
        self.diagnose(input).map(|_| ())
    }

    /// Whether `input` is the encoding of some byte string under this codec (the only one).
    pub fn is_canonical(&self, input: &[u8]) -> bool {
        self.validate(input).is_ok()
    }

    /// The length `input` decodes to, after checking it.
    pub fn decoded_len(&self, input: &[u8]) -> Result<usize, DecodeError> {
        self.diagnose(input)
    }

    /// The reference checker: the specification of acceptance and of every error, written as
    /// directly as possible. Returns the decoded length. The fast decoder falls back to it to
    /// report errors, and the tests compare the two on every short input.
    pub(crate) fn diagnose(&self, input: &[u8]) -> Result<usize, DecodeError> {
        let table = self.alphabet.table();
        let other = self.alphabet.other().table();
        let n = input.len();
        let first_bad = input.iter().position(|&b| table[b as usize] == INVALID);
        // `data` = number of symbols; everything after them is padding.
        let data = match first_bad {
            None => {
                if n % 4 == 1 {
                    return Err(err(ErrorKind::InvalidLength, n));
                }
                if self.padding == Padding::Required && n % 4 != 0 {
                    return Err(err(ErrorKind::MissingPadding, n));
                }
                n
            }
            Some(i) => {
                let b = input[i];
                if b != b'=' {
                    return Err(err(
                        if other[b as usize] != INVALID {
                            ErrorKind::WrongAlphabet(b)
                        } else {
                            ErrorKind::InvalidByte(b)
                        },
                        i,
                    ));
                }
                if self.padding == Padding::Forbidden {
                    return Err(err(ErrorKind::UnexpectedPadding, i));
                }
                if input[i..].iter().any(|&c| c != b'=') {
                    return Err(err(ErrorKind::InvalidPadding, i));
                }
                let pads = n - i;
                let expected = match i % 4 {
                    0 => return Err(err(ErrorKind::InvalidPadding, i)),
                    1 => return Err(err(ErrorKind::InvalidLength, i)),
                    d => 4 - d,
                };
                if pads > expected {
                    return Err(err(ErrorKind::InvalidPadding, i + expected));
                }
                if pads < expected {
                    return Err(err(ErrorKind::MissingPadding, n));
                }
                i
            }
        };
        let unused = match data % 4 {
            2 => 0x0F,
            3 => 0x03,
            _ => 0,
        };
        if unused != 0 && table[input[data - 1] as usize] & unused != 0 {
            return Err(err(ErrorKind::NonCanonical, data - 1));
        }
        Ok(data / 4 * 3 + [0, 0, 1, 2][data % 4])
    }

    /// Decodes `input` into the front of `out` and returns the decoded length.
    ///
    /// Accepts `input` only if it is exactly `encode(bytes)` for some `bytes`.
    pub fn decode_slice(&self, input: &[u8], out: &mut [u8]) -> Result<usize, DecodeError> {
        match self.decode_fast(input, out) {
            Some(n) => Ok(n),
            None => Err(self.slow_error(input, out.len())),
        }
    }

    /// The error for an input the fast path refused: the reference checker's error, or
    /// `OutputTooSmall` if the input is valid.
    #[cold]
    pub(crate) fn slow_error(&self, input: &[u8], out_len: usize) -> DecodeError {
        match self.diagnose(input) {
            Err(e) => e,
            Ok(needed) => {
                debug_assert!(needed > out_len);
                err(ErrorKind::OutputTooSmall { needed }, 0)
            }
        }
    }

    /// The fast path: `Some(len)` exactly when `diagnose` accepts and `out` is large enough.
    fn decode_fast(&self, input: &[u8], out: &mut [u8]) -> Option<usize> {
        let n = input.len();
        if n == 0 {
            return Some(0);
        }
        let table = self.alphabet.table();
        // The last group of 1..=4 symbols holds any padding and unused bits; all groups
        // before it must be four plain symbols.
        let tail_start = (n - 1) & !3;
        let (body, tail) = input.split_at(tail_start);
        let v = |b: u8| table[b as usize];
        let mut t = [0u8; 3];
        let tail_len = match (self.padding, tail.len()) {
            (Padding::Required, 4) | (Padding::Forbidden, 4) => {
                let (a, b) = (v(tail[0]), v(tail[1]));
                if self.padding == Padding::Required && tail[3] == b'=' {
                    if tail[2] == b'=' {
                        if (a | b) & 0x80 != 0 || b & 0x0F != 0 {
                            return None;
                        }
                        t[0] = a << 2 | b >> 4;
                        1
                    } else {
                        let c = v(tail[2]);
                        if (a | b | c) & 0x80 != 0 || c & 0x03 != 0 {
                            return None;
                        }
                        t[0] = a << 2 | b >> 4;
                        t[1] = b << 4 | c >> 2;
                        2
                    }
                } else {
                    let (c, d) = (v(tail[2]), v(tail[3]));
                    if (a | b | c | d) & 0x80 != 0 {
                        return None;
                    }
                    t = [a << 2 | b >> 4, b << 4 | c >> 2, c << 6 | d];
                    3
                }
            }
            (Padding::Forbidden, 3) => {
                let (a, b, c) = (v(tail[0]), v(tail[1]), v(tail[2]));
                if (a | b | c) & 0x80 != 0 || c & 0x03 != 0 {
                    return None;
                }
                t[0] = a << 2 | b >> 4;
                t[1] = b << 4 | c >> 2;
                2
            }
            (Padding::Forbidden, 2) => {
                let (a, b) = (v(tail[0]), v(tail[1]));
                if (a | b) & 0x80 != 0 || b & 0x0F != 0 {
                    return None;
                }
                t[0] = a << 2 | b >> 4;
                1
            }
            _ => return None,
        };
        let body_out = body.len() / 4 * 3;
        let total = body_out + tail_len;
        if out.len() < total {
            return None;
        }
        let (obody, otail) = out[..total].split_at_mut(body_out);
        otail.copy_from_slice(&t[..tail_len]);
        decode_body(table, body, obody)?;
        Some(total)
    }

    /// Length of the encoding, or a panic if it overflows `usize` (only possible for inputs
    /// longer than three quarters of the address space).
    #[cfg(feature = "alloc")]
    fn encoded_len_or_panic(&self, bytes: usize) -> usize {
        self.encoded_len(bytes).expect("base64 encoded length overflows usize")
    }

    /// Encodes `input` to a `String`.
    #[cfg(feature = "alloc")]
    pub fn encode(&self, input: impl AsRef<[u8]>) -> alloc::string::String {
        let input = input.as_ref();
        let mut out = alloc::vec![0u8; self.encoded_len_or_panic(input.len())];
        let n = self.encode_slice(input, &mut out).expect("sized above");
        debug_assert_eq!(n, out.len());
        alloc::string::String::from_utf8(out).expect("base64 is ASCII")
    }

    /// Decodes `input` to a `Vec`. Accepts only the canonical encoding of some byte string.
    #[cfg(feature = "alloc")]
    pub fn decode(&self, input: impl AsRef<[u8]>) -> Result<alloc::vec::Vec<u8>, DecodeError> {
        let input = input.as_ref();
        let mut out = alloc::vec![0u8; input.len() / 4 * 3 + 2];
        let n = self.decode_slice(input, &mut out)?;
        out.truncate(n);
        Ok(out)
    }
}

/// Decodes whole quanta: `body.len()` is a multiple of 4 and `out.len() == body.len() / 4 * 3`.
/// `None` if any byte is not a symbol.
#[inline]
fn decode_body(table: &[u8; 256], body: &[u8], out: &mut [u8]) -> Option<()> {
    let v = |b: u8| table[b as usize] as u64;
    let mut ich = body.chunks_exact(8);
    let mut och = out.chunks_exact_mut(6);
    for (i, o) in ich.by_ref().zip(och.by_ref()) {
        let (a, b, c, d) = (v(i[0]), v(i[1]), v(i[2]), v(i[3]));
        let (e, f, g, h) = (v(i[4]), v(i[5]), v(i[6]), v(i[7]));
        if (a | b | c | d | e | f | g | h) & 0x80 != 0 {
            return None;
        }
        let x = a << 42 | b << 36 | c << 30 | d << 24 | e << 18 | f << 12 | g << 6 | h;
        o.copy_from_slice(&x.to_be_bytes()[2..]);
    }
    let i = ich.remainder();
    if !i.is_empty() {
        let o = och.into_remainder();
        let (a, b, c, d) = (v(i[0]), v(i[1]), v(i[2]), v(i[3]));
        if (a | b | c | d) & 0x80 != 0 {
            return None;
        }
        let x = a << 18 | b << 12 | c << 6 | d;
        o[0] = (x >> 16) as u8;
        o[1] = (x >> 8) as u8;
        o[2] = x as u8;
    }
    Some(())
}
