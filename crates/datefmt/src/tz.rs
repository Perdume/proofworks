//! Time zones without a time zone library: fixed offsets, POSIX `TZ` rule
//! strings and TZif files (RFC 8536, versions 1 to 4), with the
//! abbreviation (`EST`, `KST`, `+0530`) in force at each instant.
//!
//! Adapted from `cronspec::tz`, which answers the scheduling questions; a
//! formatter only needs "offset, abbreviation and DST flag at an instant".

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::civil::{days_from_civil, days_in_month, is_leap, weekday0};

/// What a zone says about one instant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZoneState {
    /// UTC offset in seconds, east positive.
    pub offset: i32,
    /// Daylight saving time in force.
    pub dst: bool,
    /// The tz database abbreviation, e.g. `EST`, `GMT`, `+0530`.
    pub abbr: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// `Jn`: day 1..=365, February 29 never counted.
    Julian1(u16, i32),
    /// `n`: day 0..=365, February 29 counted.
    Julian0(u16, i32),
    /// `Mm.w.d`: month, week 1..=5 (5 = last), weekday (Sunday = 0).
    Month(u8, u8, u8, i32),
}

impl Rule {
    fn local_in(&self, year: i64) -> i64 {
        let (day, time) = match *self {
            Rule::Julian1(n, t) => {
                let mut d = days_from_civil(year, 1, 1) + n as i64 - 1;
                if is_leap(year) && n >= 60 {
                    d += 1;
                }
                (d, t)
            }
            Rule::Julian0(n, t) => (days_from_civil(year, 1, 1) + n as i64, t),
            Rule::Month(m, w, wd, t) => {
                let first = days_from_civil(year, m as u32, 1);
                let delta = (wd as i64 - weekday0(first) as i64).rem_euclid(7);
                let mut d = first + delta + 7 * (w as i64 - 1);
                let last = first + days_in_month(year, m as u32) as i64 - 1;
                while d > last {
                    d -= 7;
                }
                (d, t)
            }
        };
        day * 86_400 + time as i64
    }
}

/// A POSIX TZ rule such as `EST5EDT,M3.2.0,M11.1.0`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Posix {
    std_name: String,
    std_off: i32,
    dst: Option<(String, i32, Rule, Rule)>,
}

impl Posix {
    fn parse(s: &str) -> Option<Posix> {
        let mut p = Cursor { b: s.as_bytes(), i: 0 };
        let std_name = p.name()?;
        let std_off = -p.hms(24)?;
        if p.done() {
            return Some(Posix { std_name, std_off, dst: None });
        }
        let dst_name = p.name()?;
        let dst_off = if p.peek().is_some_and(|c| c == b'+' || c == b'-' || c.is_ascii_digit()) { -p.hms(24)? } else { std_off + 3600 };
        let (start, end) = if p.done() {
            (Rule::Month(3, 2, 0, 7200), Rule::Month(11, 1, 0, 7200))
        } else {
            p.eat(b',')?;
            let a = p.rule()?;
            p.eat(b',')?;
            let b = p.rule()?;
            (a, b)
        };
        if !p.done() {
            return None;
        }
        Some(Posix { std_name, std_off, dst: Some((dst_name, dst_off, start, end)) })
    }

    fn state_at(&self, t: i64) -> ZoneState {
        let Some((dst_name, dst_off, start, end)) = &self.dst else {
            return ZoneState { offset: self.std_off, dst: false, abbr: self.std_name.clone() };
        };
        let y = crate::civil::civil_from_days((t + self.std_off as i64).div_euclid(86_400)).0;
        let mut in_dst = None;
        for yy in [y - 1, y, y + 1] {
            let s = start.local_in(yy) - self.std_off as i64;
            let e = end.local_in(yy) - *dst_off as i64;
            let mut ev = [(s, true), (e, false)];
            if ev[0].0 > ev[1].0 {
                ev.swap(0, 1);
            }
            for (at, d) in ev {
                if at <= t {
                    in_dst = Some(d);
                }
            }
        }
        if in_dst.unwrap_or(true) {
            ZoneState { offset: *dst_off, dst: true, abbr: dst_name.clone() }
        } else {
            ZoneState { offset: self.std_off, dst: false, abbr: self.std_name.clone() }
        }
    }
}

