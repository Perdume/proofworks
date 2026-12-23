//! DATE, DATE-TIME, DURATION and UTC-OFFSET values (RFC 5545 §3.3).
use alloc::format;
use alloc::string::String;

/// A Gregorian calendar date, year 1 to 9999.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub y: u16,
    pub m: u8,
    pub d: u8,
}

/// Days in month `m` of year `y`.
pub fn month_days(y: u16, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

impl Date {
    /// `None` when the date does not exist (`2026-02-29`, month 13, year 0).
    pub fn new(y: u16, m: u8, d: u8) -> Option<Date> {
        (y >= 1 && y <= 9999 && (1..=12).contains(&m) && d >= 1 && d <= month_days(y, m)).then_some(Date { y, m, d })
    }

    /// Days since 1970-01-01 (negative before).
    pub fn days(self) -> i64 {
        let (y, m, d) = (self.y as i64, self.m as i64, self.d as i64);
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date `n` days after 1970-01-01; `None` outside years 1 to 9999.
    pub fn from_days(n: i64) -> Option<Date> {
        let z = n.checked_add(719_468)?;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
        if !(1..=9999).contains(&y) {
            return None;
        }
        Date::new(y as u16, m as u8, d as u8)
    }

    /// The date `n` days later (earlier when negative).
    pub fn add_days(self, n: i64) -> Option<Date> {
        Date::from_days(self.days().checked_add(n)?)
    }

    /// 0 = Monday … 6 = Sunday.
    pub fn weekday(self) -> u8 {
        (self.days() + 3).rem_euclid(7) as u8
    }

    /// `YYYYMMDD`.
    pub fn ics(self) -> String {
        format!("{:04}{:02}{:02}", self.y, self.m, self.d)
    }

    /// `YYYY-MM-DD`.
    pub fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
}

/// A clock time. `s` may be 60 (a leap second, RFC 5545 §3.3.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time {
    pub h: u8,
    pub mi: u8,
    pub s: u8,
}

impl Time {
    pub fn new(h: u8, mi: u8, s: u8) -> Option<Time> {
        (h < 24 && mi < 60 && s <= 60).then_some(Time { h, mi, s })
    }

    pub fn secs(self) -> i64 {
        self.h as i64 * 3600 + self.mi as i64 * 60 + self.s as i64
    }
}

/// How a DATE-TIME is anchored.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Zone {
    /// No `Z`, no `TZID`: the reader's own clock ("floating", §3.3.5 form 1).
    Floating,
    /// `Z`: UTC.
    Utc,
    /// `TZID=...`: a time zone by name.
    Tzid(String),
}

/// A DATE or a DATE-TIME property value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct When {
    pub date: Date,
    /// `None` for a DATE value (an all-day event).
    pub time: Option<Time>,
    /// Always [`Zone::Floating`] for a DATE.
    pub zone: Zone,
}

impl When {
    /// A DATE value.
    pub fn date(date: Date) -> When {
        When { date, time: None, zone: Zone::Floating }
    }

    /// A DATE-TIME value.
    pub fn at(date: Date, time: Time, zone: Zone) -> When {
        When { date, time: Some(time), zone }
    }

    pub fn is_date(&self) -> bool {
        self.time.is_none()
    }

    /// Seconds since 1970-01-01T00:00:00 on the value's own clock (UTC for
    /// `Z`, the zone's wall clock otherwise; a DATE is its midnight).
    pub fn wall_secs(&self) -> i64 {
        self.date.days() * 86_400 + self.time.map_or(0, Time::secs)
    }

    /// `2026-03-02`, `2026-03-02T09:00:00` or `2026-03-02T09:00:00Z` (the
    /// time zone name is not part of it).
    pub fn iso(&self) -> String {
        match self.time {
            None => self.date.iso(),
            Some(t) => format!(
                "{}T{:02}:{:02}:{:02}{}",
                self.date.iso(),
                t.h,
                t.mi,
                t.s,
                if self.zone == Zone::Utc { "Z" } else { "" }
            ),
        }
    }

    /// The value as written in a content line (`20260302`, `20260302T090000`,
    /// `20260302T000000Z`); the `TZID` parameter is not part of it.
    pub fn ics(&self) -> String {
        match self.time {
            None => self.date.ics(),
            Some(t) => format!(
                "{}T{:02}{:02}{:02}{}",
                self.date.ics(),
                t.h,
                t.mi,
                t.s,
                if self.zone == Zone::Utc { "Z" } else { "" }
            ),
        }
    }

