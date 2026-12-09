//! Which encoding a Korean text file is in, and why.
//!
//! Korean files come in four encodings in practice: UTF-8 (web exports, Google Forms, Macs),
//! UTF-8 with a byte order mark (Excel's "CSV UTF-8"), CP949 (Korean Windows "ANSI": banks,
//! public data portals, older shopping-mall admin pages) and UTF-16 (Excel's "Unicode text").
//! [`detect`] tells them apart and says how sure it is:
//!
//! 1. A byte order mark settles it ([`Confidence::Certain`]).
//! 2. Without one, UTF-16 shows as zero bytes on every other position (ASCII commas, digits
//!    and line breaks have a zero high byte), provided the UTF-16 reading is clean and looks
//!    like text. Hangul-only UTF-16 without a byte order mark is recognised only when neither
//!    UTF-8 nor CP949 reads it convincingly.
//! 3. Only ASCII: every candidate reads it the same ([`Encoding::Ascii`]).
//! 4. Otherwise the file is decoded both as UTF-8 and as CP949. Real CP949 Hangul is almost
//!    never valid UTF-8 (its lead bytes 0xB0..=0xC8 are UTF-8 continuation bytes), and UTF-8
//!    Hangul is almost never valid CP949, so usually exactly one decodes cleanly.
//! 5. When both decode cleanly (short files such as `café` or a single syllable), the two
//!    readings are scored for how much they look like Korean or Latin text, and the answer
//!    is [`Confidence::Medium`] or [`Confidence::Low`] with the other reading attached.
//! 6. When neither decodes cleanly, each line is tried on its own: files where someone
//!    appended CP949 rows to a UTF-8 file (or the reverse) are [`Encoding::Mixed`].
//!    Anything else is damaged, and the reading with fewer errors wins at low confidence.

use alloc::string::String;

use crate::{Decoded, cp949, utf8, utf16};

/// A text encoding [`detect`] can report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encoding {
    /// Only bytes below 0x80: UTF-8, CP949 and ASCII read it the same.
    Ascii,
    /// UTF-8 (with or without a byte order mark, see [`Detection::bom_len`]).
    Utf8,
    /// UTF-16 little endian.
    Utf16Le,
    /// UTF-16 big endian.
    Utf16Be,
    /// CP949 (WHATWG `euc-kr`).
    Cp949,
    /// Some lines UTF-8, others CP949.
    Mixed,
}

impl Encoding {
    /// A short name: `ascii`, `utf-8`, `utf-16le`, `utf-16be`, `cp949`, `mixed`.
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Ascii => "ascii",
            Encoding::Utf8 => "utf-8",
            Encoding::Utf16Le => "utf-16le",
            Encoding::Utf16Be => "utf-16be",
            Encoding::Cp949 => "cp949",
            Encoding::Mixed => "mixed",
        }
    }

    /// Parses a name as [`Encoding::name`] writes it (also `utf8`, `euc-kr`, `ms949`, `ansi`).
    pub fn from_name(name: &str) -> Option<Encoding> {
        let lower: String = name.chars().map(|c| c.to_ascii_lowercase()).collect();
        Some(match lower.as_str() {
            "ascii" | "us-ascii" => Encoding::Ascii,
            "utf-8" | "utf8" | "utf-8-sig" => Encoding::Utf8,
            "utf-16le" | "utf16le" | "utf-16" | "unicode" => Encoding::Utf16Le,
            "utf-16be" | "utf16be" => Encoding::Utf16Be,
            "cp949" | "euc-kr" | "euckr" | "ms949" | "uhc" | "windows-949" | "ansi" => Encoding::Cp949,
            "mixed" => Encoding::Mixed,
            _ => return None,
        })
    }
}

/// How sure [`detect`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Confidence {
    /// Guessing between readings that are both possible.
    Low,
    /// Both readings decode cleanly; the chosen one looks more like real text.
    Medium,
    /// Only one reading decodes cleanly, or the file is plain ASCII.
    High,
    /// A byte order mark says so.
    Certain,
}