struct Cursor<'a> {
    b: &'a [u8],
    i: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn done(&self) -> bool {
        self.i == self.b.len()
    }
    fn eat(&mut self, c: u8) -> Option<()> {
        (self.peek()? == c).then(|| self.i += 1)
    }
    fn name(&mut self) -> Option<String> {
        if self.peek()? == b'<' {
            self.i += 1;
            let start = self.i;
            while self.peek()? != b'>' {
                self.i += 1;
            }
            let n = core::str::from_utf8(&self.b[start..self.i]).ok()?.to_string();
            self.i += 1;
            return Some(n);
        }
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        (self.i - start >= 3).then(|| core::str::from_utf8(&self.b[start..self.i]).unwrap().to_string())
    }
    fn num(&mut self) -> Option<i32> {
        let start = self.i;
        let mut v: i32 = 0;
        while let Some(c) = self.peek().filter(u8::is_ascii_digit) {
            v = v.checked_mul(10)?.checked_add((c - b'0') as i32)?;
            self.i += 1;
        }
        (self.i > start).then_some(v)
    }
    fn hms(&mut self, max_h: i32) -> Option<i32> {
        let neg = match self.peek()? {
            b'-' => {
                self.i += 1;
                true
            }
            b'+' => {
                self.i += 1;
                false
            }
            _ => false,
        };
        let h = self.num()?;
        if h > max_h {
            return None;
        }
        let mut v = h * 3600;
        if self.eat(b':').is_some() {
            v += self.num()? * 60;
            if self.eat(b':').is_some() {
                v += self.num()?;
            }
        }
        Some(if neg { -v } else { v })
    }
    fn rule(&mut self) -> Option<Rule> {
        let r = match self.peek()? {
            b'J' => {
                self.i += 1;
                let n = self.num()?;
                (1..=365).contains(&n).then_some(())?;
                Rule::Julian1(n as u16, 0)
            }
            b'M' => {
                self.i += 1;
                let m = self.num()?;
                self.eat(b'.')?;
                let w = self.num()?;
                self.eat(b'.')?;
                let d = self.num()?;
                ((1..=12).contains(&m) && (1..=5).contains(&w) && (0..=6).contains(&d)).then_some(())?;
                Rule::Month(m as u8, w as u8, d as u8, 0)
            }
            _ => {
                let n = self.num()?;
                (0..=365).contains(&n).then_some(())?;
                Rule::Julian0(n as u16, 0)
            }
        };
        let t = if self.eat(b'/').is_some() { self.hms(167)? } else { 7200 };
        Some(match r {
            Rule::Julian1(n, _) => Rule::Julian1(n, t),
            Rule::Julian0(n, _) => Rule::Julian0(n, t),
            Rule::Month(m, w, d, _) => Rule::Month(m, w, d, t),
        })
    }
}

/// A time zone: an IANA-style identifier plus the rules that give the offset
/// and abbreviation at any instant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    id: String,
    /// Explicit transitions: (utc instant, index into `types`).
    trans: Vec<(i64, usize)>,
    types: Vec<ZoneState>,
    footer: Option<Posix>,
}

/// Why a zone could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneError {
    /// Not a POSIX TZ rule string.
    BadPosix,
    /// Not a TZif file.
    BadTzif,
    /// No such zone in the tz database directory or the built-in table.
    NotFound,
}

impl core::fmt::Display for ZoneError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            ZoneError::BadPosix => "not a POSIX TZ rule",
            ZoneError::BadTzif => "not a TZif file",
            ZoneError::NotFound => "unknown time zone",
        })
    }
}