    pub fn tzid(&self) -> Option<&str> {
        match &self.zone {
            Zone::Tzid(t) => Some(t),
            _ => None,
        }
    }
}

fn digits(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Reads `YYYYMMDD`. The reason is in Korean.
pub fn parse_date(s: &str) -> Result<Date, &'static str> {
    let b = s.as_bytes();
    if b.len() == 10 && b[4] == b'-' && b[7] == b'-' {
        return Err("날짜는 20260302처럼 - 없이 써야 해요");
    }
    if b.len() != 8 || !b.iter().all(u8::is_ascii_digit) {
        return Err("날짜는 숫자 8자리(YYYYMMDD)여야 해요");
    }
    let (y, m, d) = (digits(&s[..4]).unwrap_or(0), digits(&s[4..6]).unwrap_or(0), digits(&s[6..]).unwrap_or(0));
    Date::new(y as u16, m as u8, d as u8).ok_or("없는 날짜예요")
}

/// Reads `YYYYMMDDTHHMMSS` with an optional `Z`; `true` for UTC.
pub fn parse_date_time(s: &str) -> Result<(Date, Time, bool), &'static str> {
    let (body, utc) = match s.strip_suffix('Z').or_else(|| s.strip_suffix('z')) {
        Some(b) => (b, true),
        None => (s, false),
    };
    let Some((d, t)) = body.split_once(['T', 't']) else {
        if body.len() > 8 && body.contains([' ', ':', '-']) {
            return Err("날짜와 시각은 20260302T090000처럼 써야 해요");
        }
        return Err("날짜와 시각 사이에 T가 없어요");
    };
    let date = parse_date(d)?;
    if t.len() == 4 && t.bytes().all(|b| b.is_ascii_digit()) {
        return Err("시각은 T090000처럼 초까지 6자리로 써야 해요");
    }
    if t.len() != 6 || !t.bytes().all(|b| b.is_ascii_digit()) {
        if t.contains(':') {
            return Err("시각은 090000처럼 : 없이 써야 해요");
        }
        return Err("시각은 숫자 6자리(HHMMSS)여야 해요");
    }
    let time =
        Time::new(digits(&t[..2]).unwrap_or(99) as u8, digits(&t[2..4]).unwrap_or(99) as u8, digits(&t[4..]).unwrap_or(99) as u8)
            .ok_or("없는 시각이에요")?;
    Ok((date, time, utc))
}

/// Reads a DTSTART/DTEND/DUE/RECURRENCE-ID value with its `VALUE` and
/// `TZID` parameters. A `TZID` stands on a local time only (RFC 5545
/// §3.2.19): beside a DATE or a `Z` time it is an error, as some readers go
/// by it and some do not.
pub fn parse_when(value: &str, value_param: Option<&str>, tzid: Option<&str>) -> Result<When, &'static str> {
    let v = value.trim();
    let tzid = tzid.filter(|t| !t.is_empty());
    let want_date = value_param.is_some_and(|p| p.eq_ignore_ascii_case("DATE"));
    if want_date || (v.len() == 8 && !v.contains(['T', 't'])) || (v.len() == 10 && v.as_bytes()[4] == b'-') {
        if want_date && v.contains(['T', 't']) {
            return Err("VALUE=DATE인데 시각이 붙어 있어요");
        }
        let date = parse_date(v)?;
        return if tzid.is_none() { Ok(When::date(date)) } else { Err("날짜만 있는 값에는 시간대(TZID)를 쓸 수 없어요") };
    }
    let (date, time, utc) = parse_date_time(v)?;
    let zone = match (utc, tzid) {
        (true, Some(_)) => return Err("UTC 시각(Z)에 시간대(TZID)를 함께 썼어요. 앱마다 다른 시각으로 읽어요"),
        (true, None) => Zone::Utc,
        (false, Some(t)) => Zone::Tzid(String::from(t)),
        (false, None) => Zone::Floating,
    };
    Ok(When::at(date, time, zone))
}

