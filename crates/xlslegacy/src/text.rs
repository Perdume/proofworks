//! Character sets of old spreadsheets: CP949 (`euc-kr`, `ks_c_5601-1987`), windows-1252,
//! UTF-8 and UTF-16, and how an HTML or XML file says which one it uses.
//!
//! CP949 decoding follows the WHATWG Encoding Standard `euc-kr` decoder, errors included:
//! a lead byte followed by an ASCII byte that completes no character gives U+FFFD and then
//! the ASCII character. The tables in `tables/` hold the 8,836 KS X 1001 codes and which
//! of the 11,172 Hangul syllables KS X 1001 has; the other 8,822 syllables are the UHC
//! extension, laid out in code point order, so they need no table
//! (`research/xlslegacy/gen_cp949.py` writes the tables; the tests compare every two-byte
//! code with the workspace's `hanenc`).

use alloc::string::String;
use alloc::vec::Vec;

/// A character set the engine decodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    /// UTF-8 (with or without a byte order mark).
    Utf8,
    /// UTF-16, little-endian.
    Utf16Le,
    /// UTF-16, big-endian.
    Utf16Be,
    /// CP949 / Unified Hangul Code: what `euc-kr` and `ks_c_5601-1987` mean on Windows
    /// and in browsers.
    Cp949,
    /// windows-1252: what `iso-8859-1`, `latin1` and `us-ascii` mean in browsers.
    Windows1252,
}

impl Charset {
    /// A short name: `utf-8`, `utf-16le`, `utf-16be`, `cp949`, `windows-1252`.
    pub fn name(self) -> &'static str {
        match self {
            Charset::Utf8 => "utf-8",
            Charset::Utf16Le => "utf-16le",
            Charset::Utf16Be => "utf-16be",
            Charset::Cp949 => "cp949",
            Charset::Windows1252 => "windows-1252",
        }
    }

    /// The character set a label names (WHATWG labels, any case, spaces around ignored),
    /// for the labels these files use. `None` for any other.
    pub fn from_label(label: &str) -> Option<Charset> {
        let l = label.trim_matches(|c: char| c.is_ascii_whitespace());
        let is = |names: &[&str]| names.iter().any(|n| l.eq_ignore_ascii_case(n));
        if is(&["utf-8", "utf8", "unicode-1-1-utf-8", "unicode11utf8", "unicode20utf8", "x-unicode20utf8"]) {
            Some(Charset::Utf8)
        } else if is(&[
            "euc-kr",
            "cp949",
            "windows-949",
            "x-windows-949",
            "ks_c_5601-1987",
            "ks_c_5601-1989",
            "ksc5601",
            "ksc_5601",
            "korean",
            "iso-ir-149",
            "csksc56011987",
            "uhc",
            "ms949",
        ]) {
            Some(Charset::Cp949)
        } else if is(&["utf-16", "utf-16le", "unicode", "ucs-2", "csunicode", "iso-10646-ucs-2", "unicodefeff"]) {
            Some(Charset::Utf16Le)
        } else if is(&["utf-16be", "unicodefffe"]) {
            Some(Charset::Utf16Be)
        } else if is(&[
            "windows-1252",
            "cp1252",
            "x-cp1252",
            "iso-8859-1",
            "iso8859-1",
            "iso_8859-1",
            "iso88591",
            "latin1",
            "l1",
            "cp819",
            "ibm819",
            "us-ascii",
            "ascii",
            "ansi_x3.4-1968",
            "iso-ir-100",
            "csisolatin1",
        ]) {
            Some(Charset::Windows1252)
        } else {
            None
        }
    }

    /// The character set of a BIFF5 `CODEPAGE` record. Windows code pages other than
    /// 949, 1200 and 1252 read as windows-1252.
    pub fn from_codepage(cp: u16) -> Charset {
        match cp {
            949 => Charset::Cp949,
            1200 => Charset::Utf16Le,
            65001 => Charset::Utf8,
            _ => Charset::Windows1252,
        }
    }
}

const KSX1001: &[u8; 17672] = include_bytes!("tables/ksx1001.bin");
const HANGUL: &[u8; 1400] = include_bytes!("tables/hangul.bin");
const HANGUL_COUNT: usize = 11172;
const UHC_COUNT: usize = 8822;

const fn hangul_word(w: usize) -> u64 {
    let mut v = 0u64;
    let mut k = 0;
    while k < 8 {
        v |= (HANGUL[w * 8 + k] as u64) << (8 * k);
        k += 1;
    }
    v
}

