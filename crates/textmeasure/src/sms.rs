//! SMS: GSM 03.38 or UCS-2, and how many messages (segments) a text takes.
//!
//! A text message is sent in the GSM 7-bit default alphabet (3GPP TS 23.038
//! §6.2.1, 128 characters, plus ten more through the extension table that take
//! two septets each: form feed `^ { } \ [ ~ ] |` and `€`) when every character
//! is in it, and in UCS-2 (UTF-16 code units) otherwise: one emoji, `ç`, a
//! curly quote or a Hangul syllable switches the whole message. One SMS holds
//! 160 septets or 70 UTF-16 units; a longer message is split into segments of
//! 153 septets or 67 units (the rest of the 140 bytes is the 6-byte
//! concatenation header). An escape sequence is never split between segments,
//! nor is a grapheme cluster (an emoji with a skin tone, a flag, a letter with
//! its accent) unless it alone is longer than a segment, in which case it is
//! cut between code points. National language shift tables (Turkish, Spanish,
//! Portuguese, Indian scripts) are not used.
//!
//! Korean carriers do not use this scheme for domestic messages: they count
//! bytes in KS X 1001 / CP949 (SMS up to 90 bytes, LMS up to 2,000); see
//! [`Unit::Cp949`](crate::Unit::Cp949).

use alloc::vec::Vec;

use crate::grapheme::for_each_boundary;

/// Septets of a character in the GSM 7-bit default alphabet: 1 for the basic
/// set, 2 for the extension table (escape + code), `None` if it has neither.
///
/// ```
/// use textmeasure::sms::gsm_septets;
/// assert_eq!(gsm_septets('@'), Some(1));
/// assert_eq!(gsm_septets('€'), Some(2));
/// assert_eq!(gsm_septets('ç'), None); // only the capital Ç is in the table
/// ```
pub fn gsm_septets(c: char) -> Option<u8> {
    match c {
        '\u{0C}' | '^' | '{' | '}' | '\\' | '[' | '~' | ']' | '|' | '€' => Some(2),
        '@' | '£' | '$' | '¥' | 'è' | 'é' | 'ù' | 'ì' | 'ò' | 'Ç' | '\n' | 'Ø' | 'ø' | '\r' | 'Å' | 'å' => {
            Some(1)
        }
        'Δ' | '_' | 'Φ' | 'Γ' | 'Λ' | 'Ω' | 'Π' | 'Ψ' | 'Σ' | 'Θ' | 'Ξ' | 'Æ' | 'æ' | 'ß' | 'É' => {
            Some(1)
        }
        ' ' | '!' | '"' | '#' | '¤' | '%' | '&' | '\'' | '(' | ')' | '*' | '+' | ',' | '-' | '.' | '/' => Some(1),
        '0'..='9' | ':' | ';' | '<' | '=' | '>' | '?' => Some(1),
        '¡' | 'A'..='Z' | 'Ä' | 'Ö' | 'Ñ' | 'Ü' | '§' => Some(1),
        '¿' | 'a'..='z' | 'ä' | 'ö' | 'ñ' | 'ü' | 'à' => Some(1),
        _ => None,
    }
}

/// The encoding a message is sent in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encoding {
    /// GSM 03.38 7-bit default alphabet with the extension table.
    Gsm7,
    /// UCS-2: UTF-16 code units (supplementary characters take two).
    Ucs2,
}

impl Encoding {
    /// `GSM-7` or `UCS-2`.
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Gsm7 => "GSM-7",
            Encoding::Ucs2 => "UCS-2",
        }
    }
}

/// How a text is sent as SMS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sms {
    /// GSM-7 or UCS-2.
    pub encoding: Encoding,
    /// Length in the encoding's unit: septets (extension characters count 2)
    /// or UTF-16 code units.
    pub units: usize,
    /// Number of messages (segments) it is sent as. An empty text is one.
    pub segments: usize,
    /// Units one segment holds: 160 or 70 for a single message, 153 or 67 each
    /// when split.
    pub per_segment: usize,
    /// Units left in the last segment.
    pub remaining: usize,
    /// Byte offset where each segment after the first starts.
    pub splits: Vec<usize>,
    /// Characters that are not in the GSM alphabet (what forces UCS-2), with
    /// their byte offsets, at most one entry per distinct character.
    pub non_gsm: Vec<(usize, char)>,
}

/// GSM-7 or UCS-2, the number of segments, and the characters that force UCS-2.
///
/// ```
/// use textmeasure::sms::{sms, Encoding};
/// let a = sms(&"a".repeat(160));
/// assert_eq!((a.encoding, a.segments), (Encoding::Gsm7, 1));
/// let b = sms(&("a".repeat(159) + "😀")); // one emoji: UCS-2, 161 units
/// assert_eq!((b.encoding, b.units, b.segments), (Encoding::Ucs2, 161, 3));
/// assert_eq!(sms(&"€".repeat(80)).segments, 1); // 160 septets
/// ```
pub fn sms(s: &str) -> Sms {
    let mut non_gsm: Vec<(usize, char)> = Vec::new();
    for (i, c) in s.char_indices() {
        if gsm_septets(c).is_none() && !non_gsm.iter().any(|&(_, d)| d == c) {
            non_gsm.push((i, c));
        }
    }
    let encoding = if non_gsm.is_empty() { Encoding::Gsm7 } else { Encoding::Ucs2 };
    let (single, multi) = match encoding {
        Encoding::Gsm7 => (160, 153),
        Encoding::Ucs2 => (70, 67),
    };
    let cost = |c: char| match encoding {
        Encoding::Gsm7 => gsm_septets(c).unwrap_or(1) as usize,
        Encoding::Ucs2 => c.len_utf16(),
    };
    let units: usize = s.chars().map(cost).sum();
    if units <= single {
        return Sms {
            encoding,
            units,
            segments: 1,
            per_segment: single,
            remaining: single - units,
            splits: Vec::new(),
            non_gsm,
        };
    }
    // Pack whole units (a GSM escape sequence is one unit of 2 septets, a
    // supplementary character one of 2 code units) into segments, keeping
    // grapheme clusters together where a cluster fits in a segment.
    let mut splits = Vec::new();
    let mut used = 0;
    let mut start = 0;
    let mut pieces: Vec<(usize, usize)> = Vec::new(); // (byte, cost) per character
    for_each_boundary(s, |b| {
        let g = &s[start..b];
        let c: usize = g.chars().map(cost).sum();
        if c <= multi {
            if used + c > multi {
                splits.push(start);
                used = 0;
            }
            used += c;
        } else {
            pieces.clear();
            pieces.extend(g.char_indices().map(|(i, ch)| (start + i, cost(ch))));
            for &(at, k) in &pieces {
                if used + k > multi {
                    splits.push(at);
                    used = 0;
                }
                used += k;
            }
        }
        start = b;
    });
    Sms { encoding, units, segments: splits.len() + 1, per_segment: multi, remaining: multi - used, splits, non_gsm }
}