/// A DURATION value (RFC 5545 §3.3.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Duration {
    pub neg: bool,
    pub weeks: u32,
    pub days: u32,
    /// Hours, minutes and seconds together.
    pub secs: u32,
}

impl Duration {
    /// The length in seconds, a day counted as 86,400 seconds.
    pub fn total_secs(&self) -> i64 {
        let t = (self.weeks as i64 * 7 + self.days as i64) * 86_400 + self.secs as i64;
        if self.neg { -t } else { t }
    }

    /// The canonical form: `P1D`, `PT1H30M`, `-PT15M`, `PT0S`.
    pub fn ics(&self) -> String {
        let mut s = String::new();
        if self.neg {
            s.push('-');
        }
        s.push('P');
        if self.weeks > 0 {
            s.push_str(&format!("{}W", self.weeks));
        }
        if self.days > 0 {
            s.push_str(&format!("{}D", self.days));
        }
        let (h, m, sec) = (self.secs / 3600, self.secs / 60 % 60, self.secs % 60);
        if self.secs > 0 || (self.weeks == 0 && self.days == 0) {
            s.push('T');
            if h > 0 {
                s.push_str(&format!("{h}H"));
            }
            if m > 0 {
                s.push_str(&format!("{m}M"));
            }
            if sec > 0 || self.secs == 0 {
                s.push_str(&format!("{sec}S"));
            }
        }
        s
    }
}

/// Reads `[+-]P[nW][nD][T[nH][nM][nS]]` (at least one part).
pub fn parse_duration(s: &str) -> Result<Duration, &'static str> {
    const BAD: &str = "기간은 P1D, PT1H30M, -PT15M처럼 써야 해요";
    let mut d = Duration::default();
    let mut rest = s.trim();
    if let Some(r) = rest.strip_prefix('-') {
        d.neg = true;
        rest = r;
    } else if let Some(r) = rest.strip_prefix('+') {
        rest = r;
    }
    let mut rest = rest.strip_prefix(['P', 'p']).ok_or(BAD)?;
    let mut any = false;
    let mut in_time = false;
    let mut order = 0u8; // W D | H M S, each at most once and in this order
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix(['T', 't']) {
            if in_time || r.is_empty() {
                return Err(BAD);
            }
            in_time = true;
            rest = r;
            continue;
        }
        let n = rest.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 || n > 9 {
            return Err(BAD);
        }
        let v: u32 = rest[..n].parse().map_err(|_| BAD)?;
        let unit = rest.as_bytes().get(n).copied().ok_or(BAD)?.to_ascii_uppercase();
        let rank = match (in_time, unit) {
            (false, b'W') => 1,
            (false, b'D') => 2,
            (true, b'H') => 3,
            (true, b'M') => 4,
            (true, b'S') => 5,
            _ => return Err(BAD),
        };
        if rank <= order {
            return Err(BAD);
        }
        order = rank;
        let add = match unit {
            b'W' => {
                d.weeks = v;
                0
            }
            b'D' => {
                d.days = v;
                0
            }
            b'H' => v.checked_mul(3600).ok_or(BAD)?,
            b'M' => v.checked_mul(60).ok_or(BAD)?,
            _ => v,
        };
        d.secs = d.secs.checked_add(add).ok_or(BAD)?;
        any = true;
        rest = &rest[n + 1..];
    }
    if !any {
        return Err(BAD);
    }
    Ok(d)
}

/// Reads a UTC offset `+HHMM` or `+HHMMSS` into seconds east of UTC.
pub fn parse_offset(s: &str) -> Result<i32, &'static str> {
    const BAD: &str = "시차는 +0900처럼 써야 해요";
    let s = s.trim();
    let (sign, body) = match s.as_bytes().first() {
        Some(b'+') => (1, &s[1..]),
        Some(b'-') => (-1, &s[1..]),
        _ => return Err(BAD),
    };
    if !(body.len() == 4 || body.len() == 6) || !body.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD);
    }
    let h: i32 = body[..2].parse().map_err(|_| BAD)?;
    let m: i32 = body[2..4].parse().map_err(|_| BAD)?;
    let sec: i32 = if body.len() == 6 { body[4..].parse().map_err(|_| BAD)? } else { 0 };
    if h > 23 || m > 59 || sec > 59 {
        return Err(BAD);
    }
    Ok(sign * (h * 3600 + m * 60 + sec))
}
