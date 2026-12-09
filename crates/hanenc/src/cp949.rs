//! CP949 ("Unified Hangul Code", Windows code page 949), the encoding Korean Windows uses for
//! "ANSI" text and that browsers call `euc-kr`.
//!
//! Decoding follows the WHATWG Encoding Standard `euc-kr` decoder exactly, including where
//! errors go: a lead byte followed by an ASCII byte that does not complete a character gives
//! U+FFFD and then the ASCII character. The table is WHATWG `index-euc-kr`, which agrees with
//! Microsoft's CP949.TXT and Python's `cp949` on all 17,048 two-byte codes (checked by
//! `make verify-full`).
//!
//! Encoding never fails silently: [`encode`] returns every character that CP949 cannot hold
//! (emoji, `—`, `•`, `✔`, `⑳`, accented Latin letters, …) with the replacement it chose under
//! the caller's [`Fallback`]. This is what "save as ANSI" in Notepad does not tell you.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Decoded;
use crate::normalize;
use crate::tables::cp949 as t;

/// The character a two-byte code stands for, if any.
pub fn decode_pair(lead: u8, trail: u8) -> Option<char> {
    if !(0x81..=0xFE).contains(&lead) || !(0x41..=0xFE).contains(&trail) {
        return None;
    }
    let p = (lead as usize - 0x81) * 190 + (trail as usize - 0x41);
    match t::DECODE[p] {
        0 => None,
        cp => char::from_u32(cp as u32),
    }
}

/// Decodes `bytes` as the WHATWG `euc-kr` decoder does, replacing each error with U+FFFD.
pub fn decode(bytes: &[u8]) -> Decoded {
    let mut out = Decoded { text: String::with_capacity(bytes.len() + bytes.len() / 2), ..Decoded::default() };
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            out.text.push(b as char);
            i += 1;
            continue;
        }
        if !(0x81..=0xFE).contains(&b) {
            out.error_at(i);
            i += 1;
            continue;
        }
        let Some(&trail) = bytes.get(i + 1) else {
            out.error_at(i);
            break;
        };
        match decode_pair(b, trail) {
            Some(c) => {
                out.text.push(c);
                i += 2;
            }
            None => {
                out.error_at(i);
                // An ASCII trail byte is given back and read on its own; any other is consumed.
                i += if trail < 0x80 { 1 } else { 2 };
            }
        }
    }
    out
}

/// Decodes `bytes`, failing at the byte offset of the first malformed sequence.
pub fn decode_strict(bytes: &[u8]) -> Result<String, usize> {
    let d = decode(bytes);
    match d.first_error {
        None => Ok(d.text),
        Some(at) => Err(at),
    }
}

/// The WHATWG index pointer of `c` (`(lead - 0x81) * 190 + trail - 0x41`), if CP949 has it.
/// ASCII has no pointer: it is written as itself.
pub fn pointer(c: char) -> Option<u16> {
    let cp = c as u32;
    if (0xAC00..=0xD7A3).contains(&cp) {
        return Some(t::ENC_HANGUL[(cp - 0xAC00) as usize]);
    }
    if cp > 0xFFFF {
        return None;
    }
    t::ENC_OTHER_CP.binary_search(&(cp as u16)).ok().map(|i| t::ENC_OTHER_PTR[i])
}

/// The bytes of `c` in CP949: one byte for ASCII, two otherwise. `None` if CP949 has no code.
pub fn encode_char(c: char) -> Option<([u8; 2], usize)> {
    if c.is_ascii() {
        return Some(([c as u8, 0], 1));
    }
    let p = pointer(c)?;
    Some(([(p / 190 + 0x81) as u8, (p % 190 + 0x41) as u8], 2))
}

/// Whether CP949 can hold `c`.
pub fn can_encode(c: char) -> bool {
    c.is_ascii() || pointer(c).is_some()
}

