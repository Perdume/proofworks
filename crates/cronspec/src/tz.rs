//! Time zones without a time zone library: POSIX `TZ` rule strings and
//! TZif files (RFC 8536, versions 1 to 4), parsed from bytes.
//!
//! The scheduler needs three questions answered: the UTC offset at an
//! instant, what a wall-clock reading maps to (one instant, none because it
//! falls in a gap, or two because it falls in a fold), and the zone period
//! around an instant (for emulating Go's `time.Date`).

use alloc::string::String;
use alloc::vec::Vec;

use crate::civil::{days_from_civil, days_in_month, weekday};

/// A POSIX `TZ` rule such as `EST5EDT,M3.2.0,M11.1.0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Posix {
    /// Standard-time UTC offset in seconds (east positive).
    pub std_off: i32,
    /// Daylight time: offset, start rule, end rule.
    pub dst: Option<(i32, Rule, Rule)>,
}

/// A transition date rule with its local time of day (seconds, may be
/// negative or past 24 h as TZif v3 allows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// `Jn`: day 1..=365, February 29 never counted.
    Julian1(u16, i32),
    /// `n`: day 0..=365, February 29 counted.
    Julian0(u16, i32),
    /// `Mm.w.d`: month, week 1..=5 (5 = last), weekday (Sunday = 0).
    Month(u8, u8, u8, i32),
}