const fn word_bits(w: usize) -> u32 {
    if w == 174 { (HANGUL_COUNT - 174 * 64) as u32 } else { 64 }
}

/// `UHC_BEFORE[w]`: syllables outside KS X 1001 before word `w` of the bitmap.
const UHC_BEFORE: [u16; 176] = {
    let mut out = [0u16; 176];
    let mut w = 0;
    let mut n = 0u32;
    while w < 175 {
        out[w] = n as u16;
        n += word_bits(w) - hangul_word(w).count_ones();
        w += 1;
    }
    out[175] = n as u16;
    out
};

/// The `k`-th Hangul syllable (from 0) that KS X 1001 does not have.
fn uhc_syllable(k: usize) -> Option<char> {
    if k >= UHC_COUNT {
        return None;
    }
    // the last word whose count before it is at most k
    let w = UHC_BEFORE.partition_point(|&b| (b as usize) <= k) - 1;
    let mut left = k - UHC_BEFORE[w] as usize;
    let word = hangul_word(w);
    for bit in 0..word_bits(w) {
        if word >> bit & 1 == 0 {
            if left == 0 {
                return char::from_u32(0xAC00 + (w as u32) * 64 + bit);
            }
            left -= 1;
        }
    }
    None
}

/// Position of a UHC-extension trail byte among the trails its lead allows.
fn uhc_trail(trail: u8, per_lead: usize) -> Option<usize> {
    let t = match trail {
        0x41..=0x5A => trail as usize - 0x41,
        0x61..=0x7A => trail as usize - 0x61 + 26,
        0x81..=0xFE => trail as usize - 0x81 + 52,
        _ => return None,
    };
    (t < per_lead).then_some(t)
}

/// The character a CP949 two-byte code stands for, if any.
pub fn cp949_pair(lead: u8, trail: u8) -> Option<char> {
    if lead >= 0xA1 && trail >= 0xA1 && lead != 0xFF && trail != 0xFF {
        let i = ((lead - 0xA1) as usize * 94 + (trail - 0xA1) as usize) * 2;
        let cp = u16::from_le_bytes([KSX1001[i], KSX1001[i + 1]]);
        return if cp == 0 { None } else { char::from_u32(cp as u32) };
    }
    let k = match lead {
        0x81..=0xA0 => (lead as usize - 0x81) * 178 + uhc_trail(trail, 178)?,
        0xA1..=0xC6 => 32 * 178 + (lead as usize - 0xA1) * 84 + uhc_trail(trail, 84)?,
        _ => return None,
    };
    uhc_syllable(k)
}

/// Decodes CP949 as the WHATWG `euc-kr` decoder does (errors become U+FFFD).
pub fn decode_cp949(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() + bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            // copy the ASCII run at once
            let run = bytes[i..].iter().position(|&c| c >= 0x80).unwrap_or(bytes.len() - i);
            // a run of ASCII bytes is valid UTF-8
            out.push_str(core::str::from_utf8(&bytes[i..i + run]).unwrap_or(""));
            i += run;
            continue;
        }
        if !(0x81..=0xFE).contains(&b) {
            out.push('\u{FFFD}');
            i += 1;
            continue;
        }
        let Some(&trail) = bytes.get(i + 1) else {
            out.push('\u{FFFD}');
            break;
        };
        match cp949_pair(b, trail) {
            Some(c) => {
                out.push(c);
                i += 2;
            }
            None => {
                out.push('\u{FFFD}');
                // an ASCII trail byte is given back and read on its own
                i += if trail < 0x80 { 1 } else { 2 };
            }
        }
    }
    out
}

const W1252_HIGH: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x008D,
    0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A,
    0x0153, 0x009D, 0x017E, 0x0178,
];

/// One windows-1252 byte as a character (WHATWG `index-windows-1252`).
pub fn w1252_char(b: u8) -> char {
    match b {
        0x80..=0x9F => char::from_u32(W1252_HIGH[(b - 0x80) as usize] as u32).unwrap_or('\u{FFFD}'),
        _ => b as char,
    }
}

fn decode_utf16(bytes: &[u8], be: bool) -> String {
    let units = bytes.chunks(2).map(|c| match c {
        [a, b] if be => u16::from_be_bytes([*a, *b]),
        [a, b] => u16::from_le_bytes([*a, *b]),
        _ => 0xFFFD,
    });
    char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect()
}

