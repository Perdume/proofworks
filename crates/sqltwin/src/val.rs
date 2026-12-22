//! Values of a row: what a column, a parameter or an expression can hold.

use core::cmp::Ordering;
use std::rc::Rc;

use crate::dec::Dec;

/// Microseconds in a day.
pub const DAY: i64 = 86_400_000_000;

/// A value. Dates and timestamps share [`Val::Time`]; which one it is, is a matter of the
/// expression's type ([`crate::bind::Ty`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Val {
    /// `NULL`.
    Null,
    /// A truth value (predicates; a column type in PostgreSQL).
    Bool(bool),
    /// An exact number.
    Num(Dec),
    /// Text.
    Str(Rc<str>),
    /// Microseconds since 1970-01-01 00:00, without a time zone.
    Time(i64),
    /// An interval.
    Ivl(Ivl),
    /// Evaluating this raises an error in the database.
    Err(Fail),
}

/// Months, days and microseconds, which PostgreSQL keeps apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Ivl {
    /// Months.
    pub months: i64,
    /// Days.
    pub days: i64,
    /// Microseconds.
    pub micros: i64,
}

impl Ivl {
    /// A length for comparing (30-day months, as PostgreSQL does).
    pub fn span(self) -> i128 {
        (self.months as i128 * 30 + self.days as i128) * DAY as i128 + self.micros as i128
    }
}

/// Why a database refuses to evaluate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fail {
    /// Division by zero.
    DivZero,
    /// Text that is not a number where a number is needed.
    BadNumber,
    /// Text or fields that are not a date.
    BadDate,
    /// A subquery used as a value returned more than one row.
    ManyRows,
    /// Out of the type's range.
    Range,
    /// Recursion that does not end (`CONNECT BY` loop, endless `WITH RECURSIVE`).
    Loop,
    /// Any other invalid argument.
    Bad,
    /// This checker does not know what the database would do; nothing is claimed.
    Unknown,
}

impl Fail {
    /// In words.
    pub fn text(self) -> &'static str {
        match self {
            Fail::DivZero => "0으로 나눔",
            Fail::BadNumber => "숫자가 아닌 글자를 숫자로 바꿈",
            Fail::BadDate => "날짜가 아닌 값을 날짜로 바꿈",
            Fail::ManyRows => "값 하나 자리에 서브쿼리가 두 행 이상 돌려줌",
            Fail::Range => "값이 범위를 벗어남",
            Fail::Loop => "계층 쿼리가 끝나지 않음",
            Fail::Bad => "함수에 줄 수 없는 값",
            Fail::Unknown => "검사기가 모르는 동작",
        }
    }
}

impl Val {
    /// Text.
    pub fn str(s: &str) -> Val {
        Val::Str(Rc::from(s))
    }
    /// A whole number.
    pub fn int(v: i64) -> Val {
        Val::Num(Dec::int(v))
    }
    /// A checked number: `None` is out of range.
    pub fn num(d: Option<Dec>) -> Val {
        d.map_or(Val::Err(Fail::Range), Val::Num)
    }
    /// Is it `NULL`?
    pub fn is_null(&self) -> bool {
        matches!(self, Val::Null)
    }
    /// The number.
    pub fn as_num(&self) -> Option<Dec> {
        if let Val::Num(d) = self { Some(*d) } else { None }
    }
    /// The text.
    pub fn as_str(&self) -> Option<&str> {
        if let Val::Str(s) = self { Some(s) } else { None }
    }
    /// Order of two non-null values of one type (text by code point, i.e. a binary collation).
    pub fn order(&self, o: &Val) -> Ordering {
        match (self, o) {
            (Val::Num(a), Val::Num(b)) => a.cmp(b),
            (Val::Str(a), Val::Str(b)) => a.as_bytes().cmp(b.as_bytes()),
            (Val::Time(a), Val::Time(b)) => a.cmp(b),
            (Val::Bool(a), Val::Bool(b)) => a.cmp(b),
            (Val::Ivl(a), Val::Ivl(b)) => a.span().cmp(&b.span()),
            (Val::Null, Val::Null) => Ordering::Equal,
            _ => self.rank().cmp(&o.rank()),
        }
    }
    fn rank(&self) -> u8 {
        match self {
            Val::Null => 0,
            Val::Bool(_) => 1,
            Val::Num(_) => 2,
            Val::Str(_) => 3,
            Val::Time(_) => 4,
            Val::Ivl(_) => 5,
            Val::Err(_) => 6,
        }
    }
    /// The same value for `GROUP BY`, `DISTINCT` and set operations (`NULL` equals `NULL`).
    pub fn same(&self, o: &Val) -> bool {
        core::mem::discriminant(self) == core::mem::discriminant(o) && self.order(o) == Ordering::Equal
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Year, month and day of a day number.
pub fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}

/// Days in a month.
pub fn month_len(y: i64, m: i64) -> i64 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    days(ny, nm, 1) - days(y, m, 1)
}