/// Current rules of common zones, for builds without a tz database (wasm,
/// `no_std`). Each rule is the zone's POSIX footer in tzdata 2025; it is
/// exact for instants after the zone's last rule change (2007 for the US
/// zones, 1996 for the EU zones, 1988 for Korea, 1945 for India).
const BUILTIN: &[(&str, &str)] = &[
    ("UTC", "UTC0"),
    ("Etc/UTC", "UTC0"),
    ("GMT", "GMT0"),
    ("Etc/GMT", "GMT0"),
    ("America/New_York", "EST5EDT,M3.2.0,M11.1.0"),
    ("America/Chicago", "CST6CDT,M3.2.0,M11.1.0"),
    ("America/Denver", "MST7MDT,M3.2.0,M11.1.0"),
    ("America/Phoenix", "MST7"),
    ("America/Los_Angeles", "PST8PDT,M3.2.0,M11.1.0"),
    ("America/Anchorage", "AKST9AKDT,M3.2.0,M11.1.0"),
    ("Pacific/Honolulu", "HST10"),
    ("America/St_Johns", "NST3:30NDT,M3.2.0,M11.1.0"),
    ("America/Toronto", "EST5EDT,M3.2.0,M11.1.0"),
    ("America/Sao_Paulo", "<-03>3"),
    ("America/Mexico_City", "CST6"),
    ("Europe/London", "GMT0BST,M3.5.0/1,M10.5.0"),
    ("Europe/Dublin", "IST-1GMT0,M10.5.0,M3.5.0/1"),
    ("Europe/Lisbon", "WET0WEST,M3.5.0/1,M10.5.0"),
    ("Europe/Paris", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Europe/Berlin", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Europe/Madrid", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Europe/Rome", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Europe/Amsterdam", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Europe/Stockholm", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Europe/Warsaw", "CET-1CEST,M3.5.0,M10.5.0/3"),
    ("Europe/Athens", "EET-2EEST,M3.5.0/3,M10.5.0/4"),
    ("Europe/Kyiv", "EET-2EEST,M3.5.0/3,M10.5.0/4"),
    ("Europe/Istanbul", "<+03>-3"),
    ("Europe/Moscow", "MSK-3"),
    ("Asia/Dubai", "<+04>-4"),
    ("Asia/Kolkata", "IST-5:30"),
    ("Asia/Kathmandu", "<+0545>-5:45"),
    ("Asia/Bangkok", "<+07>-7"),
    ("Asia/Jakarta", "WIB-7"),
    ("Asia/Shanghai", "CST-8"),
    ("Asia/Hong_Kong", "HKT-8"),
    ("Asia/Taipei", "CST-8"),
    ("Asia/Singapore", "<+08>-8"),
    ("Asia/Manila", "PST-8"),
    ("Asia/Seoul", "KST-9"),
    ("Asia/Tokyo", "JST-9"),
    ("Australia/Perth", "AWST-8"),
    ("Australia/Adelaide", "ACST-9:30ACDT,M10.1.0,M4.1.0/3"),
    ("Australia/Brisbane", "AEST-10"),
    ("Australia/Sydney", "AEST-10AEDT,M10.1.0,M4.1.0/3"),
    ("Australia/Lord_Howe", "<+1030>-10:30<+11>-11,M10.1.0,M4.1.0"),
    ("Pacific/Auckland", "NZST-12NZDT,M9.5.0,M4.1.0/3"),
    ("Pacific/Chatham", "<+1245>-12:45<+1345>,M9.5.0/2:45,M4.1.0/3:45"),
    ("Africa/Cairo", "EET-2EEST,M4.5.5/0,M10.5.4/24"),
    ("Africa/Johannesburg", "SAST-2"),
    ("Africa/Lagos", "WAT-1"),
    ("Africa/Nairobi", "EAT-3"),
];

impl Zone {
    /// Coordinated Universal Time, abbreviation `UTC`.
    pub fn utc() -> Zone {
        Zone::fixed("UTC", 0, "UTC")
    }

    /// A zone with one offset and abbreviation forever.
    pub fn fixed(id: &str, offset: i32, abbr: &str) -> Zone {
        Zone { id: id.into(), trans: Vec::new(), types: alloc::vec![ZoneState { offset, dst: false, abbr: abbr.into() }], footer: None }
    }

    /// A zone from a POSIX TZ rule string alone.
    pub fn posix(id: &str, rule: &str) -> Result<Zone, ZoneError> {
        let p = Posix::parse(rule).ok_or(ZoneError::BadPosix)?;
        Ok(Zone { id: id.into(), trans: Vec::new(), types: Vec::new(), footer: Some(p) })
    }

    /// A zone from the bytes of a TZif file (RFC 8536).
    pub fn tzif(id: &str, data: &[u8]) -> Result<Zone, ZoneError> {
        parse_tzif(id, data).ok_or(ZoneError::BadTzif)
    }

