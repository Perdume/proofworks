//! Rule lines: what to do to each name, in order.
//!
//! A [`Rule`] works on the stem (the name without its extension) unless it says otherwise.
//! [`Rules`] holds the lines plus what the plan needs to know about the folder: the roster,
//! user variables, names already in the folder, and the folder path.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::roster::Roster;

/// A date and time as the caller read it (camera EXIF, file system). No time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct DateTime {
    /// Year, such as 2026.
    pub year: u16,
    /// 1-12.
    pub month: u8,
    /// 1-31.
    pub day: u8,
    /// 0-23.
    pub hour: u8,
    /// 0-59.
    pub minute: u8,
    /// 0-59 (60 for a leap second is accepted).
    pub second: u8,
}

impl DateTime {
    /// Reads `2026-03-02`, `2026-03-02 14:05:09`, `2026-03-02T14:05:09.123+09:00` and the EXIF
    /// form `2026:03:02 14:05:09`. `/` and `.` are accepted between date parts. Anything after
    /// the seconds (fractions, zone) is ignored.
    pub fn parse(s: &str) -> Option<DateTime> {
        let b = s.trim().as_bytes();
        let num = |from: usize, len: usize| -> Option<u32> {
            let part = b.get(from..from + len)?;
            if !part.iter().all(u8::is_ascii_digit) {
                return None;
            }
            Some(part.iter().fold(0u32, |a, &d| a * 10 + (d - b'0') as u32))
        };
        let sep = |i: usize| b.get(i).is_some_and(|&c| matches!(c, b'-' | b':' | b'/' | b'.'));
        let year = num(0, 4)?;
        if !sep(4) || !sep(7) {
            return None;
        }
        let month = num(5, 2)?;
        let day = num(8, 2)?;
        let mut dt = DateTime { year: year as u16, month: month as u8, day: day as u8, ..DateTime::default() };
        if b.len() > 10 {
            if !matches!(b[10], b' ' | b'T' | b't') {
                return None;
            }
            dt.hour = num(11, 2)? as u8;
            if b.get(13) != Some(&b':') {
                return None;
            }
            dt.minute = num(14, 2)? as u8;
            if b.len() > 16 && b[16] == b':' {
                dt.second = num(17, 2)? as u8;
            }
        }
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let mdays = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        if !(1..=12).contains(&month)
            || day == 0
            || day > mdays[month as usize - 1]
            || dt.hour > 23
            || dt.minute > 59
            || dt.second > 60
        {
            return None;
        }
        Some(dt)
    }

    /// Formats with the tokens `YYYY`, `YY`, `MM`, `DD`, `hh`, `mm`, `ss`; anything else is
    /// copied. `YYYY-MM-DD` gives `2026-03-02`.
    pub fn format(&self, pattern: &str) -> String {
        let mut out = String::new();
        let mut rest = pattern;
        while !rest.is_empty() {
            let (tok, val, width) = if rest.starts_with("YYYY") {
                (4, self.year as u32, 4)
            } else if rest.starts_with("YY") {
                (2, self.year as u32 % 100, 2)
            } else if rest.starts_with("MM") {
                (2, self.month as u32, 2)
            } else if rest.starts_with("DD") {
                (2, self.day as u32, 2)
            } else if rest.starts_with("hh") {
                (2, self.hour as u32, 2)
            } else if rest.starts_with("mm") {
                (2, self.minute as u32, 2)
            } else if rest.starts_with("ss") {
                (2, self.second as u32, 2)
            } else {
                let c = rest.chars().next().unwrap_or(' ');
                out.push(c);
                rest = &rest[c.len_utf8()..];
                continue;
            };
            out.push_str(&format!("{val:0width$}"));
            rest = &rest[tok..];
        }
        out
    }
}

/// What the caller knows about a file besides its name.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Meta {
    /// When the photo was taken (EXIF DateTimeOriginal), if known.
    pub taken: Option<DateTime>,
    /// Last modified, if known.
    pub modified: Option<DateTime>,
}

/// One file to plan for.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FileIn {
    /// Its current name (one path component).
    pub name: String,
    /// Dates.
    pub meta: Meta,
}

impl FileIn {
    /// A file with a name and no dates.
    pub fn new(name: &str) -> FileIn {
        FileIn { name: name.to_string(), meta: Meta::default() }
    }
}