/// Why [`detect`] chose its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// No bytes.
    Empty,
    /// A byte order mark.
    Bom,
    /// Only ASCII bytes.
    AsciiOnly,
    /// Valid UTF-8 with this many non-ASCII characters, and not valid CP949.
    Utf8 {
        /// Non-ASCII characters.
        multibyte: usize,
    },
    /// Not valid UTF-8; valid CP949 with this many Hangul syllables (`rare` of them outside
    /// KS X 1001, which real text seldom uses and misread bytes often do).
    Cp949 {
        /// Hangul syllables.
        hangul: usize,
        /// Of which outside KS X 1001.
        rare: usize,
    },
    /// Both decode cleanly; the chosen reading scored higher.
    BothValid {
        /// Score of the UTF-8 reading.
        utf8_score: i32,
        /// Score of the CP949 reading.
        cp949_score: i32,
    },
    /// No byte order mark, but read as UTF-16 the text is clean and plausible: zero high
    /// bytes from ASCII (`zeros`), or, without any, mostly Hangul where UTF-8 and CP949 fail.
    Utf16 {
        /// Two-byte units whose high byte is zero.
        zeros: usize,
        /// Share of characters that are ASCII text, KS X 1001 Hangul or CJK punctuation, per mille.
        plausible_permille: u32,
    },
    /// Neither decodes as a whole, but every line decodes as one or the other.
    MixedLines {
        /// Lines read as UTF-8.
        utf8_lines: usize,
        /// Lines read as CP949.
        cp949_lines: usize,
    },
    /// Neither decodes cleanly; the reading with fewer errors was chosen.
    Damaged {
        /// Errors reading as UTF-8.
        utf8_errors: usize,
        /// Errors reading as CP949.
        cp949_errors: usize,
    },
}

/// The answer of [`detect`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Detection {
    /// The encoding.
    pub encoding: Encoding,
    /// Length of the byte order mark at the start (0, 2 or 3).
    pub bom_len: usize,
    /// How sure.
    pub confidence: Confidence,
    /// Why.
    pub reason: Reason,
    /// Characters that will come out as U+FFFD when decoded as [`Detection::encoding`].
    pub errors: usize,
    /// The other reading that was possible, for [`Confidence::Medium`] and below.
    pub alternative: Option<Encoding>,
}

impl Detection {
    fn new(encoding: Encoding, confidence: Confidence, reason: Reason) -> Detection {
        Detection { encoding, bom_len: 0, confidence, reason, errors: 0, alternative: None }
    }
}

/// How plausible `text` is as Korean or Latin-script office text. Each non-ASCII character
/// scores, in tenths: KS X 1001 Hangul +20, other Hangul +10, Hangul next to an ASCII letter
/// −15; Latin-1 letters +5, +15 more next to an ASCII letter; CJK ideographs, CJK and general
/// punctuation, full-width forms, Hangul jamo +5; C1 controls and U+FFFD −50; private use −30.
pub fn plausibility(text: &str) -> i32 {
    let chars: alloc::vec::Vec<char> = text.chars().collect();
    let mut score = 0i32;
    for (i, &c) in chars.iter().enumerate() {
        let cp = c as u32;
        if cp < 0x80 {
            continue;
        }
        let near_letter =
            (i > 0 && chars[i - 1].is_ascii_alphabetic()) || chars.get(i + 1).is_some_and(|n| n.is_ascii_alphabetic());
        score += match cp {
            0x80..=0x9F => -50,
            0xAC00..=0xD7A3 => {
                let base = if cp949::is_ksx1001(c) { 20 } else { 10 };
                if near_letter { base - 15 } else { base }
            }
            0xC0..=0xFF if cp != 0xD7 && cp != 0xF7 => {
                if near_letter {
                    20
                } else {
                    5
                }
            }
            0x1100..=0x11FF | 0x3130..=0x318F => 5,
            0x2000..=0x206F | 0x3000..=0x303F | 0xFF00..=0xFFEF => 5,
            0x4E00..=0x9FFF | 0xF900..=0xFAFF => 5,
            0xE000..=0xF8FF => -30,
            0xFFFD => -50,
            _ => 0,
        };
    }
    score
}

/// Per mille of `text` that is ASCII text, Hangul (only KS X 1001 if `strict`), Hangul jamo,
/// CJK punctuation (and, unless `strict`, CJK ideographs).
fn common_permille(text: &str, strict: bool) -> u32 {
    let mut total = 0u32;
    let mut good = 0u32;
    for c in text.chars() {
        total += 1;
        let ok = match c as u32 {
            0x09 | 0x0A | 0x0D | 0x20..=0x7E => true,
            0xAC00..=0xD7A3 => !strict || cp949::is_ksx1001(c),
            0x4E00..=0x9FFF => !strict,
            0x3000..=0x303F | 0x3131..=0x318E | 0xFF01..=0xFF5E | 0x2018..=0x201D | 0xB7 => true,
            _ => false,
        };
        good += ok as u32;
    }
    (good * 1000).checked_div(total).unwrap_or(0)
}