    /// One of the built-in current-rule zones (see the table in the source),
    /// or a fixed offset written `+09:00`, `-0330`, `UTC+9`, `GMT-05:00`.
    pub fn builtin(id: &str) -> Result<Zone, ZoneError> {
        if let Some((_, r)) = BUILTIN.iter().find(|(n, _)| *n == id) {
            return Zone::posix(id, r);
        }
        if let Some(off) = parse_offset_id(id) {
            return Ok(Zone::fixed(id, off, &crate::spec::offset_abbr(off)));
        }
        Err(ZoneError::NotFound)
    }

    /// Load `<TZDIR or /usr/share/zoneinfo>/<id>`; fall back to the built-in
    /// table and to fixed offsets, then to `<id>` read as a POSIX rule.
    #[cfg(feature = "std")]
    pub fn load(id: &str) -> Result<Zone, ZoneError> {
        if id == "UTC" || id == "Z" {
            return Ok(Zone::utc());
        }
        if let Some(off) = parse_offset_id(id) {
            return Ok(Zone::fixed(id, off, &crate::spec::offset_abbr(off)));
        }
        if !id.contains("..") && !id.starts_with('/') && !id.is_empty() {
            let dir = std::env::var("TZDIR").unwrap_or_else(|_| "/usr/share/zoneinfo".into());
            if let Ok(b) = std::fs::read(std::path::Path::new(&dir).join(id)) {
                return Zone::tzif(id, &b);
            }
        }
        Zone::builtin(id).or_else(|_| Zone::posix(id, id).map_err(|_| ZoneError::NotFound))
    }

    /// The identifier the zone was built with (`America/New_York`, `UTC`).
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The zone's base (standard) offset as .NET's `TimeZoneInfo.BaseUtcOffset`
    /// reads a TZif file: the smaller offset of the POSIX footer (Europe/
    /// Dublin's GMT, not its "standard" IST), else the last type's offset.
    pub fn base_offset(&self) -> i32 {
        match (&self.footer, self.trans.last()) {
            (Some(p), _) => match &p.dst {
                Some((_, d, _, _)) => p.std_off.min(*d),
                None => p.std_off,
            },
            (None, Some(&(_, ty))) => self.types[ty].offset,
            (None, None) => self.types.first().map_or(0, |t| t.offset),
        }
    }

    /// Offset, DST flag and abbreviation in force at Unix time `t`.
    pub fn state_at(&self, t: i64) -> ZoneState {
        match self.trans.last() {
            Some(&(last, ty)) if t >= last => match &self.footer {
                Some(p) => p.state_at(t),
                None => self.types[ty].clone(),
            },
            Some(_) => {
                let i = self.trans.partition_point(|&(at, _)| at <= t);
                if i == 0 { self.types[0].clone() } else { self.types[self.trans[i - 1].1].clone() }
            }
            None => match &self.footer {
                Some(p) => p.state_at(t),
                None => self.types[0].clone(),
            },
        }
    }
}

/// `+09:00`, `-0330`, `+9`, `UTC+9`, `GMT-05:00` → seconds east.
fn parse_offset_id(s: &str) -> Option<i32> {
    let s = s.strip_prefix("UTC").or_else(|| s.strip_prefix("GMT")).unwrap_or(s);
    let (neg, rest) = match s.as_bytes().first()? {
        b'+' => (false, &s[1..]),
        b'-' => (true, &s[1..]),
        _ => return None,
    };
    let digits: String = rest.chars().filter(|c| *c != ':').collect();
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) || rest.bytes().filter(|&c| c == b':').count() > 2 {
        return None;
    }
    let (h, m, sec) = if rest.contains(':') {
        let mut it = rest.split(':');
        let h: i32 = it.next()?.parse().ok()?;
        let m: i32 = it.next().map_or(Some(0), |x| x.parse().ok())?;
        let sec: i32 = it.next().map_or(Some(0), |x| x.parse().ok())?;
        (h, m, sec)
    } else {
        match digits.len() {
            1 | 2 => (digits.parse().ok()?, 0, 0),
            4 => (digits[..2].parse().ok()?, digits[2..].parse().ok()?, 0),
            6 => (digits[..2].parse().ok()?, digits[2..4].parse().ok()?, digits[4..].parse().ok()?),
            _ => return None,
        }
    };
    if h > 18 || m > 59 || sec > 59 {
        return None;
    }
    let v = h * 3600 + m * 60 + sec;
    Some(if neg { -v } else { v })
}