/// Which part of the name a rule works on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Part {
    /// The name without its extension (the default).
    #[default]
    Stem,
    /// The extension without its dot.
    Ext,
    /// The whole name.
    Name,
}

/// Where a rule puts its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum At {
    /// Before the stem.
    Prefix,
    /// After the stem, before the extension (the default).
    #[default]
    Suffix,
    /// Instead of the stem.
    Replace,
}

/// The order numbers are given in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SortBy {
    /// Current names, numbers inside compared as numbers (`2` before `10`) (the default).
    #[default]
    Name,
    /// Date taken, then name; files without one last.
    Taken,
    /// Date modified, then name; files without one last.
    Modified,
    /// The order the files were given in.
    Input,
}

/// Which date a date rule uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DateFrom {
    /// Date taken.
    Taken,
    /// Date modified.
    Modified,
    /// Date taken, or date modified when there is none (the default).
    #[default]
    TakenOrModified,
}

/// Letter case for extensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// `jpg`
    Lower,
    /// `JPG`
    Upper,
}

/// One rule line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Find and replace. With `wildcard`, `?` is any one character and `*` any run (as short
    /// as possible, except a `*` at the very end, which takes the rest). No regular expressions.
    Replace {
        /// Text to find (not empty).
        find: String,
        /// Replacement.
        with: String,
        /// Treat `*` and `?` as wildcards.
        wildcard: bool,
        /// Ignore letter case.
        ignore_case: bool,
        /// Only the first match.
        first_only: bool,
        /// Where to look.
        part: Part,
    },
    /// Put text before or after the stem, or instead of it.
    Insert {
        /// The text.
        text: String,
        /// Where.
        at: At,
    },
    /// Number the files.
    Number {
        /// First number.
        start: u64,
        /// Step between numbers.
        step: u64,
        /// Digits, padded with zeros; 0 means as many as the largest number needs.
        width: usize,
        /// Where.
        at: At,
        /// Between the number and the stem.
        sep: String,
        /// Order.
        sort: SortBy,
        /// Reverse the order.
        descending: bool,
    },
    /// A date from the file's metadata.
    Date {
        /// Which date.
        from: DateFrom,
        /// [`DateTime::format`] pattern.
        format: String,
        /// Where.
        at: At,
        /// Between the date and the stem.
        sep: String,
    },
    /// Letter case of the extension.
    ExtCase(Case),
    /// Each run of white space in the stem becomes `to`.
    Spaces {
        /// Replacement (`_`, `-`, empty, ...).
        to: String,
    },
    /// Each run of underscores in the stem becomes `to`.
    Underscores {
        /// Replacement (usually a space).
        to: String,
    },
    /// Remove copy marks: `- 복사본`, ` 복사본 2`, ` (1)`, `(1)`, `[1]`, ` - Copy (2)`, ` copy`,
    /// `의 사본`, `Copy of `, `복사본 - `.
    StripCopy,
    /// Trim white space at both ends of the stem; with `collapse`, runs inside become one space.
    Trim {
        /// Also collapse inner runs.
        collapse: bool,
    },
    /// The stem from a pattern with `{placeholders}`: `{학번}`, `{이름}`, `{별칭}` and other
    /// roster columns, user variables, `{원래이름}`, `{현재이름}`, `{번호}` (also `{순번}`),
    /// `{날짜}`, `{찍은날짜}`, `{수정날짜}`, `{확장자}` (English names `id`, `name`, `alias`,
    /// `original`, `current`, `n`/`seq`, `date`, `taken`, `modified`, `ext` also work). A user
    /// variable or a roster column with the same name as a built-in placeholder wins (a class
    /// list's `번호` column fills `{번호}`), and the plan says so with an info issue that names
    /// the other spelling of the built-in. `{{` and `}}` are braces.
    Template {
        /// The pattern.
        pattern: String,
    },
    /// Explicit old name → new name rows (an Excel mapping sheet). A new name without an
    /// extension keeps the old extension. Files not listed are left alone.
    Map {
        /// (old, new) pairs.
        pairs: Vec<(String, String)>,
    },
}