/// The better UTF-16 reading of (the first 1 MiB of) `bytes`, if it decodes without errors:
/// (encoding, units with a zero high byte, plausibility per mille). A reading is dropped when
/// more zero bytes sit on the low side (that is the other byte order, or binary data) or when
/// it contains U+0000. Without zero high bytes only KS X 1001 Hangul counts as plausible.
fn utf16_candidate(bytes: &[u8]) -> Option<(Encoding, usize, u32)> {
    if bytes.len() < 2 || bytes.len() % 2 != 0 {
        return None;
    }
    let sample = &bytes[..bytes.len().min(1 << 20)];
    let mut best: Option<(Encoding, usize, u32)> = None;
    for (enc, endian, hi) in [(Encoding::Utf16Le, utf16::Endian::Little, 1), (Encoding::Utf16Be, utf16::Endian::Big, 0)]
    {
        let (mut z_hi, mut z_lo) = (0usize, 0usize);
        for pair in sample.chunks_exact(2) {
            z_hi += (pair[hi] == 0 && pair[1 - hi] != 0) as usize;
            z_lo += (pair[1 - hi] == 0) as usize;
        }
        if z_lo > z_hi {
            continue;
        }
        let d = utf16::decode(sample, endian);
        if d.errors != 0 || d.text.contains('\0') {
            continue;
        }
        let p = common_permille(&d.text, z_hi == 0);
        if best.is_none_or(|b| (z_hi, p) > (b.1, b.2)) {
            best = Some((enc, z_hi, p));
        }
    }
    best
}

fn utf16_detection(enc: Encoding, zeros: usize, permille: u32, confidence: Confidence) -> Detection {
    Detection::new(enc, confidence, Reason::Utf16 { zeros, plausible_permille: permille })
}

/// Errors of a decode, ignoring a single incomplete sequence cut off at the very end.
fn errors_ignoring_tail(d: &Decoded, len: usize, tail: usize) -> usize {
    match d.first_error {
        Some(at) if d.errors == 1 && at + tail >= len => 0,
        _ => d.errors,
    }
}

fn utf8_tail_cut(bytes: &[u8]) -> bool {
    // A lead byte in the last three bytes whose sequence runs past the end.
    for back in 1..=3.min(bytes.len()) {
        let b = bytes[bytes.len() - back];
        let need = match b {
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            0x80..=0xBF => continue,
            _ => return false,
        };
        return need > back;
    }
    false
}

/// Decides the encoding of `bytes`. See the module documentation for the rules.
pub fn detect(bytes: &[u8]) -> Detection {
    if bytes.is_empty() {
        return Detection::new(Encoding::Ascii, Confidence::High, Reason::Empty);
    }
    for (bom, enc) in
        [(utf8::BOM, Encoding::Utf8), (&b"\xFF\xFE"[..], Encoding::Utf16Le), (&b"\xFE\xFF"[..], Encoding::Utf16Be)]
    {
        if bytes.starts_with(bom) {
            let mut d = Detection::new(enc, Confidence::Certain, Reason::Bom);
            d.bom_len = bom.len();
            d.errors = decode_as(bytes, enc).errors;
            if d.errors > 0 {
                d.confidence = Confidence::High;
            }
            return d;
        }
    }
    // UTF-16 shows itself through zero high bytes (ASCII commas, digits, line breaks). Text in
    // the ASCII-compatible encodings has no zero bytes at all.
    let u16c = utf16_candidate(bytes);
    if let Some((enc, zeros, p)) = u16c {
        if zeros > 0 && p >= 900 {
            let confidence = if zeros >= 4 { Confidence::High } else { Confidence::Medium };
            let mut d = utf16_detection(enc, zeros, p, confidence);
            d.errors = decode_as(bytes, enc).errors;
            return d;
        }
    }
    if bytes.is_ascii() {
        return Detection::new(Encoding::Ascii, Confidence::High, Reason::AsciiOnly);
    }
    let u = utf8::decode(bytes);
    let c = cp949::decode(bytes);
    let u_err = if utf8_tail_cut(bytes) { errors_ignoring_tail(&u, bytes.len(), 3) } else { u.errors };
    let c_err = errors_ignoring_tail(&c, bytes.len(), 1);
    let hangul_stats = |t: &str| {
        let mut hangul = 0;
        let mut rare = 0;
        for ch in t.chars() {
            if ('\u{AC00}'..='\u{D7A3}').contains(&ch) {
                hangul += 1;
                if !cp949::is_ksx1001(ch) {
                    rare += 1;
                }
            }
        }
        (hangul, rare)
    };
    match (u_err == 0, c_err == 0) {
        (true, false) => {
            let mut d = Detection::new(
                Encoding::Utf8,
                Confidence::High,
                Reason::Utf8 { multibyte: utf8::multibyte_chars(&u.text) },
            );
            d.errors = u.errors;
            d
        }
        (false, true) => {
            let (hangul, rare) = hangul_stats(&c.text);
            let non_ascii = c.text.chars().filter(|ch| !ch.is_ascii()).count();
            // Real CP949 text is mostly KS X 1001 Hangul; Latin-1 or Shift_JIS bytes misread as
            // CP949 come out as rare syllables and hanja.
            let good = hangul - rare;
            let confidence = if good * 10 >= non_ascii * 6 {
                Confidence::High
            } else if good * 10 >= non_ascii * 3 {
                Confidence::Medium
            } else {
                Confidence::Low
            };
            if confidence < Confidence::High {
                // Hangul-only UTF-16 without a byte order mark can pass as CP949 by chance.
                if let Some((enc, zeros, p)) = u16c {
                    if bytes.len() >= 8 && p >= 950 && p as usize * non_ascii > good * 1000 {
                        let mut d = utf16_detection(enc, zeros, p, Confidence::Medium);
                        d.alternative = Some(Encoding::Cp949);
                        return d;
                    }
                }
            }
            let mut d = Detection::new(Encoding::Cp949, confidence, Reason::Cp949 { hangul, rare });
            d.errors = c.errors;
            if confidence < Confidence::High {
                d.alternative = Some(Encoding::Utf8);
            }
            d
        }
        (true, true) => {
            let us = plausibility(&u.text);
            let cs = plausibility(&c.text);
            let (enc, alt) =
                if cs > us { (Encoding::Cp949, Encoding::Utf8) } else { (Encoding::Utf8, Encoding::Cp949) };
            let confidence = if (us - cs).abs() >= 30 { Confidence::Medium } else { Confidence::Low };
            let mut d = Detection::new(enc, confidence, Reason::BothValid { utf8_score: us, cp949_score: cs });
            d.alternative = Some(alt);
            d.errors = if enc == Encoding::Utf8 { u.errors } else { c.errors };
            d
        }
        (false, false) => {
            if let Some((enc, zeros, p)) = u16c {
                if bytes.len() >= 8 && p >= 950 {
                    return utf16_detection(enc, zeros, p, Confidence::Medium);
                }
            }
            let (mut u_lines, mut c_lines, mut bad) = (0usize, 0usize, 0usize);
            for line in bytes.split(|&b| b == b'\n') {
                if line.is_ascii() {
                    continue;
                }
                if core::str::from_utf8(line).is_ok() {
                    u_lines += 1;
                } else if cp949::decode(line).errors == 0 {
                    c_lines += 1;
                } else {
                    bad += 1;
                }
            }
            if bad == 0 && u_lines > 0 && c_lines > 0 {
                let mut d = Detection::new(
                    Encoding::Mixed,
                    Confidence::High,
                    Reason::MixedLines { utf8_lines: u_lines, cp949_lines: c_lines },
                );
                d.alternative = Some(if u_lines >= c_lines { Encoding::Utf8 } else { Encoding::Cp949 });
                return d;
            }
            let reason = Reason::Damaged { utf8_errors: u.errors, cp949_errors: c.errors };
            let (enc, alt, errors) = if u.errors <= c.errors {
                (Encoding::Utf8, Encoding::Cp949, u.errors)
            } else {
                (Encoding::Cp949, Encoding::Utf8, c.errors)
            };
            let mut d = Detection::new(enc, Confidence::Low, reason);
            d.alternative = Some(alt);
            d.errors = errors;
            d
        }
    }
}