/// Decodes `bytes` in a character set (no byte order mark expected).
pub fn decode(bytes: &[u8], cs: Charset) -> String {
    match cs {
        Charset::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Charset::Utf16Le => decode_utf16(bytes, false),
        Charset::Utf16Be => decode_utf16(bytes, true),
        Charset::Cp949 => decode_cp949(bytes),
        Charset::Windows1252 => bytes.iter().map(|&b| w1252_char(b)).collect(),
    }
}

/// What the start of a file says about its character set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sniffed {
    /// The character set used.
    pub charset: Charset,
    /// The one the file declares (`<meta charset>`, `http-equiv` content type, or the
    /// XML declaration's `encoding`), when it names one this engine knows.
    pub declared: Option<Charset>,
    /// Length of the byte order mark, skipped before decoding.
    pub bom: usize,
}

fn find_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()].eq_ignore_ascii_case(needle))
}

/// The value after `key` and `=` (quoted or not) in `head`, at the first place `key`
/// is followed by `=`.
fn declared_after(head: &[u8], key: &[u8]) -> Option<Charset> {
    let mut from = 0;
    while let Some(p) = find_ci(&head[from..], key) {
        let mut i = from + p + key.len();
        from = i;
        while i < head.len() && head[i].is_ascii_whitespace() {
            i += 1;
        }
        if head.get(i) != Some(&b'=') {
            continue;
        }
        i += 1;
        while i < head.len() && (head[i].is_ascii_whitespace() || head[i] == b'"' || head[i] == b'\'') {
            i += 1;
        }
        let start = i;
        while i < head.len() && (head[i].is_ascii_alphanumeric() || matches!(head[i], b'-' | b'_' | b'.' | b':')) {
            i += 1;
        }
        let label = core::str::from_utf8(&head[start..i]).ok()?;
        if let Some(cs) = Charset::from_label(label) {
            return Some(cs);
        }
    }
    None
}

/// Works out the character set of an HTML or XML file: a byte order mark first; then
/// UTF-16 without one (`<` next to a zero byte); then the declaration within the first
/// 4,096 bytes. Text that is valid UTF-8 and not plain ASCII reads as UTF-8 even when
/// the file declares another set (Korean CP949 text is never valid UTF-8 in practice,
/// while a UTF-8 file wrongly labelled `euc-kr` is a common export mistake). With no
/// declaration, text that is not valid UTF-8 reads as CP949.
pub fn sniff(bytes: &[u8]) -> Sniffed {
    match bytes {
        [0xEF, 0xBB, 0xBF, ..] => return Sniffed { charset: Charset::Utf8, declared: None, bom: 3 },
        [0xFF, 0xFE, ..] => return Sniffed { charset: Charset::Utf16Le, declared: None, bom: 2 },
        [0xFE, 0xFF, ..] => return Sniffed { charset: Charset::Utf16Be, declared: None, bom: 2 },
        [b'<', 0, ..] => return Sniffed { charset: Charset::Utf16Le, declared: None, bom: 0 },
        [0, b'<', ..] => return Sniffed { charset: Charset::Utf16Be, declared: None, bom: 0 },
        _ => {}
    }
    let head = &bytes[..bytes.len().min(4096)];
    let declared = declared_after(head, b"charset").or_else(|| declared_after(head, b"encoding"));
    let declared = match declared {
        // a file that reaches us as bytes is not UTF-16 unless it starts like UTF-16
        Some(Charset::Utf16Le | Charset::Utf16Be) => Some(Charset::Utf8),
        d => d,
    };
    let utf8 = core::str::from_utf8(bytes).is_ok();
    let ascii = utf8 && bytes.is_ascii();
    let charset = if utf8 && !ascii {
        Charset::Utf8
    } else {
        match declared {
            Some(cs) => cs,
            None if utf8 => Charset::Utf8,
            None => Charset::Cp949,
        }
    };
    Sniffed { charset, declared, bom: 0 }
}

/// Decodes a whole HTML or XML file by [`sniff`].
pub fn decode_sniffed(bytes: &[u8]) -> (String, Sniffed) {
    let s = sniff(bytes);
    (decode(&bytes[s.bom..], s.charset), s)
}

/// UTF-16 code units as text (unpaired surrogates become U+FFFD).
pub fn from_units(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied()).map(|r| r.unwrap_or('\u{FFFD}')).collect()
}

/// Bytes of a BIFF5 string in the workbook's character set, as UTF-16 code units.
pub fn units_of(bytes: &[u8], cs: Charset) -> Vec<u16> {
    decode(bytes, cs).encode_utf16().collect()
}