fn parse_tzif(id: &str, d: &[u8]) -> Option<Zone> {
    fn be32(d: &[u8], i: usize) -> Option<i64> {
        Some(i32::from_be_bytes(d.get(i..i + 4)?.try_into().ok()?) as i64)
    }
    fn be64(d: &[u8], i: usize) -> Option<i64> {
        Some(i64::from_be_bytes(d.get(i..i + 8)?.try_into().ok()?))
    }
    struct Hdr {
        isut: usize,
        isstd: usize,
        leap: usize,
        time: usize,
        typ: usize,
        chr: usize,
    }
    fn hdr(d: &[u8], at: usize) -> Option<Hdr> {
        if d.get(at..at + 4)? != b"TZif" {
            return None;
        }
        let c = |k: usize| be32(d, at + 20 + 4 * k).map(|v| v as usize);
        Some(Hdr { isut: c(0)?, isstd: c(1)?, leap: c(2)?, time: c(3)?, typ: c(4)?, chr: c(5)? })
    }
    let h1 = hdr(d, 0)?;
    let version = *d.get(4)?;
    let (h, base, tsize) = if version >= b'2' {
        let v1len = h1.time * 5 + h1.typ * 6 + h1.chr + h1.leap * 8 + h1.isstd + h1.isut;
        let at = 44 + v1len;
        (hdr(d, at)?, at + 44, 8)
    } else {
        (h1, 44, 4)
    };
    if h.typ == 0 {
        return None;
    }
    let mut p = base;
    let mut times = Vec::with_capacity(h.time);
    for _ in 0..h.time {
        times.push(if tsize == 8 { be64(d, p)? } else { be32(d, p)? });
        p += tsize;
    }
    let idx = d.get(p..p + h.time)?.to_vec();
    p += h.time;
    let mut raw = Vec::with_capacity(h.typ);
    for _ in 0..h.typ {
        raw.push((be32(d, p)? as i32, *d.get(p + 4)? != 0, *d.get(p + 5)? as usize));
        p += 6;
    }
    let chars = d.get(p..p + h.chr)?;
    p += h.chr + h.leap * (tsize + 4) + h.isstd + h.isut;
    let mut types = Vec::with_capacity(raw.len());
    for (off, dst, ai) in raw {
        let tail = chars.get(ai..)?;
        let end = tail.iter().position(|&c| c == 0)?;
        types.push(ZoneState { offset: off, dst, abbr: core::str::from_utf8(&tail[..end]).ok()?.to_string() });
    }
    let footer = if version >= b'2' {
        let rest = d.get(p..)?;
        let s = rest.strip_prefix(b"\n")?;
        let end = s.iter().position(|&c| c == b'\n')?;
        let tz = core::str::from_utf8(&s[..end]).ok()?;
        if tz.is_empty() { None } else { Some(Posix::parse(tz)?) }
    } else {
        None
    };
    let mut trans = Vec::with_capacity(times.len());
    for (k, &t) in times.iter().enumerate() {
        let ty = idx[k] as usize;
        types.get(ty)?;
        trans.push((t, ty));
    }
    Some(Zone { id: id.into(), trans, types, footer })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_rules_and_offsets() {
        let z = Zone::builtin("America/New_York").unwrap();
        // 2026-03-08 06:59:59Z is 01:59:59 EST; one second later 03:00 EDT.
        assert_eq!(z.state_at(1_772_953_199), ZoneState { offset: -18_000, dst: false, abbr: "EST".into() });
        assert_eq!(z.state_at(1_772_953_200), ZoneState { offset: -14_400, dst: true, abbr: "EDT".into() });
        let z = Zone::builtin("Europe/Dublin").unwrap();
        // Dublin's "standard" time is summer time (negative DST in winter).
        assert_eq!(z.state_at(1_767_013_509).abbr, "GMT");
        assert_eq!(parse_offset_id("+09:00"), Some(32_400));
        assert_eq!(parse_offset_id("-0330"), Some(-12_600));
        assert_eq!(parse_offset_id("UTC+9"), Some(32_400));
        assert_eq!(parse_offset_id("Asia/Seoul"), None);
    }
}
