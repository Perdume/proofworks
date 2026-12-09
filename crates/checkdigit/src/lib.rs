//! Check digits and what they catch.
//!
//! `checkdigit` computes and verifies the check characters of 28 schemes
//! (Luhn, Verhoeff, Damm, GS1/EAN/UPC, ISBN, ISSN, every ISO/IEC 7064 system,
//! IBAN, ISO 6346 containers, CAS, ABA routing, VIN, Korean business,
//! corporate, resident and alien registration numbers, and two schemes over
//! 32 and 36 symbols that catch every adjacent transposition and twin error at
//! any length) and, with the [`profile`] module, counts exactly which typing
//! errors each scheme misses at a given length.
//!
//! Zero dependencies, `#![no_std]` (the profile needs `alloc`), `#![forbid(unsafe_code)]`.
//!
//! ```
//! use checkdigit::Scheme;
//! assert!(Scheme::Luhn.validate("4111 1111 1111 1111").is_ok());
//! assert_eq!(Scheme::Isbn10.compute("030640615").unwrap().as_str(), "2");
//! assert_eq!(Scheme::KrBrn.compute("124810099").unwrap().as_str(), "8");
//! ```
//!
//! Every scheme is defined once, as a finite automaton over the characters of
//! the full string (check characters included): [`Scheme::step`] from
//! [`Scheme::start`], accepted by [`Scheme::accept`]. Validation runs it,
//! [`Scheme::compute`] searches the check positions for the accepted
//! character(s), and the profile counts error pairs on the same automaton, so
//! the three can never disagree about what a valid number is.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod profile;
pub mod tables;

use core::fmt;
use tables::*;

/// Longest input (after removing spaces and hyphens) any scheme accepts.
pub const MAX_LEN: usize = 64;

const DIGITS: &[u8] = b"0123456789";
const DIGITS_X: &[u8] = b"0123456789X";
const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ALNUM: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ALNUM_STAR: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ*";
const CROCKFORD: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const VIN_CHARS: &[u8] = b"0123456789ABCDEFGHJKLMNPRSTUVWXYZ";
const ISO6346_CAT: &[u8] = b"JRUZ";
const NINE: &[u8] = b"9";
const SEVEN: &[u8] = b"7";
const EIGHT_NINE: &[u8] = b"89";

/// A check-digit scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scheme {
    /// Luhn mod 10 (ISO/IEC 7812-1): payment cards, IMEI, many account numbers.
    Luhn,
    /// Verhoeff (1969): dihedral group D5 with a position permutation.
    Verhoeff,
    /// Damm (2004): totally anti-symmetric quasigroup of order 10.
    Damm,
    /// GS1 mod 10 (weights 3, 1 from the right): EAN-8, UPC-A, EAN-13, GTIN-14, SSCC-18, GLN.
    Gs1,
    /// ISBN-10: weights 10..1 mod 11, check `X` = 10.
    Isbn10,
    /// ISBN-13: GS1 mod 10 with prefix 978 or 979.
    Isbn13,
    /// ISSN: 8 characters, weights 8..1 mod 11, check `X` = 10.
    Issn,
    /// ISO/IEC 7064 MOD 11-2 (ISNI, ORCID): digits, check `0-9X`.
    Mod11_2,
    /// ISO/IEC 7064 MOD 11,10 (hybrid): digits.
    Mod11_10,
    /// ISO/IEC 7064 MOD 27,26 (hybrid): letters.
    Mod27_26,
    /// ISO/IEC 7064 MOD 37-2: alphanumeric, check `0-9A-Z*`.
    Mod37_2,
    /// ISO/IEC 7064 MOD 37,36 (hybrid, GRid): alphanumeric.
    Mod37_36,
    /// ISO/IEC 7064 MOD 97-10: digits, two check digits (LEI, and IBAN after rearranging).
    Mod97_10,
    /// ISO/IEC 7064 MOD 661-26: letters, two check letters.
    Mod661_26,
    /// ISO/IEC 7064 MOD 1271-36: alphanumeric, two check characters.
    Mod1271_36,
    /// IBAN (ISO 13616): `CCkk` + BBAN, MOD 97-10 on the rearranged string.
    Iban,
    /// 사업자등록번호 (Korean business registration number), 10 digits.
    KrBrn,
    /// 법인등록번호 (Korean corporate registration number), 13 digits.
    KrCrn,
    /// 주민등록번호 (Korean resident registration number), 13 digits. Numbers issued
    /// from October 2020 have no check digit; see [`Scheme::note`].
    KrRrn,
    /// 외국인등록번호 (Korean alien registration number), 13 digits.
    KrFrn,
    /// ISO 6346 freight container number: owner code, category, serial, check.
    Iso6346,
    /// CAS Registry Number (chemicals), written `NNNNNNN-NN-N`.
    Cas,
    /// ABA routing transit number (US banks), 9 digits, weights 3, 7, 1.
    Aba,
    /// North American VIN (49 CFR 565), check character at position 9.
    Vin,
    /// `cd32`: Crockford Base32 with one check symbol from GF(32) (this crate).
    /// Catches every single error and every transposition and twin error at
    /// distance 1..=30, at any length, without extra symbols.
    Cd32,
    /// `cd36`: `0-9A-Z` with one check symbol from GF(4) x GF(9) (this crate).
    /// Catches every single error, adjacent and jump transposition, twin and
    /// jump twin error at any length, without extra symbols.
    Cd36,
    /// `q10-l3`: 2 data digits + 1 check digit from a fixed table that catches
    /// all five error classes (Verhoeff 1969's question answered for length 3).
    Q10L3,
    /// `q10-l4`: 3 data digits + 1 check digit from a fixed table that catches
    /// every single error, adjacent transposition and twin error: the 4-digit
    /// code Verhoeff (1969) asked for, found by this crate's research (SAT).
    Q10L4,
}

