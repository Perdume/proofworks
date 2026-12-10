//! IDNA2008 domain name lookup (RFC 5891 section 5) with the RFC 5892 derived
//! property table for Unicode 18.0.0, the CONTEXTJ/CONTEXTO rules and the
//! RFC 5893 Bidi rule.
//!
//! Two input modes:
//! - [`Mapping::Uts46`]: UTS #46 mapping and NFC first (UTS #46 section 4.4,
//!   "Preprocessing for IDNA2008"), as libidn2 and Python's
//!   `idna.encode(s, uts46=True)` do. `Faß.DE` becomes `faß.de`, then validated.
//! - [`Mapping::None`]: the input must already be in IDNA2008 form (lowercase,
//!   NFC), as Python's `idna.encode(s)` and registries require.
//!
//! ASCII labels that are not A-labels must be LDH (`a-z`, `0-9`, `-`, after
//! lowercasing) and follow the hyphen rules, as in Python's `idna`. `xn--`
//! labels must be valid A-labels: they decode, the U-label passes every check,
//! and encoding it again gives the same A-label.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::lookup::range_value;
use crate::nfc;
use crate::props::is_mark;
use crate::punycode;
use crate::rules;
use crate::tables::idna2008 as t;
use crate::uts46;

/// The RFC 5892 derived property ("IDNA2008_Category").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// Protocol valid.
    Pvalid,
    /// Join control: valid in the context of RFC 5892 A.1 / A.2.
    ContextJ,
    /// Valid in the context of RFC 5892 A.3 - A.9.
    ContextO,
    /// Never valid.
    Disallowed,
    /// Not assigned in Unicode 18.0.0.
    Unassigned,
}

/// Derived property of `c` (Unicode 18.0.0).
#[inline]
pub fn category(c: char) -> Category {
    match range_value(&t::CAT_STARTS, &t::CAT_VALUES, c as u32) {
        0 => Category::Pvalid,
        1 => Category::ContextJ,
        2 => Category::ContextO,
        3 => Category::Disallowed,
        _ => Category::Unassigned,
    }
}

/// Input handling before IDNA2008 validation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mapping {
    /// No mapping: the input must already be valid IDNA2008.
    None,
    /// UTS #46 nontransitional mapping + NFC first; disallowed code points fail.
    Uts46,
}

/// IDNA2008 lookup options.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Config {
    /// Input mapping.
    pub mapping: Mapping,
    /// Check the CONTEXTO rules (RFC 5891 section 5.4 makes this optional for lookup).
    pub check_contexto: bool,
    /// Check the RFC 5893 Bidi rule.
    pub check_bidi: bool,
    /// 1-63 bytes per label, at most 253 for the domain (254 with a trailing dot).
    pub verify_dns_length: bool,
}

impl Config {
    /// Python `idna.encode(s, uts46=True)` and libidn2 (`IDN2_NONTRANSITIONAL`).
    pub const MAPPED: Config = Config {
        mapping: Mapping::Uts46,
        check_contexto: true,
        check_bidi: true,
        verify_dns_length: true,
    };
    /// Python `idna.encode(s)`: no mapping.
    pub const STRICT: Config = Config {
        mapping: Mapping::None,
        ..Config::MAPPED
    };
}