/// Whether `c` is ASCII or in KS X 1001 (classic EUC-KR, lead and trail bytes 0xA1..=0xFE).
///
/// CP949 extends KS X 1001 with the 8,822 Hangul syllables it lacks (for example `똠`, `햏`,
/// `뷁`). Some old systems accept only KS X 1001 and break on those.
pub fn is_ksx1001(c: char) -> bool {
    match encode_char(c) {
        Some((_, 1)) => true,
        Some((b, _)) => b[0] >= 0xA1 && b[1] >= 0xA1,
        None => false,
    }
}

/// What [`encode`] writes for a character CP949 cannot hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fallback {
    /// `?`, the way Windows "save as ANSI" does (but reported).
    Question,
    /// Nothing.
    Drop,
    /// A look-alike CP949 can hold (`—`→`-`, `•`→`·`, `✔`→`√`, `⑳`→`20`, `é`→`e`, NFD Hangul
    /// composed), invisible format characters dropped, otherwise `?`. See [`similar`].
    Similar,
    /// An HTML numeric character reference, `&#128512;`.
    NumericRef,
}

/// One run of text CP949 cannot hold, and what was written instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unmappable {
    /// Byte offset of the run in the input string.
    pub offset: usize,
    /// The run as written: a character with the marks and selectors that belong to it.
    pub text: String,
    /// What was written instead (before encoding).
    pub replacement: String,
}

/// The output of [`encode`].
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Encoded {
    /// The CP949 bytes.
    pub bytes: Vec<u8>,
    /// Every run that CP949 could not hold, in input order.
    pub unmappable: Vec<Unmappable>,
}

/// Characters that stay with the one before them (combining marks, Hangul vowel and final
/// jamo, variation selectors, emoji modifiers and tags, keycap, and the character after a ZWJ).
fn extends(c: char) -> bool {
    let cp = c as u32;
    matches!(cp,
        0x1160..=0x11FF | 0xD7B0..=0xD7FF | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF
        | 0x1F3FB..=0x1F3FF | 0x20E3 | 0xE0020..=0xE007F | 0x200D)
        || (cp >= 0x300 && normalize::ccc(c) != 0)
}

/// Splits `s` at the start of each cluster (a character and what [`extends`] it).
fn clusters(s: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut rest = s.char_indices().peekable();
    core::iter::from_fn(move || {
        let (start, _) = rest.next()?;
        let mut zwj = false;
        while let Some(&(_, c)) = rest.peek() {
            if extends(c) || zwj {
                zwj = c == '\u{200D}';
                rest.next();
            } else {
                break;
            }
        }
        let end = rest.peek().map_or(s.len(), |&(i, _)| i);
        Some((start, &s[start..end]))
    })
}

fn encodable(s: &str) -> bool {
    s.chars().all(can_encode)
}

/// Format characters that carry no visible content.
fn invisible(c: char) -> bool {
    matches!(c as u32,
        0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x2064 | 0xFEFF | 0xFE00..=0xFE0F
        | 0xE0000..=0xE007F | 0xE0100..=0xE01EF | 0x1F3FB..=0x1F3FF)
}

/// Hand-picked look-alikes that CP949 has, for symbols common in Korean office text.
fn lookalike(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{2010}'..='\u{2014}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' => "-",
        '\u{2022}' | '\u{2027}' | '\u{2219}' | '\u{22C5}' | '\u{30FB}' | '\u{FF65}' => "·",
        '\u{2713}' | '\u{2714}' | '\u{2705}' | '\u{2611}' | '\u{1F5F8}' => "√",
        '\u{2715}'..='\u{2718}' | '\u{274C}' | '\u{274E}' | '\u{2612}' => "×",
        '\u{20A9}' => "￦",
        '\u{301C}' | '\u{223C}' => "~",
        '\u{2B50}' | '\u{2B51}' | '\u{1F31F}' => "☆",
        '\u{2764}'
        | '\u{1F494}'
        | '\u{1F5A4}'
        | '\u{1F90D}'
        | '\u{1F90E}'
        | '\u{1F9E1}'
        | '\u{1F49B}'..='\u{1F49F}' => "♡",
        '\u{25B6}' | '\u{27A1}' | '\u{2794}' | '\u{279C}' | '\u{27A4}' => "→",
        '\u{25C0}' | '\u{2B05}' => "←",
        '\u{2B06}' => "↑",
        '\u{2B07}' => "↓",
        '\u{2757}' | '\u{2755}' => "!",
        '\u{2753}' | '\u{2754}' => "?",
        '\u{1F4DE}' | '\u{260E}' => "☎",
        _ => return None,
    })
}