/// How long a scheme's full string (check characters included) may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lengths {
    /// Exactly this many characters.
    Fixed(usize),
    /// From `min` to `max` characters.
    Range(usize, usize),
}

impl Lengths {
    /// Whether `n` is allowed.
    pub fn contains(self, n: usize) -> bool {
        match self {
            Lengths::Fixed(m) => n == m,
            Lengths::Range(a, b) => a <= n && n <= b,
        }
    }
}

/// The check character(s) of a number.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Check {
    buf: [u8; 2],
    len: u8,
}

impl Check {
    fn new(s: &[u8]) -> Check {
        let mut buf = [0u8; 2];
        buf[..s.len()].copy_from_slice(s);
        Check { buf, len: s.len() as u8 }
    }
    /// The check character(s) as text.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len as usize]).unwrap_or("")
    }
    /// The check character(s) as bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len as usize]
    }
}

impl fmt::Debug for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Check({:?})", self.as_str())
    }
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a number is not valid (or a check could not be computed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Nothing left after removing spaces and hyphens.
    Empty,
    /// The length (after removing spaces and hyphens) is not one the scheme allows.
    Length { len: usize, allowed: Lengths },
    /// A character that is not allowed at this position (0-based, after
    /// removing spaces and hyphens).
    Char { pos: usize, ch: char },
    /// Well formed, but the check character(s) do not match.
    Mismatch { expected: Check, found: Check },
    /// The profile cannot be computed for this layout (see the message).
    Unsupported(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Empty => f.write_str("empty input"),
            Error::Length { len, allowed: Lengths::Fixed(n) } => {
                write!(f, "{len} characters, want {n}")
            }
            Error::Length { len, allowed: Lengths::Range(a, b) } => {
                write!(f, "{len} characters, want {a} to {b}")
            }
            Error::Char { pos, ch } => write!(f, "character {ch:?} not allowed at position {}", pos + 1),
            Error::Mismatch { expected, found } => {
                write!(f, "check {found:?} should be {expected:?}", found = found.as_str(), expected = expected.as_str())
            }
            Error::Unsupported(m) => f.write_str(m),
        }
    }
}

/// A normalized number: ASCII, upper case, spaces and hyphens removed.
#[derive(Clone, Copy)]
pub struct Normalized {
    buf: [u8; MAX_LEN],
    len: usize,
}

impl Normalized {
    /// The normalized characters.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
    /// The normalized text.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }
}

