//! Dates and times the way Korean schedules write them.
//!
//! [`scan`] finds every date expression in a cell or a line and keeps what is left over
//! (the event's name, when one column holds both):
//!
//! | written | read as |
//! |---|---|
//! | `3/2(월)`, `3.2.(월)`, `3. 2.`, `3월 2일`, `03-02` | March 2, the year chosen later |
//! | `2026. 3. 2.(월)`, `2026-03-02`, `2026년 3월 2일`, `26.3.2.` | 2026-03-02 |
//! | `3월 2일~4일`, `3/2~3/4`, `3. 30.(월) ~ 4. 3.(금)`, `12/28~1/2` | ranges (the last one crosses into the next year) |
//! | `3/2(월) 14:00`, `3월 2일 오후 2시~4시`, `3/2 9:00~12:00` | a time or a time range on that day |
//! | `3/2~3/4 09:00~12:00` | that time on each of the days |
//! | `3/2 09:00 ~ 3/4 17:00` | one span over several days |
//! | `3/2, 3/9, 3/16`, `3월 2일, 9일` | several dates |
//!
//! Times: `14:00`, `9:30`, `9시`, `9시 30분`, `9시 반`, `오전 9시`, `오후 2시`, `저녁 7시`,
//! `정오`, `2:00 PM`. An hour from 1 to 6 written without 오전/오후 and without a leading zero
//! is read as afternoon (`2시` = 14:00, `2:30` = 14:30) and flagged ([`TimeExpr::guessed`]).
//! The end of a time range without 오전/오후 is the first of h, h+12 not before the start
//! (`오후 2시~4시` = 14:00–16:00, `11시~1시` = 11:00–13:00), and `오후 2~4시` gives the start
//! the end's `시`.
//!
//! Years are left open when not written ([`DateExpr::y`]); [`crate::schedule`] chooses them
//! (a `2026학년도` title, the order of the rows, the weekdays written next to the dates).
//! Everything is linear in the text and never panics.

use std::fmt;

/// A calendar date (proleptic Gregorian).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ymd {
    /// Year, 1..=9999.
    pub y: i32,
    /// Month, 1..=12.
    pub m: u32,
    /// Day of the month.
    pub d: u32,
}

/// Whether `y` is a leap year.
pub fn leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Days in month `m` of year `y` (0 for a month out of range).
pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Ymd {
    /// A valid date, or `None`.
    pub fn new(y: i32, m: u32, d: u32) -> Option<Ymd> {
        ((1..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m)).then_some(Ymd { y, m, d })
    }

    /// Days since 1970-01-01 (H. Hinnant's `days_from_civil`).
    pub fn days(self) -> i64 {
        let y = self.y as i64 - i64::from(self.m <= 2);
        let era = (if y >= 0 { y } else { y - 399 }) / 400;
        let yoe = y - era * 400;
        let m = self.m as i64;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + self.d as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date `z` days after 1970-01-01.
    pub fn from_days(z: i64) -> Ymd {
        let z = z + 719_468;
        let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
        let y = yoe + era * 400 + i64::from(m <= 2);
        Ymd { y: y as i32, m, d }
    }

    /// Day of the week, 0 = 월요일 … 6 = 일요일.
    pub fn weekday(self) -> u32 {
        (self.days() + 3).rem_euclid(7) as u32 // 1970-01-01 was a Thursday
    }

    /// The date `n` days later (earlier when negative).
    pub fn add_days(self, n: i64) -> Ymd {
        Ymd::from_days(self.days() + n)
    }

    /// `YYYYMMDD`, the iCalendar form.
    pub fn compact(self) -> String {
        format!("{:04}{:02}{:02}", self.y, self.m, self.d)
    }

    /// `3/2(월)`, how the page shows a date.
    pub fn short(self) -> String {
        format!("{}/{}({})", self.m, self.d, WEEKDAYS[self.weekday() as usize])
    }
}

impl fmt::Display for Ymd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
}

/// Weekday names, Monday first (the index [`Ymd::weekday`] returns).
pub const WEEKDAYS: [char; 7] = ['월', '화', '수', '목', '금', '토', '일'];

/// A date as written: the year may be missing (and is chosen later).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateExpr {
    /// The year if written (two-digit years are 20xx).
    pub y: Option<i32>,
    /// Month, 1..=12.
    pub m: u32,
    /// Day, 1..=31 (checked against the month once the year is known).
    pub d: u32,
    /// The weekday written next to it, 0 = 월 … 6 = 일.
    pub wd: Option<u32>,
}

/// A time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeExpr {
    /// Minutes after midnight, 0..=1440 (1440, midnight at the end of the day, only as an end).
    pub min: u32,
    /// Read as afternoon although no 오후 was written (an hour from 1 to 6).
    pub guessed: bool,
}

impl TimeExpr {
    /// `HH:MM`.
    pub fn hm(self) -> String {
        format!("{:02}:{:02}", self.min / 60, self.min % 60)
    }
}

/// One date expression and the times written with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct When {
    /// The (first) day.
    pub start: DateExpr,
    /// The last day of a range, inclusive.
    pub end: Option<DateExpr>,
    /// When it starts on the day.
    pub t_start: Option<TimeExpr>,
    /// When it ends.
    pub t_end: Option<TimeExpr>,
    /// The end time belongs to the end day (`3/2 09:00 ~ 3/4 17:00`, one span); without it a
    /// range of days with a time is that time on each day.
    pub span: bool,
}

