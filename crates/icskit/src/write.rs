//! Writing calendars: [`NewCalendar`] → `.ics` text that phone and PC
//! calendars import the same way.
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::line::{fold, param_value};
use crate::read::fixed_offset;
use crate::rrule::parse_rrule;
use crate::text::escape_text;
use crate::time::{Date, Time, When, Zone};

/// The clock the times of a calendar are on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clock {
    /// A zone with a fixed offset (no daylight time), written with `TZID`
    /// and its own `VTIMEZONE`, e.g. `Asia/Seoul` (+09:00, KST).
    Fixed { tzid: String, offset_secs: i32, abbr: String },
    /// Times in UTC (`Z`).
    Utc,
    /// "Floating" times: each reader's own clock. Avoid for events people
    /// may look at from another time zone.
    Floating,
}

impl Clock {
    /// `Asia/Seoul`, +09:00, `KST`: what Korean phone calendars expect.
    pub fn seoul() -> Clock {
        Clock::Fixed { tzid: String::from("Asia/Seoul"), offset_secs: 9 * 3600, abbr: String::from("KST") }
    }

    /// A fixed zone from the built-in table (`Asia/Seoul`, `Asia/Tokyo`, …,
    /// `UTC`); `None` for other names (zones with daylight time are not
    /// supported by the writer).
    pub fn named(tzid: &str) -> Option<Clock> {
        if matches!(tzid, "UTC" | "Etc/UTC" | "Z") {
            return Some(Clock::Utc);
        }
        let off = fixed_offset(tzid)?;
        if tzid.contains(' ') {
            return None; // Windows names are for reading only
        }
        let abbr = match tzid {
            "Asia/Seoul" => "KST",
            "Asia/Tokyo" => "JST",
            "Asia/Kolkata" => "IST",
            "Asia/Hong_Kong" => "HKT",
            "Asia/Manila" => "PST",
            "Asia/Jakarta" => "WIB",
            "Asia/Ho_Chi_Minh" | "Asia/Bangkok" => "+07",
            _ => "",
        };
        let abbr = if abbr.is_empty() { offset_text(off) } else { abbr.to_string() };
        Some(Clock::Fixed { tzid: tzid.to_string(), offset_secs: off, abbr })
    }
}

fn offset_text(off: i32) -> String {
    let a = off.unsigned_abs();
    let (h, m, s) = (a / 3600, a / 60 % 60, a % 60);
    let sign = if off < 0 { '-' } else { '+' };
    if s > 0 { format!("{sign}{h:02}{m:02}{s:02}") } else { format!("{sign}{h:02}{m:02}") }
}

/// When an event happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    /// All day, from `first` to `last`, both days included: "3월 2일~4일" is
    /// `first` 2, `last` 4. Written with the exclusive DTEND the standard
    /// wants (the 5th).
    Days { first: Date, last: Date },
    /// From `start` to `end` on the calendar's [`Clock`]; without `end`, or
    /// with one equal to `start`, the event has no length (a point in time)
    /// and is written without a DTEND.
    Timed { start: (Date, Time), end: Option<(Date, Time)> },
}

/// One event to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewEvent {
    pub span: Span,
    pub summary: String,
    pub location: String,
    pub description: String,
    pub categories: Vec<String>,
    /// Minutes before the start for a display alarm each (an all-day event
    /// starts at 00:00: 540 is 15:00 the day before).
    pub alarms: Vec<u32>,
    /// An RRULE value (`FREQ=WEEKLY;COUNT=10`), checked and written as
    /// [`Rule::ics`](crate::Rule::ics) gives it.
    pub rrule: Option<String>,
    pub url: Option<String>,
    /// `None`: [`stable_uid`] of the calendar's name, the span, the title and
    /// its ordinal among identical ones. A changed date or title then makes
    /// another event for the app that imports it; a UID given here keeps it
    /// the same one.
    pub uid: Option<String>,
}

impl NewEvent {
    pub fn new(span: Span, summary: &str) -> NewEvent {
        NewEvent {
            span,
            summary: summary.to_string(),
            location: String::new(),
            description: String::new(),
            categories: Vec::new(),
            alarms: Vec::new(),
            rrule: None,
            url: None,
            uid: None,
        }
    }
}

/// A calendar to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCalendar {
    /// `X-WR-CALNAME`: the calendar's name in Google and Apple calendars. It
    /// is part of the UIDs icskit makes, so that events of the same day and
    /// title in two calendars stay two events: give each calendar its own.
    pub name: Option<String>,
    pub clock: Clock,
    /// `DTSTAMP` of every event: when the file was made, in UTC
    /// (`(date, time)`), passed in so the output is reproducible.
    pub stamp: (Date, Time),
    pub prodid: String,
    pub events: Vec<NewEvent>,
}