impl fmt::Debug for Normalized {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

/// `v` of an alphanumeric character: `0-9` -> 0..=9, `A-Z` -> 10..=35, `*` -> 36.
#[inline]
const fn alnum_value(c: u8) -> u32 {
    match c {
        b'0'..=b'9' => (c - b'0') as u32,
        b'A'..=b'Z' => (c - b'A') as u32 + 10,
        b'*' => 36,
        _ => 0,
    }
}

#[inline]
const fn digit(c: u8) -> u32 {
    c.wrapping_sub(b'0') as u32
}

#[inline]
fn index_of(set: &[u8], c: u8) -> u32 {
    set.iter().position(|&x| x == c).map_or(0, |p| p as u32)
}

/// ISO 6346 letter values: A=10, then 12.. skipping multiples of 11.
const fn iso6346_value(c: u8) -> u32 {
    match c {
        b'0'..=b'9' => (c - b'0') as u32,
        b'A' => 10,
        b'B'..=b'K' => (c - b'B') as u32 + 12,
        b'L'..=b'U' => (c - b'L') as u32 + 23,
        b'V'..=b'Z' => (c - b'V') as u32 + 34,
        _ => 0,
    }
}

/// VIN transliteration (49 CFR 565.15).
const fn vin_value(c: u8) -> u32 {
    match c {
        b'0'..=b'9' => (c - b'0') as u32,
        b'A' | b'J' => 1,
        b'B' | b'K' | b'S' => 2,
        b'C' | b'L' | b'T' => 3,
        b'D' | b'M' | b'U' => 4,
        b'E' | b'N' | b'V' => 5,
        b'F' | b'W' => 6,
        b'G' | b'P' | b'X' => 7,
        b'H' | b'Y' => 8,
        b'R' | b'Z' => 9,
        _ => 0,
    }
}

const VIN_WEIGHTS: [u32; 17] = [8, 7, 6, 5, 4, 3, 2, 10, 0, 9, 8, 7, 6, 5, 4, 3, 2];
const BRN_WEIGHTS: [u32; 9] = [1, 3, 7, 1, 3, 7, 1, 3, 5];
const RRN_WEIGHTS: [u32; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];

/// `r^e mod m`.
const fn pow_mod(r: u32, mut e: usize, m: u32) -> u32 {
    let mut acc = 1u64 % m as u64;
    let mut b = r as u64 % m as u64;
    while e > 0 {
        if e & 1 == 1 {
            acc = acc * b % m as u64;
        }
        b = b * b % m as u64;
        e >>= 1;
    }
    acc as u32
}

/// Every scheme, in the order `checkdigit list` prints them.
pub const ALL: &[Scheme] = &[
    Scheme::Luhn,
    Scheme::Verhoeff,
    Scheme::Damm,
    Scheme::Gs1,
    Scheme::Isbn10,
    Scheme::Isbn13,
    Scheme::Issn,
    Scheme::Mod11_2,
    Scheme::Mod11_10,
    Scheme::Mod27_26,
    Scheme::Mod37_2,
    Scheme::Mod37_36,
    Scheme::Mod97_10,
    Scheme::Mod661_26,
    Scheme::Mod1271_36,
    Scheme::Iban,
    Scheme::KrBrn,
    Scheme::KrCrn,
    Scheme::KrRrn,
    Scheme::KrFrn,
    Scheme::Iso6346,
    Scheme::Cas,
    Scheme::Aba,
    Scheme::Vin,
    Scheme::Cd32,
    Scheme::Cd36,
    Scheme::Q10L3,
    Scheme::Q10L4,
];

/// Other names for schemes, some with a fixed length: `(alias, scheme, length)`.
pub const ALIASES: &[(&str, Scheme, Option<usize>)] = &[
    ("imei", Scheme::Luhn, Some(15)),
    ("ean8", Scheme::Gs1, Some(8)),
    ("upc", Scheme::Gs1, Some(12)),
    ("upca", Scheme::Gs1, Some(12)),
    ("ean13", Scheme::Gs1, Some(13)),
    ("ean", Scheme::Gs1, None),
    ("gtin", Scheme::Gs1, None),
    ("gtin14", Scheme::Gs1, Some(14)),
    ("gln", Scheme::Gs1, Some(13)),
    ("sscc", Scheme::Gs1, Some(18)),
    ("isbn", Scheme::Isbn13, Some(13)),
    ("orcid", Scheme::Mod11_2, Some(16)),
    ("isni", Scheme::Mod11_2, Some(16)),
    ("lei", Scheme::Mod97_10, Some(20)),
    ("grid", Scheme::Mod37_36, Some(18)),
    ("container", Scheme::Iso6346, Some(11)),
    ("routing", Scheme::Aba, Some(9)),
    ("brn", Scheme::KrBrn, Some(10)),
    ("사업자등록번호", Scheme::KrBrn, Some(10)),
    ("crn", Scheme::KrCrn, Some(13)),
    ("법인등록번호", Scheme::KrCrn, Some(13)),
    ("rrn", Scheme::KrRrn, Some(13)),
    ("주민등록번호", Scheme::KrRrn, Some(13)),
    ("frn", Scheme::KrFrn, Some(13)),
    ("외국인등록번호", Scheme::KrFrn, Some(13)),
];

impl Scheme {
    /// The scheme's command-line name.
    pub const fn name(self) -> &'static str {
        match self {
            Scheme::Luhn => "luhn",
            Scheme::Verhoeff => "verhoeff",
            Scheme::Damm => "damm",
            Scheme::Gs1 => "gs1",
            Scheme::Isbn10 => "isbn10",
            Scheme::Isbn13 => "isbn13",
            Scheme::Issn => "issn",
            Scheme::Mod11_2 => "mod11-2",
            Scheme::Mod11_10 => "mod11-10",
            Scheme::Mod27_26 => "mod27-26",
            Scheme::Mod37_2 => "mod37-2",
            Scheme::Mod37_36 => "mod37-36",
            Scheme::Mod97_10 => "mod97-10",
            Scheme::Mod661_26 => "mod661-26",
            Scheme::Mod1271_36 => "mod1271-36",
            Scheme::Iban => "iban",
            Scheme::KrBrn => "kr-brn",
            Scheme::KrCrn => "kr-crn",
            Scheme::KrRrn => "kr-rrn",
            Scheme::KrFrn => "kr-frn",
            Scheme::Iso6346 => "iso6346",
            Scheme::Cas => "cas",
            Scheme::Aba => "aba",
            Scheme::Vin => "vin",
            Scheme::Cd32 => "cd32",
            Scheme::Cd36 => "cd36",
            Scheme::Q10L3 => "q10-l3",
            Scheme::Q10L4 => "q10-l4",
        }
    }