/// What [`scan`] found in a text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// Date expressions, in order.
    pub whens: Vec<When>,
    /// A time or time range written apart from any date (a time column, or later in the line).
    pub time: Option<(TimeExpr, Option<TimeExpr>)>,
    /// `종일`, `하루 종일`, `전일` was written.
    pub all_day: bool,
    /// The text with the date and time expressions taken out.
    pub rest: String,
    /// A month written without a day (`3월 중`, `2026년 3월`): the month.
    pub vague_month: Option<u32>,
}

/// Find the dates and times in `text` (see the module documentation).
pub fn scan(text: &str) -> Scan {
    scan_with(text, false)
}

/// [`scan`] for a cell of a date column, where `3-2` (one-digit month and day around a
/// hyphen) is also a date when it is all the cell holds.
pub fn scan_date_cell(text: &str) -> Scan {
    scan_with(text, true)
}

fn scan_with(text: &str, lenient: bool) -> Scan {
    let orig: Vec<char> = text.chars().collect();
    let c = normalize(&orig);
    let whole_dash = lenient && is_bare_dash_date(&c);
    let p = P { c: &c, dash: whole_dash };
    let mut used = vec![false; c.len()];
    let mut out = Scan::default();
    let mut i = 0;
    while i < c.len() {
        if p.starts_token(i) {
            if let Some((w, mut j)) = when_at(&p, i) {
                used[i..j].iter_mut().for_each(|u| *u = true);
                let mut last = w.start;
                out.whens.push(w);
                // more dates of a list: `3/2, 3/9`, `3월 2일, 9일`
                while let Some(k) = list_sep_at(&p, j) {
                    let Some((w2, k2)) = when_at(&p, k).or_else(|| day_item_at(&p, k, last)) else { break };
                    used[j..k2].iter_mut().for_each(|u| *u = true);
                    last = w2.start;
                    out.whens.push(w2);
                    j = k2;
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    // a time written apart from the date (`입학식 (3/2) 10:00`) or alone (a time column)
    let lone_date = out.whens.len() == 1 && out.whens[0].t_start.is_none();
    if out.whens.is_empty() || lone_date {
        let mut i = 0;
        while i < c.len() {
            if !used[i] && p.starts_token(i) {
                if let Some((ts, te, j)) = time_range_at(&p, i) {
                    if !used[i..j].iter().any(|&u| u) {
                        used[i..j].iter_mut().for_each(|u| *u = true);
                        if lone_date {
                            out.whens[0].t_start = Some(ts);
                            out.whens[0].t_end = te;
                        } else {
                            out.time = Some((ts, te));
                        }
                        break;
                    }
                }
            }
            i += 1;
        }
    }
    for word in ["하루 종일", "하루종일", "종일", "전일"] {
        let w: Vec<char> = word.chars().collect();
        if let Some(k) = find_unused(&c, &used, &w) {
            used[k..k + w.len()].iter_mut().for_each(|u| *u = true);
            out.all_day = true;
            break;
        }
    }
    if out.whens.is_empty() {
        out.vague_month = vague_month(&p);
    }
    out.rest = tidy(orig.iter().zip(&used).filter(|(_, u)| !**u).map(|(ch, _)| *ch).collect());
    out
}

fn find_unused(c: &[char], used: &[bool], w: &[char]) -> Option<usize> {
    (0..c.len().saturating_sub(w.len() - 1)).find(|&k| c[k..].starts_with(w) && !used[k..k + w.len()].iter().any(|&u| u))
}

/// One character per character: full-width digits and signs to ASCII, the many tildes
/// and dashes to `~` and `-`, odd spaces to a space, middle dots to `·`, 年月日 to 년월일.
fn normalize(orig: &[char]) -> Vec<char> {
    let mut c: Vec<char> = orig
        .iter()
        .map(|&ch| match ch {
            '０'..='９' => char::from(b'0' + (ch as u32 - '０' as u32) as u8),
            '／' => '/',
            '．' => '.',
            '：' => ':',
            '（' => '(',
            '）' => ')',
            '［' => '[',
            '］' => ']',
            '，' | '、' => ',',
            '～' | '〜' | '∼' | '〰' => '~',
            '－' | '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' | '﹣' => '-',
            '\u{3000}' | '\u{a0}' | '\t' | '\r' | '\n' | '\u{2002}'..='\u{200a}' => ' ',
            '・' | 'ㆍ' | '∙' | '•' | '･' => '·',
            '年' => '년',
            '月' => '월',
            '日' => '일',
            _ => ch,
        })
        .collect();
    // 火水木金土 only as a weekday in brackets: (火)
    for k in 1..c.len().saturating_sub(1) {
        if (c[k - 1] == '(' || c[k - 1] == '[') && (c[k + 1] == ')' || c[k + 1] == ']') {
            c[k] = match c[k] {
                '火' => '화',
                '水' => '수',
                '木' => '목',
                '金' => '금',
                '土' => '토',
                x => x,
            };
        }
    }
    c
}

/// The whole cell is `M-D` (one or two digits each), possibly with a weekday.
fn is_bare_dash_date(c: &[char]) -> bool {
    let s: String = c.iter().collect();
    let s = s.trim();
    let core = s.split(['(', ' ', '[']).next().unwrap_or("");
    let mut parts = core.split('-');
    let (Some(a), Some(b), None) = (parts.next(), parts.next(), parts.next()) else { return false };
    !a.is_empty() && !b.is_empty() && a.len() <= 2 && b.len() <= 2 && a.bytes().all(|x| x.is_ascii_digit()) && b.bytes().all(|x| x.is_ascii_digit())
}

/// Left-over text made presentable: spaces collapsed, empty brackets and dangling
/// separators taken off.
fn tidy(s: String) -> String {
    let mut t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let before = t.len();
        for e in ["()", "( )", "[]", "[ ]", "<>", "〈〉", "「」", "（）"] {
            t = t.replace(e, "");
        }
        t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        let trimmed = t.trim_matches(|ch: char| ch.is_whitespace() || "-~:,·|/;:=>*".contains(ch) || ch == '~' || ch == '∼' || ch == '～');
        t = trimmed.to_string();
        for w in ["부터 ", "까지 "] {
            if let Some(x) = t.strip_prefix(w) {
                t = x.to_string();
            }
        }
        for w in [" 부터", " 까지"] {
            if let Some(x) = t.strip_suffix(w) {
                t = x.to_string();
            }
        }
        if t == "부터" || t == "까지" {
            t.clear();
        }
        if t.len() == before {
            return t;
        }
    }
}

struct P<'a> {
    c: &'a [char],
    /// `M-D` with one-digit parts is a date (the whole cell is one).
    dash: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mark {
    None,
    Am,
    Pm,
    /// 낮: afternoon for 1..=6.
    Day,
    /// 밤: afternoon, and 12 is midnight.
    Night,
}

#[derive(Clone, Copy, Debug)]
struct RawTime {
    h: u32,
    m: u32,
    mark: Mark,
    /// Written as 24-hour time: a leading zero (`09:00`) or an hour of 13 or more.
    h24: bool,
    /// 정오 / 자정.
    fixed: Option<u32>,
}

fn is_hangul(ch: char) -> bool {
    ('\u{ac00}'..='\u{d7a3}').contains(&ch)
}

/// Words that may follow a date directly (`3/2부터`, `3/2에`, `3/2까지`).
const PARTICLES: [&str; 16] = ["부터", "까지", "에서", "에는", "에", "의", "엔", "은", "는", "경", "중", "자", "전", "후", "이", "날"];

impl P<'_> {
    fn at(&self, i: usize) -> Option<char> {
        self.c.get(i).copied()
    }
    fn ws(&self, mut i: usize) -> usize {
        while self.at(i) == Some(' ') {
            i += 1;
        }
        i
    }
    fn lit(&self, i: usize, w: &str) -> Option<usize> {
        let mut j = i;
        for ch in w.chars() {
            if self.at(j) != Some(ch) {
                return None;
            }
            j += 1;
        }
        Some(j)
    }
    /// A number of 1..=4 ASCII digits (not part of a longer run): value, digit count, end.
    fn num(&self, i: usize) -> Option<(u32, usize, usize)> {
        let mut j = i;
        let mut v: u32 = 0;
        while let Some(ch) = self.at(j) {
            if !ch.is_ascii_digit() {
                break;
            }
            if j - i == 4 {
                return None;
            }
            v = v * 10 + (ch as u32 - '0' as u32);
            j += 1;
        }
        (j > i).then_some((v, j - i, j))
    }
    /// A token may start at `i`: not inside a number or a Latin word.
    fn starts_token(&self, i: usize) -> bool {
        match i.checked_sub(1).and_then(|k| self.at(k)) {
            None => true,
            Some(p) => !(p.is_ascii_alphanumeric() || p == '.' || p == '/' || p == ':' || p == '_'),
        }
    }
    /// What follows a date is not more of a word or a number.
    fn ends_token(&self, i: usize) -> bool {
        match self.at(i) {
            None => true,
            Some(ch) if ch.is_ascii_alphanumeric() => false,
            Some(ch) if is_hangul(ch) => PARTICLES.iter().any(|w| self.lit(i, w).is_some()),
            Some(_) => true,
        }
    }
}

/// `(월)`, `(월요일)`, `[화]`, ` 수요일`, `(Mon)`: the weekday and the end.
fn weekday_at(p: &P, i: usize) -> Option<(u32, usize)> {
    let j = p.ws(i);
    let open = p.at(j).filter(|&ch| ch == '(' || ch == '[');
    if let Some(o) = open {
        let k = p.ws(j + 1);
        let (wd, mut k) = weekday_word(p, k, true)?;
        k = p.ws(k);
        // `(월, 공휴일)`: a note after the weekday stays in the text
        let close = if o == '(' { ')' } else { ']' };
        return (p.at(k) == Some(close)).then_some((wd, k + 1));
    }
    let (wd, k) = weekday_word(p, j, false)?;
    // a bare weekday needs 요일 (`월례회` is not Monday)
    (k > j + 1).then_some((wd, k))
}

fn weekday_word(p: &P, i: usize, bracketed: bool) -> Option<(u32, usize)> {
    let ch = p.at(i)?;
    if let Some(wd) = WEEKDAYS.iter().position(|&w| w == ch) {
        let j = p.lit(i + 1, "요일").unwrap_or(i + 1);
        if !bracketed && j == i + 1 {
            return Some((wd as u32, i + 1));
        }
        return Some((wd as u32, j));
    }
    const EN: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    if bracketed {
        let word: String = p.c[i..].iter().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_lowercase();
        for (k, e) in EN.iter().enumerate() {
            if word.starts_with(e) && word.len() <= 9 {
                return Some((k as u32, i + word.chars().count()));
            }
        }
    }
    None
}

/// A date at `i`. With `ctx` (the start of a range or a list), the month (and year) may be
/// left out: `4일`, `4.`, `4(수)`, `4` (when nothing number-like follows).
fn date_at(p: &P, i: usize, ctx: Option<&DateExpr>) -> Option<(DateExpr, usize)> {
    let (y, m, d, j) = korean_date(p, i, ctx).or_else(|| numeric_date(p, i, ctx))?;
    if !(1..=31).contains(&d) || !(1..=12).contains(&m) {
        return None;
    }
    let (wd, k) = match weekday_at(p, j) {
        Some((wd, k)) => (Some(wd), k),
        None => (None, j),
    };
    if !p.ends_token(k) {
        return None;
    }
    Some((DateExpr { y, m, d, wd }, k))
}

/// `2026년 3월 2일`, `3월 2일`, `3월2일`, and with `ctx` `4일`.
fn korean_date(p: &P, i: usize, ctx: Option<&DateExpr>) -> Option<(Option<i32>, u32, u32, usize)> {
    let (a, an, j) = p.num(i)?;
    let j = p.ws(j);
    let (y, m, j) = if let Some(k) = p.lit(j, "년") {
        let y = match an {
            4 => a as i32,
            2 => 2000 + a as i32,
            _ => return None,
        };
        let (mm, mn, k2) = p.num(p.ws(k))?;
        if mn > 2 {
            return None;
        }
        let k3 = p.lit(p.ws(k2), "월")?;
        (Some(y), mm, p.ws(k3))
    } else if let Some(k) = p.lit(j, "월") {
        if an > 2 {
            return None;
        }
        (None, a, p.ws(k))
    } else if p.lit(j, "일").is_some() && p.lit(j, "일요일").is_none() {
        // day only: `4일` (in a range or a list)
        let c = ctx?;
        if an > 2 {
            return None;
        }
        let k = p.lit(j, "일")?;
        return Some((c.y, c.m, a, k));
    } else {
        return None;
    };
    let (d, dn, k) = p.num(j)?;
    if dn > 2 {
        return None;
    }
    let k = p.ws(k);
    let k = p.lit(k, "일")?;
    // `2일요일` is not `2일` + `요일`; `일요일` after a space is a weekday, handled later
    Some((y.or(ctx.and_then(|c| c.y).filter(|_| false)), m, d, k))
}

/// `2026.3.2.`, `2026. 3. 2.`, `2026-03-02`, `2026/3/2`, `26.3.2.`, `3/2`, `3.2.`, `3. 2.`,
/// `03-02`, and with `ctx` a bare day `4`, `4.`.
fn numeric_date(p: &P, i: usize, ctx: Option<&DateExpr>) -> Option<(Option<i32>, u32, u32, usize)> {
    let (a, an, j) = p.num(i)?;
    let sep = p.at(j).filter(|&ch| ch == '.' || ch == '/' || ch == '-');
    let Some(sep) = sep else {
        // a bare day after `~` or `,`: `3/2~4`
        let c = ctx?;
        if an > 2 || matches!(p.at(p.ws(j)), Some(':' | '시' | '분' | '월' | '년' | '.' | '/')) {
            return None;
        }
        if matches!(p.at(j), Some(ch) if ch.is_ascii_digit()) {
            return None;
        }
        return Some((c.y, c.m, a, j));
    };
    let after_sep = |k: usize| if sep == '.' { p.ws(k) } else { k };
    let k = after_sep(j + 1);
    let Some((b, bn, k2)) = p.num(k) else {
        // `4.` (a day after `~`), `4.(수)`
        if sep == '.' && an <= 2 {
            if let Some(c) = ctx {
                return Some((c.y, c.m, a, j + 1));
            }
        }
        return None;
    };
    // a third part?
    if p.at(k2) == Some(sep) {
        let k3 = after_sep(k2 + 1);
        if let Some((c3, cn, k4)) = p.num(k3) {
            let y = match an {
                4 => a as i32,
                2 => 2000 + a as i32,
                _ => return None,
            };
            if bn > 2 || cn > 2 {
                return None;
            }
            let end = if sep == '.' && p.at(k4) == Some('.') { k4 + 1 } else { k4 };
            return Some((Some(y), b, c3, end));
        }
        // `3.2.` (trailing dot), `3. 2.`
        if sep == '.' && an <= 2 && bn <= 2 {
            return Some((None, a, b, k2 + 1));
        }
        return None;
    }
    if an > 2 || bn > 2 {
        return None; // `2026.3` (a month), `2026-03`
    }
    if sep == '-' && !(p.dash || (an == 2 && bn == 2)) {
        return None; // `3-2` is 3학년 2반 more often than March 2
    }
    Some((None, a, b, k2))
}

/// More list items: `, 9일`, `· 16일(월)`.
fn day_item_at(p: &P, i: usize, last: DateExpr) -> Option<(When, usize)> {
    let (a, an, j) = p.num(i)?;
    if an > 2 {
        return None;
    }
    let j2 = p.ws(j);
    let k = if let Some(k) = p.lit(j2, "일") {
        k
    } else if weekday_at(p, j).is_some() {
        j
    } else {
        return None;
    };
    let (wd, k) = match weekday_at(p, k) {
        Some((wd, k)) => (Some(wd), k),
        None => (None, k),
    };
    if !(1..=31).contains(&a) || !p.ends_token(k) {
        return None;
    }
    let start = DateExpr { y: last.y, m: last.m, d: a, wd };
    Some((When { start, end: None, t_start: None, t_end: None, span: false }, k))
}

fn list_sep_at(p: &P, i: usize) -> Option<usize> {
    let j = p.ws(i);
    let k = match p.at(j)? {
        ',' | '·' | '/' | ';' => j + 1,
        '및' | '와' | '과' => j + 1,
        _ => return None,
    };
    Some(p.ws(k))
}

/// `~`, `-`, `부터`, `에서`: the end, spaces after it skipped.
fn range_sep_at(p: &P, i: usize) -> Option<usize> {
    let j = p.ws(i);
    let k = match p.at(j)? {
        '~' | '-' => j + 1,
        _ => p.lit(j, "부터").or_else(|| p.lit(j, "에서"))?,
    };
    Some(p.ws(k))
}

fn mark_at(p: &P, i: usize) -> Option<(Mark, usize)> {
    for (w, m) in [("오전", Mark::Am), ("오후", Mark::Pm), ("아침", Mark::Am), ("새벽", Mark::Am), ("저녁", Mark::Pm), ("밤", Mark::Night), ("낮", Mark::Day)] {
        if let Some(k) = p.lit(i, w) {
            return Some((m, k));
        }
    }
    latin_mark(p, i)
}

fn latin_mark(p: &P, i: usize) -> Option<(Mark, usize)> {
    let w: String = p.c[i.min(p.c.len())..].iter().take(4).collect::<String>().to_ascii_lowercase();
    for (lit, m) in [("a.m.", Mark::Am), ("p.m.", Mark::Pm), ("am", Mark::Am), ("pm", Mark::Pm)] {
        if w.starts_with(lit) {
            let k = i + lit.len();
            if !matches!(p.at(k), Some(ch) if ch.is_ascii_alphabetic()) {
                return Some((m, k));
            }
        }
    }
    None
}

/// A time at `i` (unresolved): `14:00`, `9시 30분`, `오후 2시`, `정오`, `2:00 PM`.
fn raw_time_at(p: &P, i: usize, need_unit: bool) -> Option<(RawTime, usize)> {
    let (mark, j) = match mark_at(p, i) {
        Some((m, k)) => (m, p.ws(k)),
        None => (Mark::None, i),
    };
    if let Some(k) = p.lit(j, "정오") {
        return Some((RawTime { h: 12, m: 0, mark: Mark::None, h24: true, fixed: Some(720) }, k));
    }
    if let Some(k) = p.lit(j, "자정") {
        return Some((RawTime { h: 0, m: 0, mark: Mark::None, h24: true, fixed: Some(1440) }, k));
    }
    let (h, hn, k) = p.num(j)?;
    if hn > 2 || h > 24 {
        return None;
    }
    let lead0 = hn == 2 && p.at(j) == Some('0');
    let (m, mut end) = if p.at(k) == Some(':') {
        let (m, mn, k2) = p.num(k + 1)?;
        if mn != 2 || m > 59 {
            return None;
        }
        // seconds
        let mut e = k2;
        if p.at(k2) == Some(':') {
            if let Some((s, sn, k3)) = p.num(k2 + 1) {
                if sn == 2 && s <= 59 {
                    e = k3;
                }
            }
        }
        (m, e)
    } else {
        let k1 = p.ws(k);
        match p.lit(k1, "시") {
            Some(k2) if p.at(k2) != Some('간') => {
                let mut e = k2;
                let mut m = 0;
                let k3 = p.ws(k2);
                if let Some((mm, mn, k4)) = p.num(k3) {
                    if let Some(k5) = p.lit(p.ws(k4), "분") {
                        if mn <= 2 && mm <= 59 {
                            m = mm;
                            e = k5;
                        }
                    }
                } else if let Some(k4) = p.lit(k3, "반") {
                    m = 30;
                    e = k4;
                }
                if let Some(k6) = p.lit(e, "경") {
                    e = k6;
                }
                (m, e)
            }
            _ if !need_unit && mark != Mark::None => (0, k),
            _ if !need_unit => (0, k),
            _ => return None,
        }
    };
    if h == 24 && m != 0 {
        return None;
    }
    let mut mark = mark;
    if mark == Mark::None {
        if let Some((mk, k2)) = latin_mark(p, p.ws(end)) {
            mark = mk;
            end = k2;
        }
    }
    if matches!(p.at(end), Some(ch) if ch.is_ascii_digit() || ch == ':') {
        return None;
    }
    let h24 = lead0 || h >= 13 || (h == 0 && hn >= 1 && p.at(k) == Some(':'));
    Some((RawTime { h, m, mark, h24, fixed: None }, end))
}

fn resolve_start(r: RawTime) -> TimeExpr {
    if let Some(f) = r.fixed {
        return TimeExpr { min: if f == 1440 { 0 } else { f }, guessed: false };
    }
    let (h, guessed) = hour(r, false);
    TimeExpr { min: (h * 60 + r.m).min(1440), guessed }
}

fn hour(r: RawTime, _end: bool) -> (u32, bool) {
    match r.mark {
        Mark::Pm if r.h < 12 => (r.h + 12, false),
        Mark::Night if r.h == 12 => (24, false),
        Mark::Night if r.h < 12 && r.h >= 5 => (r.h + 12, false),
        Mark::Night => (r.h, false), // 밤 1시 = 01:00
        Mark::Day if (1..=6).contains(&r.h) => (r.h + 12, false),
        Mark::Am if r.h == 12 => (0, false),
        Mark::None if !r.h24 && (1..=6).contains(&r.h) => (r.h + 12, true),
        _ => (r.h, false),
    }
}

/// The end of a range: written 오전/오후 or 24-hour time as is, otherwise the first of h,
/// h+12 not before the start.
fn resolve_end(r: RawTime, start: TimeExpr) -> TimeExpr {
    if let Some(f) = r.fixed {
        return TimeExpr { min: f, guessed: false };
    }
    if r.mark != Mark::None || r.h24 {
        let (h, _) = hour(r, true);
        return TimeExpr { min: (h * 60 + r.m).min(1440), guessed: false };
    }
    let a = r.h * 60 + r.m;
    if a >= start.min || r.h >= 12 {
        if a < start.min && r.h == 12 {
            return TimeExpr { min: 1440.min(a + 720), guessed: false };
        }
        return TimeExpr { min: a, guessed: false };
    }
    let b = a + 720;
    if b >= start.min && b <= 1440 {
        return TimeExpr { min: b, guessed: false };
    }
    TimeExpr { min: a, guessed: false }
}

/// A time or a time range at `i`: `9:00`, `9:00~12:00`, `오후 2시~4시`, `오후 2~4시`,
/// `14시-16시`, `10:00부터 12:00까지`.
fn time_range_at(p: &P, i: usize) -> Option<(TimeExpr, Option<TimeExpr>, usize)> {
    // `오후 2~4시`: the start without 시
    let first = raw_time_at(p, i, true);
    let (r1, j) = match first {
        Some(x) => x,
        None => {
            let (r, j) = raw_time_at(p, i, false)?;
            let k = range_sep_at(p, j)?;
            let (r2, k2) = raw_time_at(p, k, true)?;
            if r.fixed.is_some() {
                return None;
            }
            // the start takes the end's 오전/오후 when it has none
            let r = RawTime { mark: if r.mark == Mark::None { r2.mark } else { r.mark }, ..r };
            let ts = resolve_start(r);
            let te = resolve_end(r2, ts);
            let k3 = p.lit(p.ws(k2), "까지").unwrap_or(k2);
            return Some((ts, Some(te), k3));
        }
    };
    let ts = resolve_start(r1);
    if let Some(k) = range_sep_at(p, j) {
        if let Some((r2, k2)) = raw_time_at(p, k, true) {
            let te = resolve_end(r2, ts);
            let k3 = p.lit(p.ws(k2), "까지").unwrap_or(k2);
            return Some((ts, Some(te), k3));
        }
    }
    Some((ts, None, j))
}

/// A date with its times and range at `i`.
fn when_at(p: &P, i: usize) -> Option<(When, usize)> {
    let (start, mut j) = date_at(p, i, None)?;
    let mut w = When { start, end: None, t_start: None, t_end: None, span: false };
    let k = p.ws(j);
    if let Some((ts, te, k2)) = time_range_at(p, k) {
        w.t_start = Some(ts);
        w.t_end = te;
        j = k2;
    }
    if let Some(k) = range_sep_at(p, j) {
        if let Some((end, k2)) = date_at(p, k, Some(&start)) {
            w.end = Some(end);
            j = k2;
            let k3 = p.ws(j);
            if w.t_start.is_some() && w.t_end.is_none() {
                if let Some((r, k4)) = raw_time_at(p, k3, true) {
                    w.t_end = Some(if r.fixed.is_some() || r.mark != Mark::None || r.h24 { resolve_end(r, TimeExpr { min: 0, guessed: false }) } else { resolve_start(r) });
                    w.span = true;
                    j = k4;
                }
            } else if w.t_start.is_none() {
                if let Some((ts, te, k4)) = time_range_at(p, k3) {
                    w.t_start = Some(ts);
                    w.t_end = te;
                    j = k4;
                }
            }
        } else if w.t_start.is_some() && w.t_end.is_none() {
            if let Some((r, k2)) = raw_time_at(p, k, true) {
                w.t_end = Some(resolve_end(r, w.t_start.unwrap_or(TimeExpr { min: 0, guessed: false })));
                j = k2;
            }
        }
    }
    let k = p.ws(j);
    if let Some(k2) = p.lit(k, "까지") {
        j = k2;
    }
    Some((w, j))
}

/// `3월 중`, `3월 셋째 주`, `2026년 3월`: a month without a day.
fn vague_month(p: &P) -> Option<u32> {
    let mut i = 0;
    while i < p.c.len() {
        if p.starts_token(i) {
            if let Some((m, mn, j)) = p.num(i) {
                if mn <= 2 && (1..=12).contains(&m) && p.lit(p.ws(j), "월").is_some() {
                    let k = p.lit(p.ws(j), "월").unwrap_or(j);
                    // not `3월 2일`
                    if p.num(p.ws(k)).is_none() && !matches!(p.at(k), Some(ch) if is_hangul(ch) && ch != '중' && ch != '말' && ch != '초') {
                        return Some(m);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// A time or time range written alone (a time column): `09:00~12:00`, `오후 2시`, `14시`.
pub fn time_cell(text: &str) -> Option<(TimeExpr, Option<TimeExpr>)> {
    let s = scan(text);
    if !s.whens.is_empty() {
        let w = &s.whens[0];
        return w.t_start.map(|t| (t, w.t_end));
    }
    s.time
}

/// An Excel date or date-time value (`2026-03-02`, `2026-03-02T09:30:00`) as a date and time;
/// a time alone (day 0 of the 1900 system, `1900-01-00T09:30:00`) has no date.
pub fn excel_iso(iso: &str) -> (Option<Ymd>, Option<TimeExpr>) {
    let (d, t) = match iso.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (iso, None),
    };
    let mut parts = d.split('-');
    let date = match (parts.next().and_then(|x| x.parse().ok()), parts.next().and_then(|x| x.parse().ok()), parts.next().and_then(|x| x.parse().ok())) {
        (Some(y), Some(m), Some(dd)) => Ymd::new(y, m, dd).filter(|x| x.y > 1900 || (x.y == 1900 && x.m > 1) || x.d > 1),
        _ => None,
    };
    let time = t.and_then(|t| {
        let mut q = t.split(':');
        let h: u32 = q.next()?.parse().ok()?;
        let m: u32 = q.next()?.parse().ok()?;
        (h < 24 && m < 60).then_some(TimeExpr { min: h * 60 + m, guessed: false })
    });
    (date, time)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: Option<i32>, m: u32, dd: u32) -> DateExpr {
        DateExpr { y, m, d: dd, wd: None }
    }

    fn one(text: &str) -> When {
        let s = scan(text);
        assert_eq!(s.whens.len(), 1, "{text}: {s:?}");
        s.whens[0].clone()
    }

    fn t(h: u32, m: u32) -> Option<TimeExpr> {
        Some(TimeExpr { min: h * 60 + m, guessed: false })
    }

    #[test]
    fn civil() {
        assert_eq!(Ymd::new(1970, 1, 1).unwrap().days(), 0);
        assert_eq!(Ymd::new(2026, 3, 2).unwrap().weekday(), 0); // 월요일
        assert_eq!(Ymd::new(2000, 2, 29).unwrap().add_days(1), Ymd::new(2000, 3, 1).unwrap());
        for z in -800_000..800_000i64 {
            if z % 997 != 0 {
                continue;
            }
            let x = Ymd::from_days(z);
            assert_eq!(x.days(), z);
            assert!(Ymd::new(x.y, x.m, x.d).is_some() || x.y < 1);
        }
        assert!(Ymd::new(2026, 2, 29).is_none());
        assert!(Ymd::new(2028, 2, 29).is_some());
    }

    #[test]
    fn dates() {
        let w = one("3/2(월)");
        assert_eq!(w.start, DateExpr { y: None, m: 3, d: 2, wd: Some(0) });
        assert_eq!(one("2026. 3. 2.(월)").start, DateExpr { y: Some(2026), m: 3, d: 2, wd: Some(0) });
        assert_eq!(one("2026.3.2").start, d(Some(2026), 3, 2));
        assert_eq!(one("2026-03-02").start, d(Some(2026), 3, 2));
        assert_eq!(one("2026/3/2").start, d(Some(2026), 3, 2));
        assert_eq!(one("26.3.2.").start, d(Some(2026), 3, 2));
        assert_eq!(one("2026년 3월 2일 월요일").start, DateExpr { y: Some(2026), m: 3, d: 2, wd: Some(0) });
        assert_eq!(one("3월2일").start, d(None, 3, 2));
        assert_eq!(one("3. 2.").start, d(None, 3, 2));
        assert_eq!(one("03-02").start, d(None, 3, 2));
        assert_eq!(one("３／２（月）").start, DateExpr { y: None, m: 3, d: 2, wd: Some(0) });
        assert_eq!(one("3月 2日(火)").start, DateExpr { y: None, m: 3, d: 2, wd: Some(1) });
        assert!(scan("3-2반 체험학습").whens.is_empty());
        assert_eq!(scan_date_cell("3-2").whens.len(), 1);
        assert!(scan("3학년 2반").whens.is_empty());
        assert!(scan("3.1절 기념식").whens.is_empty());
        assert!(scan("1/2학기").whens.is_empty());
        assert!(scan("평점 13.25").whens.is_empty());
        assert!(scan("2시간 30분").whens.is_empty());
        assert!(scan("v3/2").whens.is_empty());
    }

    #[test]
    fn ranges() {
        let w = one("3월 2일~4일");
        assert_eq!((w.start, w.end), (d(None, 3, 2), Some(d(None, 3, 4))));
        let w = one("3/2(월)~3/4(수)");
        assert_eq!(w.end, Some(DateExpr { y: None, m: 3, d: 4, wd: Some(2) }));
        let w = one("2026. 3. 30.(월) ~ 4. 3.(금)");
        assert_eq!(w.start, DateExpr { y: Some(2026), m: 3, d: 30, wd: Some(0) });
        assert_eq!(w.end, Some(DateExpr { y: None, m: 4, d: 3, wd: Some(4) }));
        let w = one("3. 2.(월) ~ 6.(금)");
        assert_eq!(w.end, Some(DateExpr { y: None, m: 3, d: 6, wd: Some(4) }));
        let w = one("12/28~1/2");
        assert_eq!(w.end, Some(d(None, 1, 2)));
        let w = one("3/2~4");
        assert_eq!(w.end, Some(d(None, 3, 4)));
        let w = one("3월 2일부터 4일까지");
        assert_eq!(w.end, Some(d(None, 3, 4)));
        let w = one("3/2 ～ 3/4");
        assert_eq!(w.end, Some(d(None, 3, 4)));
        let w = one("3/2 – 3/4");
        assert_eq!(w.end, Some(d(None, 3, 4)));
    }

    #[test]
    fn times() {
        let w = one("3/2(월) 14:00");
        assert_eq!((w.t_start, w.t_end), (t(14, 0), None));
        let w = one("3월 2일 오후 2시~4시");
        assert_eq!((w.t_start, w.t_end), (t(14, 0), t(16, 0)));
        let w = one("3/2 오후 2~4시");
        assert_eq!((w.t_start, w.t_end), (t(14, 0), t(16, 0)));
        let w = one("3/2 9:00~12:00");
        assert_eq!((w.t_start, w.t_end), (t(9, 0), t(12, 0)));
        let w = one("3/2 11시~1시");
        assert_eq!((w.t_start, w.t_end), (t(11, 0), t(13, 0)));
        let w = one("3/2 9시 30분");
        assert_eq!(w.t_start, t(9, 30));
        let w = one("3/2 9시 반");
        assert_eq!(w.t_start, t(9, 30));
        let w = one("3/2 저녁 7시");
        assert_eq!(w.t_start, t(19, 0));
        let w = one("3/2 정오");
        assert_eq!(w.t_start, t(12, 0));
        let w = one("3/2 2:00 PM");
        assert_eq!(w.t_start, t(14, 0));
        let w = one("3/2 2시");
        assert_eq!(w.t_start, Some(TimeExpr { min: 14 * 60, guessed: true }));
        let w = one("3/2 02:00");
        assert_eq!(w.t_start, t(2, 0));
        let w = one("3/2 09:00 ~ 3/4 17:00");
        assert_eq!((w.end, w.t_start, w.t_end, w.span), (Some(d(None, 3, 4)), t(9, 0), t(17, 0), true));
        let w = one("3/2~3/4 09:00~12:00");
        assert_eq!((w.end, w.t_start, w.t_end, w.span), (Some(d(None, 3, 4)), t(9, 0), t(12, 0), false));
        let w = one("3/2 10:00부터 12:00까지");
        assert_eq!((w.t_start, w.t_end), (t(10, 0), t(12, 0)));
        assert_eq!(time_cell("14시~16시"), Some((TimeExpr { min: 840, guessed: false }, t(16, 0))));
        assert_eq!(time_cell("오후 1:30 - 3:00"), Some((TimeExpr { min: 810, guessed: false }, t(15, 0))));
        assert_eq!(time_cell("2시간"), None);
    }

    #[test]
    fn lists_and_rest() {
        let s = scan("3/2, 3/9, 3/16 학부모 상담");
        assert_eq!(s.whens.len(), 3);
        assert_eq!(s.rest, "학부모 상담");
        let s = scan("3월 2일, 9일, 16일(월) 방과후 개강");
        assert_eq!(s.whens.iter().map(|w| w.start.d).collect::<Vec<_>>(), vec![2, 9, 16]);
        assert_eq!(s.rest, "방과후 개강");
        let s = scan("입학식 (3/2) 10:00");
        assert_eq!(s.whens[0].t_start, t(10, 0));
        assert_eq!(s.rest, "입학식");
        let s = scan("3월 2일(월) ~ 4일(수) 진단평가 [1~3학년]");
        assert_eq!(s.rest, "진단평가 [1~3학년]");
        let s = scan("3월 중 학부모 총회");
        assert_eq!((s.whens.len(), s.vague_month), (0, Some(3)));
        let s = scan("하루 종일");
        assert!(s.all_day);
    }

    #[test]
    fn excel() {
        assert_eq!(excel_iso("2026-03-02"), (Ymd::new(2026, 3, 2), None));
        assert_eq!(excel_iso("2026-03-02T09:30:00"), (Ymd::new(2026, 3, 2), t(9, 30)));
        assert_eq!(excel_iso("1900-01-00T09:30:00"), (None, t(9, 30)));
    }
}