impl Rule {
    /// Short Korean label, used in step reasons.
    pub fn label(&self) -> &'static str {
        match self {
            Rule::Replace { .. } => "찾아 바꾸기",
            Rule::Insert { at: At::Prefix, .. } => "앞에 붙이기",
            Rule::Insert { at: At::Suffix, .. } => "뒤에 붙이기",
            Rule::Insert { at: At::Replace, .. } => "새 이름",
            Rule::Number { .. } => "번호",
            Rule::Date { .. } => "날짜",
            Rule::ExtCase(_) => "확장자 대소문자",
            Rule::Spaces { .. } => "공백 바꾸기",
            Rule::Underscores { .. } => "밑줄 바꾸기",
            Rule::StripCopy => "복사 흔적 지우기",
            Rule::Trim { .. } => "공백 정리",
            Rule::Template { .. } => "명단 틀",
            Rule::Map { .. } => "대응표",
        }
    }
}

/// Everything [`crate::plan`] needs besides the files and the target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    /// Rule lines, applied in order.
    pub rules: Vec<Rule>,
    /// Roster for [`Rule::Template`] and the roster report.
    pub roster: Option<Roster>,
    /// User variables for templates, such as `("과제", "독후감")`.
    pub vars: Vec<(String, String)>,
    /// Put names in Unicode NFC first (Mac Hangul fixed). Default true.
    pub nfc: bool,
    /// Stands in for characters the target refuses. Default `_`.
    pub replacement: char,
    /// Names already in the folder that are not being renamed (new names avoid them).
    pub existing: Vec<String>,
    /// The folder's full path, for path-length warnings.
    pub dir: Option<String>,
    /// Renames that change only letter case or normalization (`a.JPG` → `a.jpg`) go through
    /// a temporary name, since a case-insensitive file system may refuse them. Default true.
    pub via_temp: bool,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            rules: Vec::new(),
            roster: None,
            vars: Vec::new(),
            nfc: true,
            replacement: '_',
            existing: Vec::new(),
            dir: None,
            via_temp: true,
        }
    }
}

impl Rules {
    /// Default settings with these rule lines.
    pub fn new(rules: Vec<Rule>) -> Rules {
        Rules { rules, ..Rules::default() }
    }
}

// ------------------------------------------------------------------ wildcards

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    Lit(char),
    One,
    Star,
    StarEnd,
}

fn fold(c: char, ignore_case: bool) -> char {
    if !ignore_case {
        return c;
    }
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(x), None) => x,
        _ => c,
    }
}

fn compile(find: &str, wildcard: bool, ignore_case: bool) -> Vec<Tok> {
    let mut toks: Vec<Tok> = Vec::new();
    for c in find.chars() {
        let t = match c {
            '*' if wildcard => Tok::Star,
            '?' if wildcard => Tok::One,
            c => Tok::Lit(fold(c, ignore_case)),
        };
        if t == Tok::Star && toks.last() == Some(&Tok::Star) {
            continue;
        }
        toks.push(t);
    }
    if toks.last() == Some(&Tok::Star) {
        let n = toks.len();
        toks[n - 1] = Tok::StarEnd;
    }
    toks
}

/// End of the match of `toks` starting at `start` in `text`, lazily; `failed` memoizes
/// (text index, token index) pairs that cannot match.
fn match_at(text: &[char], toks: &[Tok], ti: usize, pi: usize, failed: &mut [bool], ic: bool) -> Option<usize> {
    let w = toks.len() + 1;
    if pi == toks.len() {
        return Some(ti);
    }
    if failed[ti * w + pi] {
        return None;
    }
    let r = match toks[pi] {
        Tok::Lit(c) => {
            if ti < text.len() && fold(text[ti], ic) == c {
                match_at(text, toks, ti + 1, pi + 1, failed, ic)
            } else {
                None
            }
        }
        Tok::One => {
            if ti < text.len() {
                match_at(text, toks, ti + 1, pi + 1, failed, ic)
            } else {
                None
            }
        }
        Tok::StarEnd => Some(text.len()),
        Tok::Star => {
            let mut found = None;
            for k in ti..=text.len() {
                if let Some(e) = match_at(text, toks, k, pi + 1, failed, ic) {
                    found = Some(e);
                    break;
                }
            }
            found
        }
    };
    if r.is_none() {
        failed[ti * w + pi] = true;
    }
    r
}