/// Decodes `bytes` as `encoding`, skipping that encoding's byte order mark if present.
/// [`Encoding::Mixed`] decodes each line as UTF-8 if it is valid UTF-8, else as CP949.
pub fn decode_as(bytes: &[u8], encoding: Encoding) -> Decoded {
    match encoding {
        Encoding::Ascii | Encoding::Utf8 => utf8::decode(bytes.strip_prefix(utf8::BOM).unwrap_or(bytes)),
        Encoding::Utf16Le => utf16::decode(bytes.strip_prefix(b"\xFF\xFE").unwrap_or(bytes), utf16::Endian::Little),
        Encoding::Utf16Be => utf16::decode(bytes.strip_prefix(b"\xFE\xFF").unwrap_or(bytes), utf16::Endian::Big),
        Encoding::Cp949 => cp949::decode(bytes),
        Encoding::Mixed => {
            let bytes = bytes.strip_prefix(utf8::BOM).unwrap_or(bytes);
            let mut out = Decoded { text: String::with_capacity(bytes.len()), ..Decoded::default() };
            let mut offset = 0;
            for (i, line) in bytes.split(|&b| b == b'\n').enumerate() {
                if i > 0 {
                    out.text.push('\n');
                    offset += 1;
                }
                let d = match core::str::from_utf8(line) {
                    Ok(s) => Decoded { text: String::from(s), ..Decoded::default() },
                    Err(_) => cp949::decode(line),
                };
                out.text.push_str(&d.text);
                if let Some(at) = d.first_error {
                    out.first_error.get_or_insert(offset + at);
                }
                out.errors += d.errors;
                offset += line.len();
            }
            out
        }
    }
}

/// [`detect`] and then [`decode_as`].
pub fn decode_auto(bytes: &[u8]) -> (Detection, Decoded) {
    let d = detect(bytes);
    let text = decode_as(bytes, d.encoding);
    (d, text)
}