    /// One line on what the scheme is and where it is used.
    pub const fn title(self) -> &'static str {
        match self {
            Scheme::Luhn => "Luhn mod 10 (ISO/IEC 7812): payment cards, IMEI",
            Scheme::Verhoeff => "Verhoeff dihedral D5 (1969): Aadhaar and others",
            Scheme::Damm => "Damm quasigroup of order 10 (2004)",
            Scheme::Gs1 => "GS1 mod 10: EAN-8, UPC-A, EAN-13, GTIN-14, SSCC-18, GLN",
            Scheme::Isbn10 => "ISBN-10: mod 11, check X",
            Scheme::Isbn13 => "ISBN-13: GS1 mod 10, prefix 978/979",
            Scheme::Issn => "ISSN: mod 11, check X",
            Scheme::Mod11_2 => "ISO/IEC 7064 MOD 11-2 (ISNI, ORCID): check 0-9X",
            Scheme::Mod11_10 => "ISO/IEC 7064 MOD 11,10 hybrid: digits",
            Scheme::Mod27_26 => "ISO/IEC 7064 MOD 27,26 hybrid: letters",
            Scheme::Mod37_2 => "ISO/IEC 7064 MOD 37-2: alphanumeric, check 0-9A-Z*",
            Scheme::Mod37_36 => "ISO/IEC 7064 MOD 37,36 hybrid (GRid): alphanumeric",
            Scheme::Mod97_10 => "ISO/IEC 7064 MOD 97-10: digits, 2 check digits (LEI)",
            Scheme::Mod661_26 => "ISO/IEC 7064 MOD 661-26: letters, 2 check letters",
            Scheme::Mod1271_36 => "ISO/IEC 7064 MOD 1271-36: alphanumeric, 2 check characters",
            Scheme::Iban => "IBAN (ISO 13616): MOD 97-10 on the rearranged string",
            Scheme::KrBrn => "사업자등록번호: weights 1,3,7,1,3,7,1,3,5 mod 10",
            Scheme::KrCrn => "법인등록번호: weights 1,2,... mod 10",
            Scheme::KrRrn => "주민등록번호: weights 2..9,2..5 mod 11 (numbers issued before 2020-10)",
            Scheme::KrFrn => "외국인등록번호: weights 2..9,2..5 mod 11, +2 (numbers issued before 2020-10)",
            Scheme::Iso6346 => "ISO 6346 container number: weights 2^i mod 11",
            Scheme::Cas => "CAS Registry Number: weights 1,2,3.. mod 10",
            Scheme::Aba => "ABA routing number: weights 3,7,1 mod 10",
            Scheme::Vin => "VIN (North America): mod 11 at position 9, check X",
            Scheme::Cd32 => "cd32: Crockford Base32, GF(32) check symbol (this crate)",
            Scheme::Cd36 => "cd36: 0-9A-Z, GF(4)xGF(9) check symbol (this crate)",
            Scheme::Q10L3 => "q10-l3: 3-digit code catching all five error classes (table)",
            Scheme::Q10L4 => "q10-l4: 4-digit code catching single, transposition and twin errors (table)",
        }
    }

    /// A caveat users should know, if any.
    pub const fn note(self) -> Option<&'static str> {
        match self {
            Scheme::KrRrn | Scheme::KrFrn => Some(
                "since October 2020 the digits after the 7th are assigned at random, so newer numbers \
                 carry no check digit: a mismatch only means 'not a pre-2020 number'",
            ),
            Scheme::Iban => Some("checks the MOD 97-10 digits and the character classes, not the country's BBAN format"),
            Scheme::Vin => Some("the check character is mandatory in North America only"),
            _ => None,
        }
    }

    /// Looks up a scheme by name or alias (case-insensitive ASCII). The second
    /// value is the length the alias fixes, if any.
    pub fn from_name(name: &str) -> Option<(Scheme, Option<usize>)> {
        for &s in ALL {
            if s.name().eq_ignore_ascii_case(name) {
                return Some((s, None));
            }
        }
        // a few spellings with underscores or without the hyphen
        let mut buf = [0u8; 32];
        let mut n = 0;
        for &b in name.as_bytes() {
            if n == buf.len() {
                break;
            }
            buf[n] = if b == b'_' || b == b',' { b'-' } else { b.to_ascii_lowercase() };
            n += 1;
        }
        let canon = core::str::from_utf8(&buf[..n]).unwrap_or("");
        for &s in ALL {
            let full = s.name();
            if canon == full || canon.strip_prefix("iso7064-") == Some(full) {
                return Some((s, None));
            }
        }
        ALIASES.iter().find(|(a, _, _)| a.eq_ignore_ascii_case(name)).map(|&(_, s, n)| (s, n))
    }

    /// Allowed full lengths (check characters included).
    pub const fn lengths(self) -> Lengths {
        match self {
            Scheme::Luhn | Scheme::Verhoeff | Scheme::Damm | Scheme::Gs1 => Lengths::Range(2, MAX_LEN),
            Scheme::Isbn10 => Lengths::Fixed(10),
            Scheme::Isbn13 => Lengths::Fixed(13),
            Scheme::Issn => Lengths::Fixed(8),
            Scheme::Mod11_2 | Scheme::Mod11_10 | Scheme::Mod27_26 | Scheme::Mod37_2 | Scheme::Mod37_36 => {
                Lengths::Range(2, MAX_LEN)
            }
            Scheme::Mod97_10 | Scheme::Mod661_26 | Scheme::Mod1271_36 => Lengths::Range(3, MAX_LEN),
            Scheme::Iban => Lengths::Range(5, 34),
            Scheme::KrBrn => Lengths::Fixed(10),
            Scheme::KrCrn | Scheme::KrRrn | Scheme::KrFrn => Lengths::Fixed(13),
            Scheme::Iso6346 => Lengths::Fixed(11),
            Scheme::Cas => Lengths::Range(5, 10),
            Scheme::Aba => Lengths::Fixed(9),
            Scheme::Vin => Lengths::Fixed(17),
            Scheme::Cd32 | Scheme::Cd36 => Lengths::Range(2, MAX_LEN),
            Scheme::Q10L3 => Lengths::Fixed(3),
            Scheme::Q10L4 => Lengths::Fixed(4),
        }
    }

    /// Positions (0-based, in a string of length `n`) that hold check characters.
    pub fn check_positions(self, n: usize) -> core::ops::Range<usize> {
        match self {
            Scheme::Mod97_10 | Scheme::Mod661_26 | Scheme::Mod1271_36 => n - 2..n,
            Scheme::Iban => 2..4,
            Scheme::Vin => 8..9,
            _ => n - 1..n,
        }
    }

    /// The characters allowed at position `i` of a string of length `n`.
    pub fn allowed(self, n: usize, i: usize) -> &'static [u8] {
        let last = i + 1 == n;
        match self {
            Scheme::Luhn | Scheme::Verhoeff | Scheme::Damm | Scheme::Gs1 | Scheme::Mod11_10 | Scheme::Mod97_10 => DIGITS,
            Scheme::KrBrn | Scheme::KrCrn | Scheme::KrRrn | Scheme::KrFrn | Scheme::Cas | Scheme::Aba => DIGITS,
            Scheme::Q10L3 | Scheme::Q10L4 => DIGITS,
            Scheme::Isbn10 | Scheme::Issn | Scheme::Mod11_2 => {
                if last {
                    DIGITS_X
                } else {
                    DIGITS
                }
            }
            Scheme::Isbn13 => match i {
                0 => NINE,
                1 => SEVEN,
                2 => EIGHT_NINE,
                _ => DIGITS,
            },
            Scheme::Mod27_26 | Scheme::Mod661_26 => LETTERS,
            Scheme::Mod37_2 => {
                if last {
                    ALNUM_STAR
                } else {
                    ALNUM
                }
            }
            Scheme::Mod37_36 | Scheme::Mod1271_36 | Scheme::Cd36 => ALNUM,
            Scheme::Iban => match i {
                0 | 1 => LETTERS,
                2 | 3 => DIGITS,
                _ => ALNUM,
            },
            Scheme::Iso6346 => match i {
                0..=2 => LETTERS,
                3 => ISO6346_CAT,
                _ => DIGITS,
            },
            Scheme::Vin => {
                if i == 8 {
                    DIGITS_X
                } else {
                    VIN_CHARS
                }
            }
            Scheme::Cd32 => CROCKFORD,
        }
    }

    /// Number of automaton states for length `n` (states are `0..states`).
    /// IBAN has none: it is validated directly, and profiled through
    /// [`profile::Layout::iban`].
    pub fn states(self, n: usize) -> usize {
        let _ = n;
        match self {
            Scheme::Luhn | Scheme::Verhoeff | Scheme::Damm | Scheme::Gs1 | Scheme::Isbn13 => 10,
            Scheme::KrBrn | Scheme::KrCrn | Scheme::Cas | Scheme::Aba => 10,
            Scheme::Isbn10 | Scheme::Issn | Scheme::Mod11_2 | Scheme::Vin => 11,
            Scheme::KrRrn | Scheme::KrFrn | Scheme::Iso6346 => 11,
            Scheme::Mod11_10 => 10,
            Scheme::Mod27_26 => 26,
            Scheme::Mod37_2 => 37,
            Scheme::Mod37_36 => 36,
            Scheme::Mod97_10 | Scheme::Iban => 97,
            Scheme::Mod661_26 => 661,
            Scheme::Mod1271_36 => 1271,
            Scheme::Cd32 => 32,
            Scheme::Cd36 => 36,
            Scheme::Q10L3 => 10,
            Scheme::Q10L4 => 100,
        }
    }

    /// The automaton's start state.
    pub const fn start(self) -> u32 {
        match self {
            // ISO 7064 hybrid: the running sum starts at M/2 so that the first
            // product (M/2 * 2) mod (M+1) is M.
            Scheme::Mod11_10 => 5,
            Scheme::Mod27_26 => 13,
            Scheme::Mod37_36 => 18,
            _ => 0,
        }
    }

    /// The automaton's transition: state after reading character `c` at
    /// position `i` of a string of length `n`, from state `s`. `c` must be
    /// one of [`Scheme::allowed`]`(n, i)`.
    pub fn step(self, n: usize, i: usize, s: u32, c: u8) -> u32 {
        let from_right = n - 1 - i;
        match self {
            Scheme::Luhn => {
                let d = digit(c);
                let add = if from_right % 2 == 1 { if d * 2 > 9 { d * 2 - 9 } else { d * 2 } } else { d };
                (s + add) % 10
            }
            Scheme::Gs1 | Scheme::Isbn13 => {
                let w = if from_right % 2 == 1 { 3 } else { 1 };
                (s + w * digit(c)) % 10
            }
            Scheme::Verhoeff => D5[VP[from_right % 8][digit(c) as usize] as usize][s as usize] as u32,
            Scheme::Damm => DAMM[s as usize][digit(c) as usize] as u32,
            Scheme::Isbn10 | Scheme::Issn => {
                let v = if c == b'X' { 10 } else { digit(c) };
                (s + (from_right as u32 + 1) * v) % 11
            }
            Scheme::Mod11_2 => (s * 2 + if c == b'X' { 10 } else { digit(c) }) % 11,
            Scheme::Mod37_2 => (s * 2 + alnum_value(c)) % 37,
            Scheme::Mod97_10 => (s * 10 + digit(c)) % 97,
            Scheme::Mod661_26 => (s * 26 + (c - b'A') as u32) % 661,
            Scheme::Mod1271_36 => (s * 36 + alnum_value(c)) % 1271,
            Scheme::Mod11_10 => hybrid(s, digit(c), 10),
            Scheme::Mod27_26 => hybrid(s, (c - b'A') as u32, 26),
            Scheme::Mod37_36 => hybrid(s, alnum_value(c), 36),
            Scheme::KrBrn => {
                let d = digit(c);
                let add = match i {
                    0..=7 => BRN_WEIGHTS[i] * d,
                    8 => 5 * d + 5 * d / 10,
                    _ => d,
                };
                (s + add) % 10
            }
            Scheme::KrCrn => {
                let w = if i % 2 == 1 && i < 12 { 2 } else { 1 };
                (s + w * digit(c)) % 10
            }
            Scheme::KrRrn | Scheme::KrFrn => {
                if i < 12 {
                    (s + RRN_WEIGHTS[i] * digit(c)) % 11
                } else {
                    let base = if self == Scheme::KrRrn { 11 } else { 13 };
                    // 0 = accept, 1 = reject
                    u32::from((base - s) % 10 != digit(c))
                }
            }
            Scheme::Iso6346 => {
                if i < 10 {
                    (s + (1 << i) * iso6346_value(c)) % 11
                } else {
                    u32::from(s % 10 != digit(c))
                }
            }
            Scheme::Cas => {
                // sum_{j>=1} j * d_j (j from the right, check excluded) == check (mod 10)
                let d = digit(c);
                if from_right == 0 { (s + 10 - d) % 10 } else { (s + from_right as u32 * d) % 10 }
            }
            Scheme::Aba => (s + [3, 7, 1][i % 3] * digit(c)) % 10,
            Scheme::Vin => {
                if i == 8 {
                    let v = if c == b'X' { 10 } else { digit(c) };
                    (s + 11 - v) % 11
                } else {
                    (s + VIN_WEIGHTS[i] * vin_value(c)) % 11
                }
            }
            Scheme::Cd32 => (gf32_mul_x(s as u8) ^ index_of(CROCKFORD, c) as u8) as u32,
            Scheme::Cd36 => {
                let v = alnum_value(c) as u8;
                let (a, b) = (v / 9, v % 9);
                let (sa, sb) = ((s / 9) as u8, (s % 9) as u8);
                ((gf4_mul_w(sa) ^ a) as u32) * 9 + gf9_add(gf9_mul_beta(sb), b) as u32
            }
            Scheme::Q10L3 => {
                let d = digit(c);
                match i {
                    0 => d,
                    1 => Q10L3[s as usize][d as usize] as u32,
                    _ => u32::from(s != d),
                }
            }
            Scheme::Q10L4 => {
                let d = digit(c);
                match i {
                    0 => d,
                    1 => (s % 10) * 10 + d,
                    2 => Q10L4[(s / 10) as usize][(s % 10) as usize][d as usize] as u32,
                    _ => u32::from(s != d),
                }
            }
            Scheme::Iban => {
                // Only reached through profile layouts (fixed-width BBAN); see
                // `iban_step`. Validation does not use the automaton.
                s
            }
        }
    }

    /// Whether the automaton accepts state `s` at the end of the string.
    pub const fn accept(self, s: u32) -> bool {
        match self {
            Scheme::Mod11_2 | Scheme::Mod37_2 | Scheme::Mod97_10 | Scheme::Mod661_26 | Scheme::Mod1271_36 => s == 1,
            Scheme::Mod11_10 | Scheme::Mod27_26 | Scheme::Mod37_36 => s == 1,
            Scheme::Iban => s == 1,
            _ => s == 0,
        }
    }

    /// Removes spaces and hyphens, upper-cases ASCII letters (and for `cd32`
    /// reads Crockford's `O` as `0` and `I`/`L` as `1`), then checks the length
    /// and that every character is allowed at its position.
    pub fn normalize(self, input: &str) -> Result<Normalized, Error> {
        let mut out = Normalized { buf: [0; MAX_LEN], len: 0 };
        let mut over = 0usize;
        for ch in input.chars() {
            if ch == ' ' || ch == '-' {
                continue;
            }
            if !ch.is_ascii() || ch.is_ascii_control() {
                if out.len + over < MAX_LEN {
                    return Err(Error::Char { pos: out.len, ch });
                }
                over += 1;
                continue;
            }
            let mut b = (ch as u8).to_ascii_uppercase();
            if self == Scheme::Cd32 {
                b = match b {
                    b'O' => b'0',
                    b'I' | b'L' => b'1',
                    x => x,
                };
            }
            if out.len < MAX_LEN {
                out.buf[out.len] = b;
                out.len += 1;
            } else {
                over += 1;
            }
        }
        let len = out.len + over;
        if len == 0 {
            return Err(Error::Empty);
        }
        if !self.lengths().contains(len) {
            return Err(Error::Length { len, allowed: self.lengths() });
        }
        for i in 0..len {
            let c = out.buf[i];
            if !self.allowed(len, i).contains(&c) {
                return Err(Error::Char { pos: i, ch: c as char });
            }
        }
        Ok(out)
    }

    /// Whether a normalized, well-formed string passes the check.
    pub fn accepts(self, s: &[u8]) -> bool {
        if self == Scheme::Iban {
            return iban_mod97(s) == 1;
        }
        let n = s.len();
        let mut st = self.start();
        for (i, &c) in s.iter().enumerate() {
            st = self.step(n, i, st, c);
        }
        self.accept(st)
    }

    /// Validates a number: normalization ([`Scheme::normalize`]), then the check.
    pub fn validate(self, input: &str) -> Result<Normalized, Error> {
        let norm = self.normalize(input)?;
        if self.accepts(norm.as_bytes()) {
            return Ok(norm);
        }
        let n = norm.len;
        let cp = self.check_positions(n);
        let found = Check::new(&norm.buf[cp.clone()]);
        let mut buf = norm.buf;
        let expected = self.solve(&mut buf[..n]).unwrap_or(Check::new(b""));
        Err(Error::Mismatch { expected, found })
    }

    /// The check character(s) for `payload`, the number without its check
    /// characters (for IBAN: country code followed by the BBAN; for VIN: the
    /// 16 other characters, in order).
    pub fn compute(self, payload: &str) -> Result<Check, Error> {
        let full = self.complete(payload)?;
        let cp = self.check_positions(full.len);
        Ok(Check::new(&full.buf[cp]))
    }

    /// `payload` with its check character(s) inserted (normalized).
    pub fn complete(self, payload: &str) -> Result<Normalized, Error> {
        // normalize the payload against the full-length rules by inserting
        // placeholders at the check positions
        let mut tmp = Normalized { buf: [0; MAX_LEN], len: 0 };
        let mut plen = 0usize;
        for ch in payload.chars() {
            if ch == ' ' || ch == '-' {
                continue;
            }
            if !ch.is_ascii() || ch.is_ascii_control() {
                return Err(Error::Char { pos: plen, ch });
            }
            if plen < MAX_LEN {
                tmp.buf[plen] = (ch as u8).to_ascii_uppercase();
            }
            plen += 1;
        }
        if plen == 0 {
            return Err(Error::Empty);
        }
        let k = self.check_len();
        let n = plen + k;
        if !self.lengths().contains(n) || n > MAX_LEN {
            return Err(Error::Length { len: plen, allowed: self.payload_lengths() });
        }
        let cp = self.check_positions(n);
        let mut full = [0u8; MAX_LEN];
        let mut j = 0;
        for (i, slot) in full.iter_mut().enumerate().take(n) {
            if cp.contains(&i) {
                *slot = self.allowed(n, i)[0];
            } else {
                *slot = tmp.buf[j];
                j += 1;
            }
        }
        let mut text = [0u8; MAX_LEN];
        text[..n].copy_from_slice(&full[..n]);
        let s = core::str::from_utf8(&text[..n]).unwrap_or("");
        let mut norm = self.normalize(s).map_err(|e| match e {
            Error::Char { pos, ch } => {
                // report the payload position, not the full-string position
                let before = cp.clone().filter(|&p| p < pos).count();
                Error::Char { pos: pos - before, ch }
            }
            e => e,
        })?;
        self.solve(&mut norm.buf[..n]).ok_or(Error::Unsupported("no check character makes this number valid"))?;
        Ok(norm)
    }

    /// Number of check characters.
    pub const fn check_len(self) -> usize {
        match self {
            Scheme::Mod97_10 | Scheme::Mod661_26 | Scheme::Mod1271_36 | Scheme::Iban => 2,
            _ => 1,
        }
    }

    /// Allowed payload lengths (full length minus check characters).
    pub fn payload_lengths(self) -> Lengths {
        let k = self.check_len();
        match self.lengths() {
            Lengths::Fixed(n) => Lengths::Fixed(n - k),
            Lengths::Range(a, b) => Lengths::Range(a - k, b - k),
        }
    }

    /// Fills the check positions of `s` (a full-length, otherwise valid
    /// string) with the first accepted choice; returns it.
    fn solve(self, s: &mut [u8]) -> Option<Check> {
        let n = s.len();
        let cp = self.check_positions(n);
        let a = cp.start;
        if cp.len() == 1 {
            for &c in self.allowed(n, a) {
                s[a] = c;
                if self.accepts(s) {
                    return Some(Check::new(&s[cp]));
                }
            }
        } else {
            // Two check characters can encode more values than the modulus,
            // so some payloads have two accepted pairs. The standards fix
            // one: MOD 97-10 and IBAN use 98 - (payload * 100 mod 97), i.e.
            // 02..=98; MOD 661-26 and MOD 1271-36 use a value below M.
            let (a0, a1) = (self.allowed(n, a), self.allowed(n, a + 1));
            for (i0, &c0) in a0.iter().enumerate() {
                for (i1, &c1) in a1.iter().enumerate() {
                    let v = i0 * a1.len() + i1;
                    let canonical = match self {
                        Scheme::Mod97_10 | Scheme::Iban => (2..=98).contains(&v),
                        Scheme::Mod661_26 => v < 661,
                        _ => v < 1271,
                    };
                    s[a] = c0;
                    s[a + 1] = c1;
                    if canonical && self.accepts(s) {
                        return Some(Check::new(&s[cp]));
                    }
                }
            }
        }
        None
    }
}

/// One ISO 7064 hybrid MOD M+1,M step on the running sum `s` (0..M).
#[inline]
const fn hybrid(s: u32, v: u32, m: u32) -> u32 {
    let p = (if s == 0 { m } else { s }) * 2 % (m + 1);
    (p + v) % m
}

/// The IBAN check value: the string with its first four characters moved to
/// the end, letters as 10..35, read as a decimal number, mod 97.
fn iban_mod97(s: &[u8]) -> u32 {
    let mut r = 0u32;
    for &c in s[4..].iter().chain(&s[..4]) {
        let v = alnum_value(c);
        r = if v >= 10 { (r * 100 + v) % 97 } else { (r * 10 + v) % 97 };
    }
    r
}

/// The value of `r^e mod m`, for automata that need positional weights.
pub const fn weight(r: u32, e: usize, m: u32) -> u32 {
    pow_mod(r, e, m)
}
