//! IDNA2003: RFC 3490 ToASCII with the nameprep profile (RFC 3491) of
//! stringprep (RFC 3454), on Unicode 3.2.0.
//!
//! This is what Python's built-in `"idna"` codec (`"faß.de".encode("idna")`),
//! Java's `java.net.IDN.toASCII`, and GNU libidn (1.x) compute. Defaults match
//! those: `AllowUnassigned = true` (query strings), `UseSTD3ASCIIRules = false`.
//!
//! As in RFC 3490 section 4.1 step 1, an all-ASCII label skips nameprep and is
//! returned unchanged (case included); DNS compares ASCII case-insensitively.
//! Labels are split at U+002E, U+3002, U+FF0E and U+FF61 *before* nameprep,
//! so a code point that nameprep maps to U+002E (such as U+2024 ONE DOT
//! LEADER) puts a dot inside a label, and the ASCII result has more labels than
//! the input showed.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::lookup::{in_set, pool_str};
use crate::nfc::{U32, hangul_decompose, reorder_and_compose};
use crate::punycode;
use crate::tables::idna2003 as t;

/// RFC 3490 flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Config {
    /// Allow code points unassigned in Unicode 3.2 (table A.1). `true` for
    /// queries, which is what every lookup implementation uses.
    pub allow_unassigned: bool,
    /// Only LDH ASCII (letters, digits, hyphen; no leading/trailing hyphen).
    pub use_std3_ascii_rules: bool,
}

impl Config {
    /// Python's codec, Java's `IDN.toASCII(s)`, libidn's default lookup.
    pub const LOOKUP: Config = Config {
        allow_unassigned: true,
        use_std3_ascii_rules: false,
    };
}

impl Default for Config {
    fn default() -> Self {
        Config::LOOKUP
    }
}

/// Why IDNA2003 ToASCII failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A label is empty (other than a trailing root label) or longer than 63 bytes.
    LabelLength,
    /// Nameprep: a prohibited code point (tables C.1.2, C.2.2, C.3 - C.9).
    Prohibited(char),
    /// Nameprep: a code point unassigned in Unicode 3.2, with `allow_unassigned = false`.
    Unassigned(char),
    /// Nameprep: RandALCat and LCat in the same label (RFC 3454 section 6, 2).
    BidiMixed,
    /// Nameprep: a label with RandALCat must start and end with RandALCat (section 6, 3).
    BidiEdge,
    /// The nameprepped label is not ASCII but starts with the ACE prefix `xn--`.
    AcePrefix,
    /// UseSTD3ASCIIRules: non-LDH ASCII, or a leading/trailing hyphen.
    Std3,
    /// Punycode overflow.
    Punycode,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Error::LabelLength => f.write_str("label empty or longer than 63 bytes"),
            Error::Prohibited(c) => write!(f, "U+{:04X} is prohibited by nameprep", c as u32),
            Error::Unassigned(c) => write!(f, "U+{:04X} is unassigned in Unicode 3.2", c as u32),
            Error::BidiMixed => f.write_str("RandALCat and LCat in one label"),
            Error::BidiEdge => f.write_str("RandALCat label must start and end with RandALCat"),
            Error::AcePrefix => f.write_str("label starts with the ACE prefix"),
            Error::Std3 => f.write_str("STD3 ASCII rules violated"),
            Error::Punycode => f.write_str("Punycode overflow"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// The nameprep mapping of one code point composed with its Unicode 3.2
/// compatibility decomposition: `NFKD(B.2(c))`, or nothing for table B.1.
fn map_decompose(c: char, out: &mut Vec<char>) {
    let cp = c as u32;
    if cp < 0x80 {
        out.push(c.to_ascii_lowercase());
        return;
    }
    if hangul_decompose(cp, out) {
        return;
    }
    match t::MAP_CP.binary_search(&cp) {
        Ok(i) => {
            let loc = t::MAP_LOC[i];
            out.extend(pool_str(t::MAP_POOL, (loc >> 8) as usize, (loc & 0xFF) as usize).chars());
        }
        Err(_) => out.push(c),
    }
}

/// Nameprep (RFC 3491) of one label: map (B.1, B.2), NFKC (Unicode 3.2),
/// prohibit, check bidi, check unassigned.
pub fn nameprep(label: &str, cfg: &Config) -> Result<String, Error> {
    if !cfg.allow_unassigned {
        if let Some(c) = label.chars().find(|&c| in_set(&t::UNASSIGNED32, c as u32)) {
            return Err(Error::Unassigned(c));
        }
    }
    let mut buf: Vec<char> = Vec::with_capacity(label.len());
    for c in label.chars() {
        map_decompose(c, &mut buf);
    }
    reorder_and_compose::<U32>(&mut buf);
    if let Some(&c) = buf.iter().find(|&&c| in_set(&t::PROHIBITED, c as u32)) {
        return Err(Error::Prohibited(c));
    }
    let randal = |c: char| in_set(&t::RANDAL, c as u32);
    if buf.iter().any(|&c| randal(c)) {
        if buf.iter().any(|&c| in_set(&t::LCAT, c as u32)) {
            return Err(Error::BidiMixed);
        }
        if !randal(buf[0]) || !randal(buf[buf.len() - 1]) {
            return Err(Error::BidiEdge);
        }
    }
    Ok(buf.into_iter().collect())
}

fn std3_ok(label: &str) -> bool {
    label
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}

/// RFC 3490 ToASCII of one label.
pub fn label_to_ascii(label: &str, cfg: &Config) -> Result<String, Error> {
    let prepped;
    let label = if label.is_ascii() {
        label
    } else {
        prepped = nameprep(label, cfg)?;
        &prepped
    };
    if cfg.use_std3_ascii_rules && label.is_ascii() && !std3_ok(label) {
        return Err(Error::Std3);
    }
    let out = if label.is_ascii() {
        String::from(label)
    } else {
        if label.len() >= 4 && label.as_bytes()[..4].eq_ignore_ascii_case(b"xn--") {
            return Err(Error::AcePrefix);
        }
        let mut s = String::from("xn--");
        punycode::encode_into(label.chars(), &mut s).map_err(|_| Error::Punycode)?;
        s
    };
    if out.is_empty() || out.len() > 63 {
        return Err(Error::LabelLength);
    }
    Ok(out)
}

/// RFC 3490 ToASCII of a domain: split at the four IDNA2003 label separators,
/// convert each label, join with U+002E. A trailing separator is kept as a
/// trailing dot.
pub fn to_ascii(domain: &str, cfg: &Config) -> Result<String, Error> {
    let mut labels: Vec<&str> = domain
        .split(['.', '\u{3002}', '\u{FF0E}', '\u{FF61}'])
        .collect();
    let trailing_dot = labels.len() > 1 && labels.last() == Some(&"");
    if trailing_dot {
        labels.pop();
    }
    let mut out = String::with_capacity(domain.len() + 8);
    for (i, label) in labels.iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        out.push_str(&label_to_ascii(label, cfg)?);
    }
    if trailing_dot {
        out.push('.');
    }
    Ok(out)
}