/// Year, month, day, hour, minute, second, microsecond.
pub fn parts(t: i64) -> (i64, i64, i64, i64, i64, i64, i64) {
    let (y, m, d) = civil(t.div_euclid(DAY));
    let r = t.rem_euclid(DAY);
    let s = r / 1_000_000;
    (y, m, d, s / 3600, s / 60 % 60, s % 60, r % 1_000_000)
}

/// A date's microseconds, when the fields name a real day.
pub fn date(y: i64, m: i64, d: i64) -> Option<i64> {
    ((1..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= month_len(y, m)).then(|| days(y, m, d) * DAY)
}

/// Add months, keeping the day where the month has it, its last day otherwise.
pub fn add_months(t: i64, n: i64) -> i64 {
    let (y, m, d) = civil(t.div_euclid(DAY));
    let k = y * 12 + m - 1 + n;
    let (y, m) = (k.div_euclid(12), k.rem_euclid(12) + 1);
    days(y, m, d.min(month_len(y, m))) * DAY + t.rem_euclid(DAY)
}

/// ISO text of a time: the date alone when `date_only`, else date and time with any fraction.
pub fn iso(t: i64, date_only: bool) -> String {
    let (y, m, d, h, mi, s, us) = parts(t);
    if date_only {
        return format!("{y:04}-{m:02}-{d:02}");
    }
    let mut o = format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}");
    if us != 0 {
        o.push_str(format!(".{us:06}").trim_end_matches('0'));
    }
    o
}

/// Parse `YYYY-MM-DD[ HH:MI[:SS[.ffffff]]]` (also `YYYYMMDD`, `T` for the blank, `/` for `-`).
pub fn parse_iso(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date_part, time_part) = match s.find([' ', 'T']) {
        Some(i) => (&s[..i], s[i + 1..].trim()),
        None => (s, ""),
    };
    let n = |t: &str| -> Option<i64> { if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) { None } else { t.parse().ok() } };
    let (y, m, d) = if date_part.len() == 8 && date_part.bytes().all(|b| b.is_ascii_digit()) {
        (n(&date_part[..4])?, n(&date_part[4..6])?, n(&date_part[6..])?)
    } else {
        let sep = date_part.chars().find(|c| !c.is_ascii_digit())?;
        if sep != '-' && sep != '/' && sep != '.' {
            return None;
        }
        let mut it = date_part.split(sep);
        let (ys, ms, ds) = (it.next()?, it.next()?, it.next()?);
        if it.next().is_some() || ys.len() != 4 || ms.len() > 2 || ds.len() > 2 {
            return None;
        }
        (n(ys)?, n(ms)?, n(ds)?)
    };
    let mut t = date(y, m, d)?;
    if !time_part.is_empty() {
        let (hms, frac) = time_part.split_once('.').unwrap_or((time_part, ""));
        let mut it = hms.split(':');
        let (h, mi, sec) = (n(it.next()?)?, n(it.next()?)?, it.next().map_or(Some(0), n)?);
        if it.next().is_some() || h > 23 || mi > 59 || sec > 59 || frac.len() > 6 {
            return None;
        }
        let us = if frac.is_empty() { 0 } else { n(frac)? * 10i64.pow(6 - frac.len() as u32) };
        t += ((h * 60 + mi) * 60 + sec) * 1_000_000 + us;
    }
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar() {
        assert_eq!(days(1970, 1, 1), 0);
        for z in -800_000..800_000i64 {
            let (y, m, d) = civil(z);
            assert_eq!(days(y, m, d), z);
        }
        assert_eq!(iso(parse_iso("2026-02-28 13:45:10.5").unwrap(), false), "2026-02-28 13:45:10.5");
        assert_eq!(iso(add_months(parse_iso("2026-01-31").unwrap(), 1), true), "2026-02-28");
        assert_eq!(iso(add_months(parse_iso("2024-03-31").unwrap(), -1), true), "2024-02-29");
        assert!(parse_iso("2026-02-29").is_none() && parse_iso("2026-13-01").is_none());
    }
}
