//! Capture or save time written into a file name by phones, messengers and
//! screenshot tools, for files whose metadata was removed (KakaoTalk saves,
//! screenshots, files passed through messengers).
//!
//! | name | read as |
//! |---|---|
//! | `20260302_143015.jpg`, `IMG_20260302_143015.jpg`, `VID_20260302_143015.mp4` | local 2026-03-02 14:30:15 |
//! | `KakaoTalk_20260305_091500123.jpg` | local 09:15:00.123 |
//! | `KakaoTalk_Photo_2026-03-05-09-15-00 001.jpeg` | local 09:15:00 |
//! | `Screenshot_20260306-201530_Chrome.jpg` | local 20:15:30 |
//! | `Screenshot 2026-03-02 at 14.30.15.png`, `Screen Shot 2026-03-02 at 2.30.15 PM.png` | local 14:30:15 |
//! | `스크린샷 2026-03-07 오후 3.04.05.png` (NFC or the NFD macOS writes) | local 15:04:05 |
//! | `Screenshot 2026-03-02 143015.png` (Windows) | local 14:30:15 |
//! | `PXL_20260302_053015123.jpg` (Pixel names are UTC) | UTC 05:30:15.123 |
//!
//! A date without a time of day (`IMG-20260302-WA0001.jpg`) is not used: the
//! modified time is a better guess than midnight.

use crate::when::DateTime;

/// A time read from a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameTime {
    /// Wall time as written.
    pub at: DateTime,
    /// Milliseconds, when written.
    pub ms: Option<u16>,
    /// The name is in UTC (Pixel `PXL_`), not local time.
    pub utc: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok<'a> {
    Num(&'a str),
    Sep(char),
    Word(&'a str),
}

fn tokens(s: &str) -> Vec<Tok<'_>> {
    let mut v = Vec::new();
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c.is_ascii_digit() {
            let mut j = i + 1;
            while let Some(&(k, d)) = it.peek() {
                if d.is_ascii_digit() {
                    j = k + 1;
                    it.next();
                } else {
                    break;
                }
            }
            v.push(Tok::Num(&s[i..j]));
        } else if c.is_alphabetic() || ('\u{1100}'..='\u{11FF}').contains(&c) {
            let mut j = i + c.len_utf8();
            while let Some(&(k, d)) = it.peek() {
                if (d.is_alphabetic() || ('\u{1100}'..='\u{11FF}').contains(&d))
                    && !d.is_ascii_digit()
                {
                    j = k + d.len_utf8();
                    it.next();
                } else {
                    break;
                }
            }
            v.push(Tok::Word(&s[i..j]));
        } else {
            v.push(Tok::Sep(c));
        }
    }
    v
}

fn n(s: &str) -> u32 {
    s.bytes().fold(0u32, |a, b| {
        a.saturating_mul(10).saturating_add((b - b'0') as u32)
    })
}

const AM: [&str; 3] = ["AM", "am", "오전"];
const PM: [&str; 3] = ["PM", "pm", "오후"];
// the same words decomposed into conjoining jamo, as macOS file names are
const AM_NFD: &str = "\u{110B}\u{1169}\u{110C}\u{1165}\u{11AB}";
const PM_NFD: &str = "\u{110B}\u{1169}\u{1112}\u{116E}";

fn meridiem(w: &str) -> Option<bool> {
    if AM.contains(&w) || w == AM_NFD {
        Some(false)
    } else if PM.contains(&w) || w == PM_NFD {
        Some(true)
    } else {
        None
    }
}

fn twelve(h: u32, pm: Option<bool>) -> Option<u32> {
    match pm {
        None => Some(h),
        Some(_) if !(1..=12).contains(&h) => None,
        Some(false) => Some(h % 12),
        Some(true) => Some(h % 12 + 12),
    }
}

fn date_time(y: u32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> Option<DateTime> {
    if !(1990..=2099).contains(&y) {
        return None;
    }
    DateTime::new(y as u16, mo as u8, d as u8, h as u8, mi as u8, s as u8)
}

/// The time in a file name (without its folders), if it has one.
pub fn from_name(name: &str) -> Option<NameTime> {
    let stem = match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    };
    let utc = stem.starts_with("PXL_");
    let t = tokens(stem);
    for i in 0..t.len() {
        // numbers are maximal tokens, so a match never starts inside a longer number
        if let Some((at, ms)) = compact(&t[i..]).or_else(|| dashed(&t[i..])) {
            return Some(NameTime { at, ms, utc });
        }
    }
    None
}