/// Find-and-replace with literal text or the simple wildcards of [`Rule::Replace`].
pub fn replace(text: &str, find: &str, with: &str, wildcard: bool, ignore_case: bool, first_only: bool) -> String {
    let toks = compile(find, wildcard, ignore_case);
    if toks.is_empty() {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut failed = alloc::vec![false; (chars.len() + 1) * (toks.len() + 1)];
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut done = false;
    while i < chars.len() {
        if !done {
            if let Some(e) = match_at(&chars, &toks, i, 0, &mut failed, ignore_case) {
                if e > i {
                    out.push_str(with);
                    i = e;
                    done = first_only;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

// ------------------------------------------------------------------ copy marks

fn ends_with_ci(s: &str, suf: &str) -> Option<usize> {
    if s.len() >= suf.len() && s.is_char_boundary(s.len() - suf.len()) {
        let tail = &s[s.len() - suf.len()..];
        if tail.eq_ignore_ascii_case(suf) {
            return Some(s.len() - suf.len());
        }
    }
    None
}

fn starts_with_ci(s: &str, pre: &str) -> bool {
    s.len() >= pre.len() && s.is_char_boundary(pre.len()) && s[..pre.len()].eq_ignore_ascii_case(pre)
}

/// `s` without a trailing `(N)`, `[N]` (N = 1 to 4 digits, spaces before allowed).
fn strip_bracket_number(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    let close = *b.last()?;
    let open = match close {
        b')' => b'(',
        b']' => b'[',
        _ => return None,
    };
    let mut i = b.len() - 1;
    let end = i;
    while i > 0 && b[i - 1].is_ascii_digit() {
        i -= 1;
    }
    let digits = end - i;
    if !(1..=4).contains(&digits) || i == 0 || b[i - 1] != open {
        return None;
    }
    Some(s[..i - 1].trim_end())
}

/// `s` without a trailing ` N` (N = 1 to 4 digits) when it follows a copy word.
fn strip_copy_counter(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    let mut i = b.len();
    while i > 0 && b[i - 1].is_ascii_digit() {
        i -= 1;
    }
    let digits = b.len() - i;
    if !(1..=4).contains(&digits) || i == 0 || b[i - 1] != b' ' {
        return None;
    }
    let before = &s[..i - 1];
    if ends_with_ci(before, "복사본").is_some() || ends_with_ci(before, "copy").is_some() {
        Some(before)
    } else {
        None
    }
}

const COPY_SUFFIXES: &[&str] =
    &[" - 복사본", " - copy", "의 사본", " 복사본", "_복사본", "-복사본", " copy", "_copy", "-copy", " 사본"];

fn strip_copy_once(s: &str) -> Option<String> {
    let t = s.trim_end();
    if let Some(r) = strip_bracket_number(t) {
        return Some(r.to_string());
    }
    if let Some(r) = strip_copy_counter(t) {
        return Some(r.to_string());
    }
    for suf in COPY_SUFFIXES {
        if let Some(i) = ends_with_ci(t, suf) {
            return Some(t[..i].trim_end().to_string());
        }
    }
    // Prefixes: `Copy of x`, `Copy (2) of x`, `복사본 - x`, `복사본 (2) - x`.
    for (word, joint) in [("copy", " of "), ("복사본", " - ")] {
        if starts_with_ci(t, word) {
            let mut rest = &t[word.len()..];
            if let Some(r) = rest.strip_prefix(" (") {
                let digits = r.bytes().take_while(u8::is_ascii_digit).count();
                if (1..=4).contains(&digits) && r[digits..].starts_with(')') {
                    rest = &r[digits + 1..];
                }
            }
            if starts_with_ci(rest, joint) {
                return Some(rest[joint.len()..].trim_start().to_string());
            }
        }
    }
    None
}

/// `stem` without copy marks (see [`Rule::StripCopy`]); never empty unless `stem` is.
pub fn strip_copy(stem: &str) -> String {
    let mut cur = stem.to_string();
    for _ in 0..16 {
        match strip_copy_once(&cur) {
            Some(next) if !next.is_empty() && next != cur => cur = next,
            _ => break,
        }
    }
    cur
}

// ------------------------------------------------------------------ helpers

/// Each run of characters for which `pred` holds becomes `to`.
pub(crate) fn replace_runs(s: &str, pred: impl Fn(char) -> bool, to: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_run = false;
    for c in s.chars() {
        if pred(c) {
            if !in_run {
                out.push_str(to);
            }
            in_run = true;
        } else {
            out.push(c);
            in_run = false;
        }
    }
    out
}

/// Trim white space; with `collapse`, inner runs become one space.
pub fn trim(s: &str, collapse: bool) -> String {
    let t = s.trim();
    if collapse { replace_runs(t, char::is_whitespace, " ") } else { t.to_owned() }
}

/// Compares names the way people expect: runs of ASCII digits as numbers (`2` < `10`), the
/// rest by code point (Hangul syllables are in dictionary order), then byte order as the
/// final tie-break.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < x.len() && j < y.len() {
        if x[i].is_ascii_digit() && y[j].is_ascii_digit() {
            let si = i;
            while i < x.len() && x[i].is_ascii_digit() {
                i += 1;
            }
            let sj = j;
            while j < y.len() && y[j].is_ascii_digit() {
                j += 1;
            }
            let da = trim_zeros(&x[si..i]);
            let db = trim_zeros(&y[sj..j]);
            let o = da.len().cmp(&db.len()).then_with(|| da.cmp(db));
            if o != Ordering::Equal {
                return o;
            }
        } else {
            // Compare one UTF-8 character (byte order equals code point order).
            let la = utf8_len(x[i]);
            let lb = utf8_len(y[j]);
            let o = x[i..(i + la).min(x.len())].cmp(&y[j..(j + lb).min(y.len())]);
            if o != Ordering::Equal {
                return o;
            }
            i += la;
            j += lb;
        }
    }
    (x.len() - i.min(x.len())).cmp(&(y.len() - j.min(y.len()))).then_with(|| x.cmp(y))
}

fn trim_zeros(d: &[u8]) -> &[u8] {
    let k = d.iter().take_while(|&&c| c == b'0').count();
    &d[k..]
}

fn utf8_len(b: u8) -> usize {
    match b {
        0..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

/// Places `text` at `at` relative to `stem`, with `sep` between.
pub(crate) fn place(stem: &str, text: &str, at: At, sep: &str) -> String {
    match at {
        At::Prefix => {
            if stem.is_empty() {
                text.to_string()
            } else {
                format!("{text}{sep}{stem}")
            }
        }
        At::Suffix => {
            if stem.is_empty() {
                text.to_string()
            } else {
                format!("{stem}{sep}{text}")
            }
        }
        At::Replace => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards() {
        assert_eq!(replace("IMG_0001", "IMG_*", "사진", true, false, false), "사진");
        assert_eq!(replace("a (1) b (2)", "(*)", "", true, false, false), "a  b ");
        assert_eq!(replace("a (1) b (2)", "(?)", "#", true, false, true), "a # b (2)");
        assert_eq!(replace("Report.FINAL", "final", "v2", false, true, false), "Report.v2");
        assert_eq!(replace("a*b", "*", "x", false, false, false), "axb");
        assert_eq!(replace("abc", "*", "x", true, false, false), "x");
        assert_eq!(
            replace("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "*a*a*a*a*a*b", "x", true, false, false),
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
    }

    #[test]
    fn copy_marks() {
        for (a, b) in [
            ("보고서 최종(1)", "보고서 최종"),
            ("보고서 - 복사본", "보고서"),
            ("보고서 - 복사본 (2)", "보고서"),
            ("보고서 복사본 2", "보고서"),
            ("보고서 (1) - 복사본", "보고서"),
            ("report - Copy (3)", "report"),
            ("report copy", "report"),
            ("Copy of report", "report"),
            ("Copy (2) of report", "report"),
            ("복사본 - 보고서", "보고서"),
            ("보고서의 사본", "보고서"),
            ("사진[2]", "사진"),
            ("(1)", "(1)"),
            ("copy", "copy"),
            ("1학년 3반", "1학년 3반"),
        ] {
            assert_eq!(strip_copy(a), b, "{a}");
        }
    }

    #[test]
    fn dates() {
        let d = DateTime::parse("2026:03:02 14:05:09").unwrap();
        assert_eq!(d.format("YYYY-MM-DD_hhmmss"), "2026-03-02_140509");
        assert_eq!(d.format("YYMMDD"), "260302");
        assert!(DateTime::parse("2026-02-30").is_none());
        assert!(DateTime::parse("2024-02-29T23:59:59.5+09:00").is_some());
    }

    #[test]
    fn natural() {
        assert_eq!(natural_cmp("사진2", "사진10"), Ordering::Less);
        assert_eq!(natural_cmp("a01", "a1"), Ordering::Less); // tie on value, then bytes
        assert_eq!(natural_cmp("가", "나"), Ordering::Less);
    }
}