/// Why IDNA2008 lookup rejected a domain (the first problem found).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The domain is empty, or has an empty label that is not a trailing root label.
    EmptyLabel,
    /// A label is longer than 63 bytes.
    LabelTooLong,
    /// The domain is longer than 253 bytes.
    DomainTooLong,
    /// UTS #46 mapping found a disallowed code point.
    MappingDisallowed(char),
    /// An `xn--` label whose Punycode does not decode, decodes to nothing or to
    /// ASCII only, or does not re-encode to the same A-label.
    BadALabel,
    /// A U-label is not in NFC.
    NotNfc,
    /// `-` in both the third and fourth position.
    HyphenAt3And4,
    /// Label starts or ends with `-`.
    HyphenAtEdge,
    /// Label starts with a combining mark.
    LeadingMark,
    /// DISALLOWED code point (including uppercase in an unmapped U-label).
    Disallowed(char),
    /// Code point unassigned in Unicode 18.0.0.
    Unassigned(char),
    /// ZWNJ/ZWJ outside its CONTEXTJ context.
    ContextJ(char),
    /// CONTEXTO code point outside its context.
    ContextO(char),
    /// Bidi rule violated; bit `n - 1` is RFC 5893 condition `n`.
    Bidi(u8),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Error::EmptyLabel => f.write_str("empty label"),
            Error::LabelTooLong => f.write_str("label longer than 63 bytes"),
            Error::DomainTooLong => f.write_str("domain longer than 253 bytes"),
            Error::MappingDisallowed(c) => {
                write!(f, "U+{:04X} is disallowed by the UTS #46 mapping", c as u32)
            }
            Error::BadALabel => f.write_str("invalid A-label"),
            Error::NotNfc => f.write_str("label is not NFC"),
            Error::HyphenAt3And4 => f.write_str("hyphens in positions 3 and 4"),
            Error::HyphenAtEdge => f.write_str("label starts or ends with a hyphen"),
            Error::LeadingMark => f.write_str("label starts with a combining mark"),
            Error::Disallowed(c) => write!(f, "U+{:04X} is DISALLOWED in IDNA2008", c as u32),
            Error::Unassigned(c) => write!(f, "U+{:04X} is UNASSIGNED", c as u32),
            Error::ContextJ(c) => write!(f, "U+{:04X} fails its CONTEXTJ rule", c as u32),
            Error::ContextO(c) => write!(f, "U+{:04X} fails its CONTEXTO rule", c as u32),
            Error::Bidi(b) => write!(f, "Bidi rule violated (conditions 0b{b:06b})"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

#[inline]
fn is_dot(c: char) -> bool {
    matches!(c, '.' | '\u{3002}' | '\u{FF0E}' | '\u{FF61}')
}

/// Validates a U-label (RFC 5891 section 5.4) given as code points.
pub fn check_u_label(label: &[char], cfg: &Config) -> Result<(), Error> {
    if label.is_empty() {
        return Err(Error::EmptyLabel);
    }
    let s: String = label.iter().collect();
    if !nfc::is_nfc(&s) {
        return Err(Error::NotNfc);
    }
    let n = label.len();
    if n >= 4 && label[2] == '-' && label[3] == '-' {
        return Err(Error::HyphenAt3And4);
    }
    if label[0] == '-' || label[n - 1] == '-' {
        return Err(Error::HyphenAtEdge);
    }
    if is_mark(label[0]) {
        return Err(Error::LeadingMark);
    }
    let mut contexto = rules::Contexto::default();
    for (i, &c) in label.iter().enumerate() {
        match category(c) {
            Category::Pvalid => {}
            Category::ContextJ => {
                let ok = if c == '\u{200C}' {
                    rules::zwnj_ok(label, i)
                } else {
                    rules::zwj_ok(label, i)
                };
                if !ok {
                    return Err(Error::ContextJ(c));
                }
            }
            Category::ContextO => {
                if cfg.check_contexto && !contexto.ok(label, i) {
                    return Err(Error::ContextO(c));
                }
            }
            Category::Disallowed => return Err(Error::Disallowed(c)),
            Category::Unassigned => return Err(Error::Unassigned(c)),
        }
    }
    if cfg.check_bidi {
        // RFC 5893: the rule applies to every label of a domain that has an RTL
        // label; Python's `idna` and libidn2 apply it per label when the label
        // itself has R, AL or AN. That per-label form is used here.
        if label.iter().any(|&c| rules::is_bidi_char(c)) {
            let b = rules::bidi_rule(label);
            if b != 0 {
                return Err(Error::Bidi(b));
            }
        }
    }
    Ok(())
}

fn ascii_label(label: &[char], cfg: &Config, out: &mut String) -> Result<(), Error> {
    let lower: Vec<char> = label.iter().map(|c| c.to_ascii_lowercase()).collect();
    if lower.len() >= 4 && lower[..4] == ['x', 'n', '-', '-'] {
        // A-label
        let rest: String = lower[4..].iter().collect();
        let u = punycode::decode(&rest).map_err(|_| Error::BadALabel)?;
        if u.is_empty() || u.is_ascii() {
            return Err(Error::BadALabel);
        }
        let uc: Vec<char> = u.chars().collect();
        check_u_label(&uc, cfg)?;
        let again = punycode::encode(&u).map_err(|_| Error::BadALabel)?;
        if again != rest {
            return Err(Error::BadALabel);
        }
        out.push_str("xn--");
        out.push_str(&again);
        return Ok(());
    }
    // NR-LDH label, checked like a U-label (so `_` and `--` at 3-4 fail)
    check_u_label(&lower, cfg)?;
    out.extend(lower.iter());
    Ok(())
}

/// IDNA2008 lookup conversion of a whole domain to its A-label form.
pub fn to_ascii(domain: &str, cfg: &Config) -> Result<String, Error> {
    let chars: Vec<char> = match cfg.mapping {
        Mapping::None => domain.chars().collect(),
        Mapping::Uts46 => {
            let mut v = Vec::with_capacity(domain.len());
            for c in domain.chars() {
                match uts46::status(c) {
                    uts46::Status::Valid | uts46::Status::Deviation(_) => v.push(c),
                    uts46::Status::Ignored => {}
                    uts46::Status::Mapped(s) => v.extend(s.chars()),
                    uts46::Status::MappedChar(m) => v.push(m),
                    uts46::Status::Disallowed => return Err(Error::MappingDisallowed(c)),
                }
            }
            let s: String = v.iter().collect();
            nfc::nfc(&s).chars().collect()
        }
    };
    if chars.is_empty() {
        return Err(Error::EmptyLabel);
    }
    let mut labels: Vec<&[char]> = chars.split(|&c| is_dot(c)).collect();
    let trailing_dot = labels.len() > 1 && labels.last().is_some_and(|l| l.is_empty());
    if trailing_dot {
        labels.pop();
    }
    let mut out = String::with_capacity(chars.len() + 8);
    for (i, label) in labels.iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        if label.is_empty() {
            return Err(Error::EmptyLabel);
        }
        let before = out.len();
        if label.iter().all(|c| c.is_ascii()) {
            ascii_label(label, cfg, &mut out)?;
        } else {
            check_u_label(label, cfg)?;
            out.push_str("xn--");
            punycode::encode_into(label.iter().copied(), &mut out).map_err(|_| Error::BadALabel)?;
        }
        if cfg.verify_dns_length && out.len() - before > 63 {
            return Err(Error::LabelTooLong);
        }
    }
    if cfg.verify_dns_length && out.len() > 253 {
        return Err(Error::DomainTooLong);
    }
    if trailing_dot {
        out.push('.');
    }
    Ok(out)
}