/// `YYYYMMDD` `[_-T ]`? `HHMMSS` `mmm`?, or 14 / 17 digits together.
fn compact(t: &[Tok]) -> Option<(DateTime, Option<u16>)> {
    let Tok::Num(a) = t.first()? else { return None };
    let (date, time, rest) = match a.len() {
        14 | 17 => (&a[..8], &a[8..14], &a[14..]),
        8 => {
            let (time, k) = match (t.get(1), t.get(2)) {
                (Some(Tok::Sep('_' | '-' | ' ')), Some(Tok::Num(b))) => (*b, 3),
                (Some(Tok::Word("T")), Some(Tok::Num(b))) => (*b, 3),
                _ => return None,
            };
            if !matches!(time.len(), 6 | 9) {
                return None;
            }
            // a following number would make this a different pattern (an id)
            if matches!(t.get(k), Some(Tok::Num(_))) {
                return None;
            }
            (&a[..8], &time[..6], &time[6..])
        }
        _ => return None,
    };
    let at = date_time(
        n(&date[..4]),
        n(&date[4..6]),
        n(&date[6..8]),
        n(&time[..2]),
        n(&time[2..4]),
        n(&time[4..6]),
    )?;
    Some((at, (!rest.is_empty()).then(|| n(rest) as u16)))
}