impl NewCalendar {
    pub fn new(clock: Clock, stamp: (Date, Time)) -> NewCalendar {
        NewCalendar {
            name: None,
            clock,
            stamp,
            prodid: format!("-//proofworks//icskit {}//KO", env!("CARGO_PKG_VERSION")),
            events: Vec::new(),
        }
    }
}

/// Why an event could not be written: its index and the reason in Korean.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteError {
    pub event: usize,
    pub message: String,
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv(seed: u64, parts: &[&str]) -> u64 {
    let mut h = seed;
    for p in parts {
        for b in p.bytes().chain(core::iter::once(0xff)) {
            h ^= b as u64;
            h = h.wrapping_mul(FNV_PRIME);
        }
    }
    h
}

/// A UID made from `parts` (RFC 9562 version 8 UUID form, FNV-1a): the same
/// parts always give the same UID, so a file written again does not add its
/// events a second time. An importing app keeps one event per UID: the parts
/// must tell apart all the events that may meet in one phone.
///
/// ```
/// let a = icskit::stable_uid(&["20260302", "개학식", "0"]);
/// assert_eq!(a, icskit::stable_uid(&["20260302", "개학식", "0"]));
/// assert_ne!(a, icskit::stable_uid(&["20260302", "개학식", "1"]));
/// assert_eq!(a.len(), 36);
/// ```
pub fn stable_uid(parts: &[&str]) -> String {
    let hi = fnv(FNV_OFFSET, parts);
    let lo = fnv(FNV_OFFSET ^ 0x9e37_79b9_7f4a_7c15, parts);
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&hi.to_be_bytes());
    b[8..].copy_from_slice(&lo.to_be_bytes());
    b[6] = (b[6] & 0x0f) | 0x80; // version 8
    b[8] = (b[8] & 0x3f) | 0x80; // variant 10
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

fn span_key(span: &Span) -> String {
    match span {
        Span::Days { first, last } => format!("{}/{}", first.ics(), last.ics()),
        Span::Timed { start, end } => {
            let e = end.map(|(d, t)| When::at(d, t, Zone::Floating).ics()).unwrap_or_default();
            format!("{}/{e}", When::at(start.0, start.1, Zone::Floating).ics())
        }
    }
}

fn clean_line(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\r' || *c == '\t').collect()
}

/// `s` as a TEXT value: every text a caller gives goes through here, so that
/// none can end its line and start a property of its own.
fn text_value(s: &str) -> String {
    escape_text(&clean_line(s))
}

/// Writes `cal` as iCalendar text: CRLF lines folded at 75 octets without
/// splitting a character, a `VTIMEZONE` for a fixed zone, all-day events
/// with an exclusive DTEND, a UID for every event. `Err` lists every event
/// that cannot be written (an end before its start, a bad RRULE, ...).
pub fn write(cal: &NewCalendar) -> Result<String, Vec<WriteError>> {
    let mut errors = Vec::new();
    let mut out = String::with_capacity(256 + cal.events.len() * 300);
    fold(&mut out, "BEGIN:VCALENDAR");
    fold(&mut out, "VERSION:2.0");
    fold(&mut out, &format!("PRODID:{}", text_value(&cal.prodid)));
    fold(&mut out, "CALSCALE:GREGORIAN");
    fold(&mut out, "METHOD:PUBLISH");
    if let Some(n) = &cal.name {
        fold(&mut out, &format!("X-WR-CALNAME:{}", text_value(n)));
    }
    if let Clock::Fixed { tzid, offset_secs, abbr } = &cal.clock {
        let tzid = text_value(tzid);
        fold(&mut out, &format!("X-WR-TIMEZONE:{tzid}"));
        fold(&mut out, "BEGIN:VTIMEZONE");
        fold(&mut out, &format!("TZID:{tzid}"));
        fold(&mut out, &format!("X-LIC-LOCATION:{tzid}"));
        fold(&mut out, "BEGIN:STANDARD");
        fold(&mut out, &format!("TZOFFSETFROM:{}", offset_text(*offset_secs)));
        fold(&mut out, &format!("TZOFFSETTO:{}", offset_text(*offset_secs)));
        fold(&mut out, &format!("TZNAME:{}", text_value(abbr)));
        fold(&mut out, "DTSTART:19700101T000000");
        fold(&mut out, "END:STANDARD");
        fold(&mut out, "END:VTIMEZONE");
    }
    let stamp = When::at(cal.stamp.0, cal.stamp.1, Zone::Utc).ics();
    let mut seen = BTreeMap::new();
    for (i, ev) in cal.events.iter().enumerate() {
        match event_lines(cal, ev, &stamp, &mut seen) {
            Ok(lines) => {
                for l in lines {
                    fold(&mut out, &l);
                }
            }
            Err(message) => errors.push(WriteError { event: i, message }),
        }
    }
    fold(&mut out, "END:VCALENDAR");
    if errors.is_empty() { Ok(out) } else { Err(errors) }
}