impl Rule {
    /// The rule's local wall time in `year`, as seconds since the epoch.
    fn local_in(&self, year: i64) -> i64 {
        let (day, time) = match *self {
            Rule::Julian1(n, t) => {
                let mut d = days_from_civil(year, 1, 1) + n as i64 - 1;
                if crate::civil::is_leap(year) && n >= 60 {
                    d += 1;
                }
                (d, t)
            }
            Rule::Julian0(n, t) => (days_from_civil(year, 1, 1) + n as i64, t),
            Rule::Month(m, w, wd, t) => {
                let first = days_from_civil(year, m as u32, 1);
                let delta = (wd as i64 - weekday(first) as i64).rem_euclid(7);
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

impl Posix {
    /// Parse a POSIX TZ string (the footer of a TZif file or a `TZ` value).
    pub fn parse(s: &str) -> Option<Posix> {
        let mut p = Cursor { b: s.as_bytes(), i: 0 };
        p.name()?;
        let std_off = -p.hms(24)?;
        if p.done() {
            return Some(Posix { std_off, dst: None });
        }
        p.name()?;
        let dst_off = if p.peek().is_some_and(|c| c == b'+' || c == b'-' || c.is_ascii_digit()) { -p.hms(24)? } else { std_off + 3600 };
        let (start, end) = if p.done() {
            // POSIX leaves the default rule to the implementation; glibc uses
            // the US rule.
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
        Some(Posix { std_off, dst: Some((dst_off, start, end)) })
    }

    /// The two transitions of `year` as (utc instant, offset after).
    fn year_transitions(&self, year: i64) -> Option<[(i64, i32); 2]> {
        let (dst_off, start, end) = self.dst?;
        // The start rule is in standard time, the end rule in daylight time.
        let s = (start.local_in(year) - self.std_off as i64, dst_off);
        let e = (end.local_in(year) - dst_off as i64, self.std_off);
        Some(if s.0 <= e.0 { [s, e] } else { [e, s] })
    }

    pub fn offset_at(&self, t: i64) -> i32 {
        let Some((dst_off, _, _)) = self.dst else { return self.std_off };
        let y = crate::civil::Civil::from_secs(t).year;
        // Last transition at or before t, looking back one year at most.
        let mut off = None;
        for yy in [y - 1, y, y + 1] {
            for (at, o) in self.year_transitions(yy).unwrap() {
                if at <= t {
                    off = Some(o);
                }
            }
        }
        // A rule set whose two transitions coincide means "always daylight".
        off.unwrap_or(dst_off)
    }

    /// Transitions with `a <= at < b` as (at, offset before, offset after).
    fn transitions(&self, a: i64, b: i64, out: &mut Vec<(i64, i32, i32)>) {
        if self.dst.is_none() {
            return;
        }
        let (ya, yb) = (crate::civil::Civil::from_secs(a).year - 1, crate::civil::Civil::from_secs(b).year + 1);
        for y in ya..=yb {
            for (at, o) in self.year_transitions(y).unwrap() {
                if at >= a && at < b {
                    let before = self.offset_at(at - 1);
                    if before != o {
                        out.push((at, before, o));
                    }
                }
            }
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
    fn name(&mut self) -> Option<()> {
        if self.peek()? == b'<' {
            self.i += 1;
            while self.peek()? != b'>' {
                self.i += 1;
            }
            self.i += 1;
            return Some(());
        }
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        (self.i - start >= 3).then_some(())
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
    /// `[+-]hh[:mm[:ss]]` in seconds, POSIX sign (positive = west).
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

/// What a wall-clock reading means in a zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalResult {
    /// Exactly one instant.
    Unique(i64),
    /// The reading was skipped: the clock jumped from `before` to `after`
    /// offset at instant `at`.
    Gap { at: i64, before: i32, after: i32 },
    /// The reading happened twice: first at `early`, again at `late`.
    Fold { early: i64, late: i64 },
}

/// A time zone: explicit transitions (from TZif) followed by a POSIX rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    name: String,
    /// Explicit transitions: (utc instant, offset from then on).
    trans: Vec<(i64, i32)>,
    /// Offset before the first explicit transition.
    initial: i32,
    /// Rule for instants after the last explicit transition.
    footer: Option<Posix>,
    /// Smallest and largest offset the zone ever uses.
    span: (i32, i32),
}

/// Why a zone could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneError {
    BadPosix,
    BadTzif,
    NotFound,
}

impl Zone {
    pub fn utc() -> Zone {
        Zone::fixed("UTC", 0)
    }

    pub fn fixed(name: &str, off: i32) -> Zone {
        Zone { name: name.into(), trans: Vec::new(), initial: off, footer: None, span: (off, off) }
    }

    /// A zone from a POSIX TZ rule string alone.
    pub fn posix(name: &str, rule: &str) -> Result<Zone, ZoneError> {
        let p = Posix::parse(rule).ok_or(ZoneError::BadPosix)?;
        let span = match p.dst {
            Some((d, _, _)) => (p.std_off.min(d), p.std_off.max(d)),
            None => (p.std_off, p.std_off),
        };
        Ok(Zone { name: name.into(), trans: Vec::new(), initial: p.std_off, footer: Some(p), span })
    }

    /// A zone from the bytes of a TZif file (RFC 8536).
    pub fn tzif(name: &str, data: &[u8]) -> Result<Zone, ZoneError> {
        parse_tzif(name, data).ok_or(ZoneError::BadTzif)
    }

    /// Load `<TZDIR or /usr/share/zoneinfo>/<name>`. `UTC` always works;
    /// `<name>` may also be a POSIX rule string such as `EST5EDT,M3.2.0,M11.1.0`.
    #[cfg(feature = "std")]
    pub fn load(name: &str) -> Result<Zone, ZoneError> {
        if name == "UTC" || name == "Etc/UTC" || name == "Z" {
            return Ok(Zone::utc());
        }
        if name.contains("..") || name.starts_with('/') {
            return Err(ZoneError::NotFound);
        }
        let dir = std::env::var("TZDIR").unwrap_or_else(|_| "/usr/share/zoneinfo".into());
        match std::fs::read(std::path::Path::new(&dir).join(name)) {
            Ok(b) => Zone::tzif(name, &b),
            Err(_) => Zone::posix(name, name).map_err(|_| ZoneError::NotFound),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The smallest and largest UTC offset this zone uses.
    pub fn offset_span(&self) -> (i32, i32) {
        self.span
    }

    pub fn is_fixed(&self) -> bool {
        self.span.0 == self.span.1
    }

    /// UTC offset (seconds east) in force at instant `t`.
    pub fn offset_at(&self, t: i64) -> i32 {
        match self.trans.last() {
            Some(&(last, off)) if t >= last => match &self.footer {
                Some(p) => p.offset_at(t),
                None => off,
            },
            Some(_) => {
                let i = self.trans.partition_point(|&(at, _)| at <= t);
                if i == 0 { self.initial } else { self.trans[i - 1].1 }
            }
            None => match &self.footer {
                Some(p) => p.offset_at(t),
                None => self.initial,
            },
        }
    }

    /// Offset-changing transitions with `a <= at < b`, as (at, before, after).
    pub fn transitions(&self, a: i64, b: i64) -> Vec<(i64, i32, i32)> {
        let mut out = Vec::new();
        let lo = self.trans.partition_point(|&(at, _)| at < a);
        for k in lo..self.trans.len() {
            let (at, off) = self.trans[k];
            if at >= b {
                break;
            }
            let before = if k == 0 { self.initial } else { self.trans[k - 1].1 };
            if before != off {
                out.push((at, before, off));
            }
        }
        if let Some(p) = &self.footer {
            let from = match self.trans.last() {
                Some(&(last, _)) => a.max(last + 1),
                None => a,
            };
            if from < b {
                let mut tail = Vec::new();
                p.transitions(from, b, &mut tail);
                // The first footer transition may not change the offset
                // relative to the last explicit one.
                for (at, _, after) in tail {
                    let before = self.offset_at(at - 1);
                    if before != after {
                        out.push((at, before, after));
                    }
                }
            }
        }
        out
    }

    /// Map a wall-clock reading (seconds, written as if UTC) to instants.
    pub fn resolve(&self, local: i64) -> LocalResult {
        if self.is_fixed() {
            return LocalResult::Unique(local - self.initial as i64);
        }
        let win = self.transitions(local - 2 * 86_400, local + 2 * 86_400);
        let mut cands: [i64; 8] = [0; 8];
        let mut n = 0;
        let mut offs: Vec<i32> = Vec::with_capacity(win.len() + 1);
        offs.push(self.offset_at(local - 2 * 86_400));
        offs.extend(win.iter().map(|w| w.2));
        for o in offs {
            let u = local - o as i64;
            if self.offset_at(u) == o && !cands[..n].contains(&u) && n < cands.len() {
                cands[n] = u;
                n += 1;
            }
        }
        match n {
            0 => {
                for &(at, before, after) in &win {
                    if at + before as i64 <= local && local < at + after as i64 {
                        return LocalResult::Gap { at, before, after };
                    }
                }
                unreachable!("gap without transition")
            }
            1 => LocalResult::Unique(cands[0]),
            _ => {
                let c = &cands[..n];
                LocalResult::Fold { early: *c.iter().min().unwrap(), late: *c.iter().max().unwrap() }
            }
        }
    }

    /// The zone period containing instant `t`: (offset, start, end), where
    /// `start <= t < end` and the offset is constant on [start, end). The
    /// bounds may be tighter than the offset changes (a transition that
    /// keeps the offset also bounds a period, as in Go's zone tables).
    pub fn period(&self, t: i64) -> (i32, i64, i64) {
        let off = self.offset_at(t);
        if self.is_fixed() {
            return (off, i64::MIN, i64::MAX);
        }
        let (mut start, mut end) = (i64::MIN, i64::MAX);
        let i = self.trans.partition_point(|&(at, _)| at <= t);
        if i > 0 {
            start = self.trans[i - 1].0;
        }
        if i < self.trans.len() {
            end = self.trans[i].0;
        }
        if let (Some(p), true) = (&self.footer, i == self.trans.len()) {
            // Past the explicit table the footer rule decides; its
            // transitions of the neighbouring years bracket `t`.
            let y = crate::civil::Civil::from_secs(t).year;
            for yy in [y - 1, y, y + 1] {
                for (at, _) in p.year_transitions(yy).into_iter().flatten() {
                    if at <= t && at > start {
                        start = at;
                    } else if at > t && at < end {
                        end = at;
                    }
                }
            }
        }
        (off, start, end)
    }
}

fn parse_tzif(name: &str, d: &[u8]) -> Option<Zone> {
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
    let mut types = Vec::with_capacity(h.typ);
    for _ in 0..h.typ {
        let off = be32(d, p)? as i32;
        let isdst = *d.get(p + 4)? != 0;
        types.push((off, isdst));
        p += 6;
    }
    p += h.chr + h.leap * (tsize + 4) + h.isstd + h.isut;
    let footer = if version >= b'2' {
        // "\n<TZ string>\n"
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
        let ty = *types.get(idx[k] as usize)?;
        trans.push((t, ty.0));
    }
    // RFC 8536 3.2: local time type 0 applies before the first transition.
    let initial = types[0].0;
    let mut lo = types.iter().map(|t| t.0).min()?;
    let mut hi = types.iter().map(|t| t.0).max()?;
    if let Some(Posix { std_off, dst }) = &footer {
        lo = lo.min(*std_off);
        hi = hi.max(*std_off);
        if let Some((o, _, _)) = dst {
            lo = lo.min(*o);
            hi = hi.max(*o);
        }
    }
    Some(Zone { name: name.into(), trans, initial, footer, span: (lo, hi) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::civil::parse_datetime;

    fn t(s: &str) -> i64 {
        parse_datetime(s).unwrap().0
    }

    #[test]
    fn new_york_rule() {
        let z = Zone::posix("America/New_York", "EST5EDT,M3.2.0,M11.1.0").unwrap();
        assert_eq!(z.offset_at(t("2026-03-08T06:59:59")), -18_000);
        assert_eq!(z.offset_at(t("2026-03-08T07:00:00")), -14_400);
        assert_eq!(z.offset_at(t("2026-11-01T05:59:59")), -14_400);
        assert_eq!(z.offset_at(t("2026-11-01T06:00:00")), -18_000);
        assert_eq!(z.resolve(t("2026-03-08T02:30")), LocalResult::Gap { at: t("2026-03-08T07:00"), before: -18_000, after: -14_400 });
        assert_eq!(z.resolve(t("2026-11-01T01:30")), LocalResult::Fold { early: t("2026-11-01T05:30"), late: t("2026-11-01T06:30") });
        assert_eq!(z.resolve(t("2026-11-01T02:00")), LocalResult::Unique(t("2026-11-01T07:00")));
        assert_eq!(z.resolve(t("2026-03-08T03:00")), LocalResult::Unique(t("2026-03-08T07:00")));
    }

    #[test]
    fn southern_and_odd_rules() {
        // Santiago: transitions at 24:00 local on Saturdays.
        let z = Zone::posix("America/Santiago", "<-04>4<-03>,M9.1.6/24,M4.1.6/24").unwrap();
        // 2026-09-06 00:00 local does not exist (clock goes 23:59:59 -> 01:00).
        assert!(matches!(z.resolve(t("2026-09-06T00:30")), LocalResult::Gap { .. }));
        // 2026-04-04 23:30 local happens twice.
        assert!(matches!(z.resolve(t("2026-04-04T23:30")), LocalResult::Fold { .. }));
        // Lord Howe: 30 minute shift.
        let z = Zone::posix("Australia/Lord_Howe", "<+1030>-10:30<+11>-11,M10.1.0,M4.1.0").unwrap();
        assert!(matches!(z.resolve(t("2026-10-04T02:15")), LocalResult::Gap { .. }));
        assert_eq!(z.resolve(t("2026-10-04T02:30")), LocalResult::Unique(t("2026-10-03T15:30")));
        assert!(matches!(z.resolve(t("2026-04-05T01:45")), LocalResult::Fold { .. }));
        assert_eq!(Posix::parse("UTC0"), Some(Posix { std_off: 0, dst: None }));
        assert!(Posix::parse("<+0530>-5:30").is_some());
        assert!(Posix::parse("EST5EDT,M3.2.0/-1,J365/25").is_some());
    }
}
