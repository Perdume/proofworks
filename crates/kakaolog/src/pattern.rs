//! A tiny line-pattern language for the format table (no regex engine).
//!
//! A pattern is a slice of tokens matched against one whole line. The only
//! backtracking point is [`T::Name`]: it takes the shortest sender name for
//! which the rest of the pattern matches, and it looks at most [`NAME_CAP`]
//! bytes ahead, so matching one line costs O(min(len, NAME_CAP)) and a whole
//! file is read in linear time.

/// Longest sender name in bytes (KakaoTalk nicknames are at most 20
/// characters; 20 emoji ZWJ sequences still fit).
pub(crate) const NAME_CAP: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum T {
    /// Exact text.
    L(&'static str),
    /// One space-like character: U+0020, U+00A0 or U+202F (newer iPhone
    /// English exports put U+202F before AM/PM).
    Sp,
    /// Three or more `-` (the PC day divider has fifteen).
    Dash,
    /// Year, exactly four digits.
    Y,
    /// Month 1..=12, one or two digits.
    Mo,
    /// Month 01..=12, exactly two digits.
    Mo2,
    /// Day 1..=31, one or two digits.
    D,
    /// Day 01..=31, exactly two digits.
    D2,
    /// English month name (`January`).
    MonName,
    /// English month abbreviation (`Jan`).
    MonAbbr,
    /// Korean weekday (`월요일`).
    WdKo,
    /// English weekday (`Monday`).
    WdEn,
    /// `오전` or `오후`.
    ApKo,
    /// `AM` or `PM` (any case).
    ApEn,
    /// Hour 1..=12 on a 12-hour clock, one or two digits.
    H12,
    /// Hour 0..=23, one or two digits.
    H24,
    /// Minute, exactly two digits.
    Mi,
    /// Optional `:SS`.
    OptSec,
    /// Sender name: the shortest non-empty text followed by the given
    /// terminator for which the rest of the pattern matches. The terminator
    /// is consumed and is not part of the name.
    Name(&'static str),
    /// Message text: end of line (empty text) or one space and the rest.
    Text,
    /// The rest of the line, possibly empty.
    Rest,
}

/// What a match captured. Hours are already on the 24-hour clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Caps {
    pub y: u16,
    pub mo: u8,
    pub d: u8,
    pub h: u8,
    pub mi: u8,
    pub sec: Option<u8>,
    pub pm: Option<bool>,
    pub has_date: bool,
    pub has_time: bool,
    pub name: (usize, usize),
    pub text: (usize, usize),
}

pub(crate) const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub(crate) const MONTHS_ABBR: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
/// Monday first.
pub(crate) const WEEKDAYS_KO: [&str; 7] = [
    "월요일",
    "화요일",
    "수요일",
    "목요일",
    "금요일",
    "토요일",
    "일요일",
];
pub(crate) const WEEKDAYS_EN: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// Match `pat` against the whole `line`.
pub(crate) fn matches(pat: &[T], line: &str) -> Option<Caps> {
    let mut c = Caps::default();
    if !go(pat, line.as_bytes(), 0, &mut c) {
        return None;
    }
    if let Some(pm) = c.pm {
        // 12-hour clock: 오전 12:xx is 00:xx, 오후 12:xx is 12:xx.
        c.h = (c.h % 12) + if pm { 12 } else { 0 };
    }
    Some(c)
}

fn go(pat: &[T], s: &[u8], mut i: usize, c: &mut Caps) -> bool {
    for (k, t) in pat.iter().enumerate() {
        match *t {
            T::L(lit) => {
                if !s[i..].starts_with(lit.as_bytes()) {
                    return false;
                }
                i += lit.len();
            }
            T::Sp => match space_len(&s[i..]) {
                Some(n) => i += n,
                None => return false,
            },
            T::Dash => {
                let n = s[i..].iter().take_while(|&&b| b == b'-').count();
                if n < 3 {
                    return false;
                }
                i += n;
            }
            T::Y => match digits(s, i, 4, 4) {
                Some((v, j)) => {
                    c.y = v as u16;
                    c.has_date = true;
                    i = j;
                }
                None => return false,
            },
            T::Mo | T::Mo2 => {
                let lo = if *t == T::Mo2 { 2 } else { 1 };
                match digits(s, i, lo, 2) {
                    Some((v, j)) if (1..=12).contains(&v) => {
                        c.mo = v as u8;
                        i = j;
                    }
                    _ => return false,
                }
            }
            T::D | T::D2 => {
                let lo = if *t == T::D2 { 2 } else { 1 };
                match digits(s, i, lo, 2) {
                    Some((v, j)) if (1..=31).contains(&v) => {
                        c.d = v as u8;
                        i = j;
                    }
                    _ => return false,
                }
            }
            T::MonName => match word(s, i, &MONTHS) {
                Some((m, j)) => {
                    c.mo = m as u8 + 1;
                    i = j;
                }
                None => return false,
            },
            T::MonAbbr => match word(s, i, &MONTHS_ABBR) {
                Some((m, j)) => {
                    c.mo = m as u8 + 1;
                    i = j;
                }
                None => return false,
            },
            T::WdKo => match word(s, i, &WEEKDAYS_KO) {
                Some((_, j)) => i = j,
                None => return false,
            },
            T::WdEn => match word(s, i, &WEEKDAYS_EN) {
                Some((_, j)) => i = j,
                None => return false,
            },
            T::ApKo => match word(s, i, &["오전", "오후"]) {
                Some((w, j)) => {
                    c.pm = Some(w == 1);
                    i = j;
                }
                None => return false,
            },
            T::ApEn => {
                if s.len() < i + 2 || !matches!(s[i + 1], b'M' | b'm') {
                    return false;
                }
                c.pm = match s[i] {
                    b'A' | b'a' => Some(false),
                    b'P' | b'p' => Some(true),
                    _ => return false,
                };
                i += 2;
            }
            T::H12 | T::H24 => match digits(s, i, 1, 2) {
                Some((v, j))
                    if (*t == T::H12 && (1..=12).contains(&v)) || (*t == T::H24 && v <= 23) =>
                {
                    c.h = v as u8;
                    c.has_time = true;
                    i = j;
                }
                _ => return false,
            },
            T::Mi => match digits(s, i, 2, 2) {
                Some((v, j)) if v <= 59 => {
                    c.mi = v as u8;
                    i = j;
                }
                _ => return false,
            },
            T::OptSec => {
                if s.get(i) == Some(&b':') {
                    if let Some((v, j)) = digits(s, i + 1, 2, 2) {
                        if v <= 59 {
                            c.sec = Some(v as u8);
                            i = j;
                        }
                    }
                }
            }
            T::Name(term) => {
                let tb = term.as_bytes();
                let start = i;
                let limit = s.len().min(start + NAME_CAP);
                let mut j = start + 1;
                while j + tb.len() <= s.len() && j <= limit {
                    if s[j..].starts_with(tb) {
                        let save = *c;
                        c.name = (start, j);
                        if go(&pat[k + 1..], s, j + tb.len(), c) {
                            return true;
                        }
                        *c = save;
                    }
                    j += 1;
                }
                return false;
            }
            T::Text => {
                if i == s.len() {
                    c.text = (i, i);
                } else if s[i] == b' ' {
                    c.text = (i + 1, s.len());
                } else {
                    return false;
                }
                i = s.len();
            }
            T::Rest => {
                c.text = (i, s.len());
                i = s.len();
            }
        }
    }
    i == s.len()
}

/// Length in bytes of a space-like character at the start of `s`.
pub(crate) fn space_len(s: &[u8]) -> Option<usize> {
    match s {
        [b' ', ..] => Some(1),
        [0xC2, 0xA0, ..] => Some(2),
        [0xE2, 0x80, 0xAF, ..] => Some(3),
        _ => None,
    }
}

/// Between `lo` and `hi` ASCII digits at `i`, not followed by another digit.
fn digits(s: &[u8], i: usize, lo: usize, hi: usize) -> Option<(u32, usize)> {
    let mut v = 0u32;
    let mut j = i;
    while j < s.len() && j - i < hi && s[j].is_ascii_digit() {
        v = v * 10 + (s[j] - b'0') as u32;
        j += 1;
    }
    let n = j - i;
    if n < lo || (j < s.len() && s[j].is_ascii_digit()) {
        return None;
    }
    Some((v, j))
}

/// One of `words` at `i` (the longest that fits), with its index.
fn word(s: &[u8], i: usize, words: &[&str]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for (k, w) in words.iter().enumerate() {
        if s[i..].starts_with(w.as_bytes()) && best.is_none_or(|(_, j)| i + w.len() > j) {
            best = Some((k, i + w.len()));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::T::*;
    use super::*;

    #[test]
    fn pc_line_with_brackets_in_name() {
        let pat = [L("["), Name("] ["), ApKo, Sp, H12, L(":"), Mi, L("]"), Text];
        let line = "[박[팀장]] [오후 12:05] 안녕 [오전 3:04] 흉내";
        let c = matches(&pat, line).unwrap();
        assert_eq!(&line[c.name.0..c.name.1], "박[팀장]");
        assert_eq!((c.h, c.mi), (12, 5));
        assert_eq!(&line[c.text.0..c.text.1], "안녕 [오전 3:04] 흉내");
        let c = matches(&pat, "[a] [b] [오전 12:00]").unwrap();
        assert_eq!((c.h, c.mi, c.text.0 == c.text.1), (0, 0, true));
        assert!(matches(&pat, "[a] [오후 13:00] x").is_none());
        assert!(matches(&pat, "[] [오후 1:00] x").is_none());
    }

    #[test]
    fn mobile_name_backtracks_over_colons() {
        let pat = [
            Y,
            L("년 "),
            Mo,
            L("월 "),
            D,
            L("일 "),
            ApKo,
            Sp,
            H12,
            L(":"),
            Mi,
            L(", "),
            Name(" :"),
            Text,
        ];
        let line = "2024년 1월 1일 오전 12:30, 최 :D : 내일 3시 : 회의";
        let c = matches(&pat, line).unwrap();
        assert_eq!(&line[c.name.0..c.name.1], "최 :D");
        assert_eq!(&line[c.text.0..c.text.1], "내일 3시 : 회의");
        assert_eq!((c.y, c.mo, c.d, c.h, c.mi), (2024, 1, 1, 0, 30));
        let c = matches(&pat, "2024년 12월 31일 오후 11:59, A :").unwrap();
        assert_eq!((c.h, c.text.0 == c.text.1), (23, true));
        assert!(matches(&pat, "2024년 13월 1일 오후 1:00, A : x").is_none());
        assert!(matches(&pat, "20245년 1월 1일 오후 1:00, A : x").is_none());
    }

    #[test]
    fn english_am_pm_and_narrow_space() {
        let pat = [
            MonAbbr,
            Sp,
            D,
            L(", "),
            Y,
            L(" at "),
            H12,
            L(":"),
            Mi,
            Sp,
            ApEn,
            L(", "),
            Name(" :"),
            Text,
        ];
        let line = "May 7, 2019 at 9:44\u{202F}PM, Alice : hello";
        let c = matches(&pat, line).unwrap();
        assert_eq!((c.mo, c.d, c.h, c.mi), (5, 7, 21, 44));
        assert_eq!(
            matches(&pat, "Dec 1, 2019 at 12:01 AM, B : x").unwrap().h,
            0
        );
    }
}