/// The look-alike [`Fallback::Similar`] writes for `text` (a character with its marks), or
/// `None` if there is none and `?` would be written.
///
/// In order: the NFC form if CP949 holds it (NFD Hangul from a Mac becomes the syllable); a
/// hand-picked look-alike for the first character; the NFKC form (`⑳`→`20`, `ﬁ`→`fi`); the
/// base letters without their accents (`é`→`e`); nothing, for invisible format characters.
pub fn similar(text: &str) -> Option<String> {
    let composed = normalize::nfc(text);
    if encodable(&composed) {
        return Some(composed);
    }
    let mut chars = composed.chars();
    if let Some(first) = chars.next() {
        if let Some(l) = lookalike(first) {
            // Keep whatever after the first character CP949 holds.
            let mut out = String::from(l);
            out.extend(chars.filter(|&c| can_encode(c) && !extends(c)));
            return Some(out);
        }
    }
    let compat = normalize::nfkc(text);
    if !compat.is_empty() && encodable(&compat) {
        return Some(compat);
    }
    let bare: String = normalize::nfkd(text).chars().filter(|&c| normalize::ccc(c) == 0 && !invisible(c)).collect();
    if !bare.is_empty() && bare.chars().all(|c| can_encode(c) && !extends(c)) {
        return Some(bare);
    }
    if text.chars().all(invisible) {
        return Some(String::new());
    }
    None
}

/// Encodes `s` to CP949. Characters CP949 cannot hold are replaced as `fallback` says and
/// listed in [`Encoded::unmappable`]; nothing is lost without being reported.
pub fn encode(s: &str, fallback: Fallback) -> Encoded {
    let mut out = Encoded { bytes: Vec::with_capacity(s.len()), unmappable: Vec::new() };
    let mut rest = s;
    let mut base = 0;
    // Fast path: runs CP949 holds character by character.
    while !rest.is_empty() {
        let mut stop = rest.len();
        for (i, c) in rest.char_indices() {
            match encode_char(c) {
                Some((b, n)) if !rest[i + c.len_utf8()..].starts_with(|n: char| extends(n) && !can_encode(n)) => {
                    out.bytes.extend_from_slice(&b[..n])
                }
                _ => {
                    stop = i;
                    break;
                }
            }
        }
        if stop == rest.len() {
            break;
        }
        // Slow path: the cluster that starts here.
        let (_, cl) = clusters(&rest[stop..]).next().unwrap_or((0, &rest[stop..]));
        if encodable(cl) {
            for c in cl.chars() {
                if let Some((b, n)) = encode_char(c) {
                    out.bytes.extend_from_slice(&b[..n]);
                }
            }
        } else {
            let replacement = match fallback {
                Fallback::Question => String::from("?"),
                Fallback::Drop => String::new(),
                Fallback::Similar => similar(cl).unwrap_or_else(|| String::from("?")),
                Fallback::NumericRef => cl.chars().map(|c| format!("&#{};", c as u32)).collect(),
            };
            for c in replacement.chars() {
                if let Some((b, n)) = encode_char(c) {
                    out.bytes.extend_from_slice(&b[..n]);
                }
            }
            out.unmappable.push(Unmappable { offset: base + stop, text: String::from(cl), replacement });
        }
        let used = stop + cl.len();
        base += used;
        rest = &rest[used..];
    }
    out
}

/// Byte offsets and clusters of `s` that CP949 cannot hold (what [`encode`] would report).
pub fn unmappable(s: &str) -> Vec<(usize, &str)> {
    if s.chars().all(can_encode) {
        return Vec::new();
    }
    clusters(s).filter(|(_, cl)| !encodable(cl)).collect()
}

/// Number of two-byte codes CP949 maps (17,048).
pub const MAPPED_CODES: usize = t::MAPPED;
