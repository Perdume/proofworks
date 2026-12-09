//! Korean legacy byte counts: CP949 and EUC-KR (KS X 1001).
//!
//! Korean public and financial systems, SMS gateways and older web forms still
//! limit fields in bytes of CP949 (Windows code page 949, Unified Hangul Code,
//! what browsers send for a page labelled `EUC-KR`) or of strict EUC-KR
//! (KS X 1001 only): ASCII is one byte, every other character two. Strict
//! EUC-KR lacks 8,822 of the 11,172 Hangul syllables (`똠`, `햏`, `뷁`, ...),
//! and neither has emoji, most symbols outside KS X 1001, or characters of other
//! scripts. The tables are the WHATWG `index-euc-kr` (via [`hanenc`]).

use alloc::vec::Vec;

use hanenc::cp949;

/// A Korean legacy encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Legacy {
    /// CP949 / Windows-949 / UHC, the WHATWG `euc-kr` encoder.
    Cp949,
    /// Strict EUC-KR: ASCII and KS X 1001 (2,350 Hangul syllables).
    EucKr,
}

/// Bytes of `c` in `enc`: 1 for ASCII, 2 for a character the encoding has,
/// `None` if it cannot hold `c`.
pub fn char_bytes(c: char, enc: Legacy) -> Option<usize> {
    let ok = match enc {
        Legacy::Cp949 => cp949::can_encode(c),
        Legacy::EucKr => cp949::is_ksx1001(c),
    };
    match ok {
        false => None,
        true if c.is_ascii() => Some(1),
        true => Some(2),
    }
}

/// Bytes of `s` in `enc`, or `None` if a character cannot be written in it.
///
/// ```
/// use textmeasure::legacy::{bytes, Legacy};
/// assert_eq!(bytes("한글 OK", Legacy::Cp949), Some(7));
/// assert_eq!(bytes("똠", Legacy::Cp949), Some(2));
/// assert_eq!(bytes("똠", Legacy::EucKr), None); // not in KS X 1001
/// assert_eq!(bytes("👍", Legacy::Cp949), None);
/// ```
pub fn bytes(s: &str, enc: Legacy) -> Option<usize> {
    s.chars().map(|c| char_bytes(c, enc)).sum()
}

/// Characters of `s` that `enc` cannot hold, with their byte offsets in `s`.
pub fn unrepresentable(s: &str, enc: Legacy) -> Vec<(usize, char)> {
    s.char_indices().filter(|&(_, c)| char_bytes(c, enc).is_none()).collect()
}

/// Bytes a browser submits for `s` typed into a `<textarea>` of a form on a
/// page labelled `EUC-KR` (WHATWG `euc-kr`, which is CP949), before
/// percent-encoding: each character CP949 cannot hold becomes the decimal
/// character reference `&#N;` (HTML Standard, form submission), and each line
/// break (LF, CR or CR LF) is sent as CR LF. Checked against Chromium
/// (`research/textmeasure/probes/form_euckr.js`).
///
/// ```
/// use textmeasure::legacy::form_bytes;
/// assert_eq!(form_bytes("가👍"), 2 + "&#128077;".len());
/// assert_eq!(form_bytes("a\nb"), 4);
/// ```
pub fn form_bytes(s: &str) -> usize {
    let mut n = 0;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        n += match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                2
            }
            '\n' => 2,
            c => char_bytes(c, Legacy::Cp949).unwrap_or_else(|| {
                let mut v = c as u32;
                let mut digits = 1;
                while v >= 10 {
                    v /= 10;
                    digits += 1;
                }
                3 + digits
            }),
        };
    }
    n
}
