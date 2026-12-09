//! UTS #46 ToASCII with the options the WHATWG URL Standard uses for
//! "domain to ASCII" with `beStrict = false`:
//! CheckHyphens=false, CheckBidi=true, CheckJoiners=true,
//! UseSTD3ASCIIRules=false, Transitional_Processing=false,
//! VerifyDnsLength=false, IgnoreInvalidPunycode=false.
//!
//! Data: Unicode 18.0.0, the version the WPT URL suite is generated from.

use crate::punycode;
use crate::unicode::{bidi_class, ccc, idna_lookup, is_mark, joining_type, nfc, Bidi, IdnaStatus, Joining};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// Why UTS #46 ToASCII failed (the first error found).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdnaError {
    /// A code point is disallowed (or ignored/mapped inside an `xn--` label).
    DisallowedCodePoint(char),
    /// `xn--` label with a non-ASCII code point.
    NonAsciiPunycodeLabel,
    /// `xn--` label whose Punycode does not decode.
    BadPunycode,
    /// `xn--` label that decodes to nothing or to ASCII only.
    PunycodeToAscii,
    /// Decoded label is not in NFC.
    NotNfc,
    /// Decoded label starts with `xn--` or contains U+002E.
    BadDecodedLabel,
    /// Label starts with a combining mark.
    LeadingCombiningMark,
    /// ZWNJ / ZWJ outside the RFC 5892 ContextJ rules.
    ContextJ,
    /// A label of a Bidi domain name breaks RFC 5893 section 2.
    Bidi,
    /// Punycode encoding overflowed.
    EncodeOverflow,
}

impl fmt::Display for IdnaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IdnaError::DisallowedCodePoint(c) => write!(f, "disallowed code point U+{:04X}", *c as u32),
            IdnaError::NonAsciiPunycodeLabel => f.write_str("xn-- label with non-ASCII"),
            IdnaError::BadPunycode => f.write_str("invalid Punycode"),
            IdnaError::PunycodeToAscii => f.write_str("xn-- label decodes to ASCII or nothing"),
            IdnaError::NotNfc => f.write_str("decoded label not in NFC"),
            IdnaError::BadDecodedLabel => f.write_str("decoded label starts with xn-- or contains '.'"),
            IdnaError::LeadingCombiningMark => f.write_str("label starts with a combining mark"),
            IdnaError::ContextJ => f.write_str("ZWNJ/ZWJ not allowed here (ContextJ)"),
            IdnaError::Bidi => f.write_str("label breaks the Bidi rule"),
            IdnaError::EncodeOverflow => f.write_str("Punycode overflow"),
        }
    }
}

fn starts_xn(label: &[char]) -> bool {
    label.len() >= 4 && label[0] == 'x' && label[1] == 'n' && label[2] == '-' && label[3] == '-'
}

fn check_joiners(label: &[char]) -> bool {
    for (i, &c) in label.iter().enumerate() {
        if c != '\u{200C}' && c != '\u{200D}' {
            continue;
        }
        if i > 0 && ccc(label[i - 1]) == 9 {
            continue; // preceded by a virama
        }
        if c == '\u{200D}' {
            return false;
        }
        // (Joining_Type:{L,D})(Joining_Type:T)*‌(Joining_Type:T)*(Joining_Type:{R,D})
        let left = label[..i]
            .iter()
            .rev()
            .map(|&x| joining_type(x))
            .find(|&j| j != Joining::T)
            .is_some_and(|j| j == Joining::L || j == Joining::D);
        let right = label[i + 1..]
            .iter()
            .map(|&x| joining_type(x))
            .find(|&j| j != Joining::T)
            .is_some_and(|j| j == Joining::R || j == Joining::D);
        if !(left && right) {
            return false;
        }
    }
    true
}

fn check_bidi_label(label: &[char]) -> bool {
    use Bidi::*;
    let Some(&first) = label.first() else { return true };
    let rtl = match bidi_class(first) {
        R | AL => true,
        L => false,
        _ => return false,
    };
    let last = label.iter().rev().map(|&c| bidi_class(c)).find(|&b| b != NSM);
    if rtl {
        let (mut en, mut an) = (false, false);
        for &c in label {
            match bidi_class(c) {
                R | AL | ES | CS | ET | ON | BN | NSM => {}
                AN => an = true,
                EN => en = true,
                _ => return false,
            }
        }
        if en && an {
            return false;
        }
        matches!(last, Some(R | AL | EN | AN))
    } else {
        for &c in label {
            if !matches!(bidi_class(c), L | EN | ES | CS | ET | ON | BN | NSM) {
                return false;
            }
        }
        matches!(last, Some(L | EN))
    }
}

/// Validity criteria (UTS #46 section 4.1) except Bidi, for nontransitional processing.
fn validate(label: &[char], decoded: bool) -> Result<(), IdnaError> {
    if decoded {
        if nfc(label) != label {
            return Err(IdnaError::NotNfc);
        }
        if starts_xn(label) || label.contains(&'.') {
            return Err(IdnaError::BadDecodedLabel);
        }
    }
    if let Some(&c) = label.first() {
        if is_mark(c) {
            return Err(IdnaError::LeadingCombiningMark);
        }
    }
    for &c in label {
        match idna_lookup(c).0 {
            IdnaStatus::Valid | IdnaStatus::Deviation => {}
            _ => return Err(IdnaError::DisallowedCodePoint(c)),
        }
    }
    if !check_joiners(label) {
        return Err(IdnaError::ContextJ);
    }
    Ok(())
}

/// UTS #46 processing (map, NFC, break, convert/validate) and ToASCII.
pub fn to_ascii(domain: &str) -> Result<String, IdnaError> {
    // 1. Map
    let mut mapped: Vec<char> = Vec::with_capacity(domain.len());
    for c in domain.chars() {
        match idna_lookup(c) {
            (IdnaStatus::Mapped, m) => mapped.extend(m.chars()),
            (IdnaStatus::Ignored, _) => {}
            _ => mapped.push(c),
        }
    }
    // 2. Normalize
    let norm = nfc(&mapped);
    // 3. Break  4. Convert/Validate
    let mut labels: Vec<Vec<char>> = Vec::new();
    for label in norm.split(|&c| c == '.') {
        if starts_xn(label) {
            if !label.iter().all(char::is_ascii) {
                return Err(IdnaError::NonAsciiPunycodeLabel);
            }
            let dec = punycode::decode(&label[4..]).ok_or(IdnaError::BadPunycode)?;
            if dec.is_empty() || dec.iter().all(char::is_ascii) {
                return Err(IdnaError::PunycodeToAscii);
            }
            validate(&dec, true)?;
            labels.push(dec);
        } else {
            validate(label, false)?;
            labels.push(label.to_vec());
        }
    }
    // CheckBidi over the Bidi domain name
    let is_bidi = labels
        .iter()
        .flatten()
        .any(|&c| matches!(bidi_class(c), Bidi::R | Bidi::AL | Bidi::AN));
    if is_bidi && !labels.iter().all(|l| check_bidi_label(l)) {
        return Err(IdnaError::Bidi);
    }
    // ToASCII: Punycode-encode non-ASCII labels
    let mut out = String::with_capacity(domain.len());
    for (i, label) in labels.iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        if label.iter().all(char::is_ascii) {
            out.extend(label.iter());
        } else {
            out.push_str("xn--");
            punycode::encode(label, &mut out).ok_or(IdnaError::EncodeOverflow)?;
        }
    }
    Ok(out)
}