fn event_lines(cal: &NewCalendar, ev: &NewEvent, stamp: &str, seen: &mut BTreeMap<String, u32>) -> Result<Vec<String>, String> {
    let mut l = Vec::with_capacity(16);
    let (start, end): (When, Option<When>) = match ev.span {
        Span::Days { first, last } => {
            if last < first {
                return Err(format!("끝나는 날({})이 시작하는 날({})보다 앞이에요", last.iso(), first.iso()));
            }
            let after = last.add_days(1).ok_or_else(|| String::from("9999년 12월 31일 뒤로는 쓸 수 없어요"))?;
            (When::date(first), Some(When::date(after)))
        }
        Span::Timed { start, end } => {
            let zone = match &cal.clock {
                Clock::Fixed { tzid, .. } => Zone::Tzid(tzid.clone()),
                Clock::Utc => Zone::Utc,
                Clock::Floating => Zone::Floating,
            };
            let s = When::at(start.0, start.1, zone.clone());
            let e = end.map(|(d, t)| When::at(d, t, zone));
            if let Some(e) = &e {
                if e.wall_secs() < s.wall_secs() {
                    return Err(format!("끝({})이 시작({})보다 앞이에요", e.iso(), s.iso()));
                }
            }
            // DTEND must be later than DTSTART; without one the event ends as
            // it starts (RFC 5545 §3.8.2.2, §3.6.1).
            let e = e.filter(|e| *e != s);
            (s, e)
        }
    };
    let uid = match ev.uid.as_deref().map(clean_line) {
        Some(u) if !u.trim().is_empty() => escape_text(u.trim()),
        _ => {
            let n = seen.entry(format!("{}\u{1f}{}", span_key(&ev.span), ev.summary)).and_modify(|n| *n += 1).or_insert(0);
            stable_uid(&[cal.name.as_deref().unwrap_or(""), &span_key(&ev.span), &ev.summary, &n.to_string()])
        }
    };
    l.push(String::from("BEGIN:VEVENT"));
    l.push(format!("UID:{uid}"));
    l.push(format!("DTSTAMP:{stamp}"));
    l.push(when_line("DTSTART", &start));
    if let Some(e) = &end {
        l.push(when_line("DTEND", e));
    }
    if !ev.summary.trim().is_empty() {
        l.push(format!("SUMMARY:{}", text_value(&ev.summary)));
    }
    if !ev.location.trim().is_empty() {
        l.push(format!("LOCATION:{}", text_value(&ev.location)));
    }
    if !ev.description.trim().is_empty() {
        l.push(format!("DESCRIPTION:{}", text_value(&ev.description)));
    }
    let cats: Vec<String> =
        ev.categories.iter().map(|c| clean_line(c)).filter(|c| !c.trim().is_empty()).map(|c| escape_text(&c)).collect();
    if !cats.is_empty() {
        l.push(format!("CATEGORIES:{}", cats.join(",")));
    }
    if let Some(u) = &ev.url {
        let u = u.trim();
        if !u.is_empty() {
            if u.chars().any(|c| c.is_control() || c == ' ') {
                return Err(String::from("링크(URL)에 빈칸이나 줄바꿈이 있어요"));
            }
            l.push(format!("URL:{u}"));
        }
    }
    if let Some(r) = &ev.rrule {
        let rule = parse_rrule(r)?;
        rule.check_until(&start).map_err(String::from)?;
        l.push(format!("RRULE:{}", rule.ics()));
    }
    l.push(String::from(if start.is_date() { "TRANSP:TRANSPARENT" } else { "TRANSP:OPAQUE" }));
    for m in &ev.alarms {
        l.push(String::from("BEGIN:VALARM"));
        l.push(String::from("ACTION:DISPLAY"));
        let what = if ev.summary.trim().is_empty() { "알림" } else { &ev.summary };
        l.push(format!("DESCRIPTION:{}", text_value(what)));
        l.push(format!("TRIGGER:{}", trigger(*m)));
        l.push(String::from("END:VALARM"));
    }
    l.push(String::from("END:VEVENT"));
    Ok(l)
}

fn trigger(minutes: u32) -> String {
    if minutes == 0 {
        return String::from("PT0S");
    }
    let d = crate::Duration { neg: true, weeks: 0, days: minutes / 1440, secs: minutes % 1440 * 60 };
    d.ics()
}

fn when_line(name: &str, w: &When) -> String {
    match (&w.zone, w.is_date()) {
        (_, true) => format!("{name};VALUE=DATE:{}", w.ics()),
        (Zone::Tzid(t), false) => format!("{name};TZID={}:{}", param_value(t), w.ics()),
        _ => format!("{name}:{}", w.ics()),
    }
}