/// `YYYY-MM-DD` (or `_`, `.`), then a separator chunk that may hold `at`,
/// `오전`/`오후`, then `HH.MM.SS` (`.`, `-`, `:`, `_`, ` ` between, hour one or
/// two digits) or `HHMMSS`, then an optional `AM`/`PM`.
fn dashed(t: &[Tok]) -> Option<(DateTime, Option<u16>)> {
    let (Tok::Num(y), Tok::Sep(s1), Tok::Num(mo), Tok::Sep(s2), Tok::Num(d)) =
        (*t.first()?, *t.get(1)?, *t.get(2)?, *t.get(3)?, *t.get(4)?)
    else {
        return None;
    };
    if y.len() != 4 || mo.len() != 2 || d.len() != 2 || s1 != s2 || !matches!(s1, '-' | '_' | '.') {
        return None;
    }
    // separator chunk: separators and at most one word (`at`, 오전/오후)
    let mut i = 5;
    let mut pm = None;
    let mut words = 0;
    while let Some(tok) = t.get(i) {
        match tok {
            Tok::Sep(' ' | '_' | '-' | '\u{202f}') => i += 1,
            Tok::Word(w) if words == 0 && (*w == "at" || *w == "T" || meridiem(w).is_some()) => {
                pm = meridiem(w);
                words += 1;
                i += 1;
            }
            _ => break,
        }
    }
    if i == 5 {
        return None;
    }
    let (h, mi, s, k) = match (
        t.get(i),
        t.get(i + 1),
        t.get(i + 2),
        t.get(i + 3),
        t.get(i + 4),
    ) {
        (
            Some(Tok::Num(h)),
            Some(Tok::Sep(a)),
            Some(Tok::Num(m)),
            Some(Tok::Sep(b)),
            Some(Tok::Num(s)),
        ) if a == b
            && matches!(a, '.' | '-' | ':' | '_' | ' ')
            && (1..=2).contains(&h.len())
            && m.len() == 2
            && s.len() == 2 =>
        {
            (n(h), n(m), n(s), i + 5)
        }
        (Some(Tok::Num(x)), ..) if x.len() == 6 => (n(&x[..2]), n(&x[2..4]), n(&x[4..]), i + 1),
        _ => return None,
    };
    // a trailing AM/PM after the time (with or without a space)
    let mut j = k;
    while matches!(t.get(j), Some(Tok::Sep(' ' | '\u{202f}'))) {
        j += 1;
    }
    if pm.is_none() {
        if let Some(Tok::Word(w)) = t.get(j) {
            pm = meridiem(w);
        }
    }
    let h = twelve(h, pm)?;
    Some((date_time(n(y), n(mo), n(d), h, mi, s)?, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(name: &str) -> Option<(String, Option<u16>, bool)> {
        from_name(name).map(|t| (t.at.display(), t.ms, t.utc))
    }

    #[test]
    fn phone_and_messenger_names() {
        let at = |s: &str| Some((s.to_string(), None, false));
        assert_eq!(read("20260302_143015.jpg"), at("2026-03-02 14:30:15"));
        assert_eq!(read("20260302_143015(1).jpg"), at("2026-03-02 14:30:15"));
        assert_eq!(read("IMG_20260302_143015.jpg"), at("2026-03-02 14:30:15"));
        assert_eq!(
            read("IMG_20260302_143015_HDR.jpg"),
            at("2026-03-02 14:30:15")
        );
        assert_eq!(read("VID_20260302_143015.mp4"), at("2026-03-02 14:30:15"));
        assert_eq!(read("VID20260302143015.mp4"), at("2026-03-02 14:30:15"));
        assert_eq!(
            read("KakaoTalk_20260305_091500123.jpg"),
            Some(("2026-03-05 09:15:00".into(), Some(123), false))
        );
        assert_eq!(
            read("KakaoTalk_Photo_2026-03-05-09-15-00 001.jpeg"),
            at("2026-03-05 09:15:00")
        );
        assert_eq!(
            read("KakaoTalk_Photo_2026-03-05-09-15-00.jpeg"),
            at("2026-03-05 09:15:00")
        );
        assert_eq!(
            read("Screenshot_20260306-201530_Chrome.jpg"),
            at("2026-03-06 20:15:30")
        );
        assert_eq!(
            read("Screenshot_2026-03-06-20-15-30-123_com.kakao.talk.jpg"),
            at("2026-03-06 20:15:30")
        );
        assert_eq!(
            read("PXL_20260302_053015123.jpg"),
            Some(("2026-03-02 05:30:15".into(), Some(123), true))
        );
    }

    #[test]
    fn screenshot_tools() {
        let at = |s: &str| Some((s.to_string(), None, false));
        assert_eq!(
            read("Screenshot 2026-03-02 at 14.30.15.png"),
            at("2026-03-02 14:30:15")
        );
        assert_eq!(
            read("Screen Shot 2026-03-02 at 2.30.15 PM.png"),
            at("2026-03-02 14:30:15")
        );
        assert_eq!(
            read("Screen Shot 2026-03-02 at 12.05.00 AM.png"),
            at("2026-03-02 00:05:00")
        );
        assert_eq!(
            read("Screenshot 2026-03-02 at 2.30.15\u{202f}PM.png"),
            at("2026-03-02 14:30:15")
        );
        assert_eq!(
            read("스크린샷 2026-03-07 오후 3.04.05.png"),
            at("2026-03-07 15:04:05")
        );
        assert_eq!(
            read("스크린샷 2026-03-07 오전 12.04.05.png"),
            at("2026-03-07 00:04:05")
        );
        let nfd = "\u{1109}\u{1173}\u{110F}\u{1173}\u{1105}\u{1175}\u{11AB}\u{1109}\u{1163}\u{11BA} 2026-03-07 \u{110B}\u{1169}\u{1112}\u{116E} 3.04.05.png";
        assert_eq!(read(nfd), at("2026-03-07 15:04:05"));
        assert_eq!(
            read("Screenshot 2026-03-02 143015.png"),
            at("2026-03-02 14:30:15")
        );
        assert_eq!(
            read("Photo 2026-03-02 14-30-15.jpg"),
            at("2026-03-02 14:30:15")
        );
    }

    #[test]
    fn not_times() {
        for name in [
            "IMG_1234.JPG",
            "IMG-20260302-WA0001.jpg",
            "DSC_20260302.jpg",
            "01012345678_20260302.jpg",
            "20261302_143015.jpg",
            "20260302_246015.jpg",
            "120260302_143015.jpg",
            "scan 2026-03-02.png",
            "Screen Shot 2026-03-02 at 13.30.15 PM.png",
            "19800101_000000.jpg",
            "",
            ".jpg",
        ] {
            assert_eq!(read(name), None, "{name}");
        }
    }
}
