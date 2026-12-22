//! Components into calendars and events, and every check on the way.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::findings::{Check, Finding};
use crate::line::{Count, Layout, Prop};
use crate::parse::{Component, tree};
use crate::rrule::parse_rrule;
use crate::text::{split_text_list, unescape_text};
use crate::time::{Duration, When, Zone, parse_duration, parse_offset, parse_when};

/// At most this many findings of one check are listed one by one; the rest
/// are counted in one more finding.
pub const MAX_PER_CHECK: usize = 50;

/// One alarm (`VALARM`) of an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alarm {
    pub action: Option<String>,
    /// The raw TRIGGER value (`-PT10M`, or a DATE-TIME).
    pub trigger: Option<String>,
    pub line: u32,
}

/// One event (`VEVENT`), its values decoded. A value that could not be read
/// is `None` here and reported as a finding; a date or a `Z` time with a
/// `TZID` it must not have is reported and read without it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Event {
    pub uid: Option<String>,
    pub summary: Option<String>,
    pub location: Option<String>,
    pub description: Option<String>,
    pub start: Option<When>,
    /// DTEND as written (exclusive: an all-day event that ends on the 4th
    /// has DTEND on the 5th).
    pub end: Option<When>,
    pub duration: Option<Duration>,
    /// The RRULE value as written, when it reads.
    pub rrule: Option<String>,
    /// The RRULE parts sorted by key (`COUNT=3;FREQ=WEEKLY`).
    pub rrule_canonical: Option<String>,
    pub recurrence_id: Option<When>,
    pub categories: Vec<String>,
    pub status: Option<String>,
    pub url: Option<String>,
    pub alarms: Vec<Alarm>,
    /// The line of `BEGIN:VEVENT`.
    pub line: u32,
}

impl Event {
    /// An all-day event: DTSTART is a DATE.
    pub fn all_day(&self) -> bool {
        self.start.as_ref().is_some_and(When::is_date)
    }

    /// When the event ends: DTEND, else DTSTART + DURATION, else one day
    /// after a DATE start or the start itself (RFC 5545 §3.6.1).
    pub fn effective_end(&self) -> Option<When> {
        let s = self.start.as_ref()?;
        if let Some(e) = &self.end {
            return Some(e.clone());
        }
        match (&self.duration, s.is_date()) {
            (Some(d), true) => s.date.add_days(d.total_secs().div_euclid(86_400)).map(When::date),
            (Some(d), false) => plus_secs(s, d.total_secs()),
            (None, true) => s.date.add_days(1).map(When::date),
            (None, false) => Some(s.clone()),
        }
    }

    /// The last day an all-day event covers (the day before its exclusive
    /// end), or the day a timed event ends on.
    pub fn last_day(&self) -> Option<crate::Date> {
        let e = self.effective_end()?;
        if e.is_date() {
            let s = self.start.as_ref()?;
            if e.date > s.date { e.date.add_days(-1) } else { Some(s.date) }
        } else {
            Some(e.date)
        }
    }
}

fn plus_secs(w: &When, secs: i64) -> Option<When> {
    let t = w.wall_secs().checked_add(secs)?;
    let date = crate::Date::from_days(t.div_euclid(86_400))?;
    let r = t.rem_euclid(86_400);
    let time = crate::Time::new((r / 3600) as u8, (r / 60 % 60) as u8, (r % 60) as u8)?;
    Some(When::at(date, time, w.zone.clone()))
}

/// One calendar (`VCALENDAR`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Calendar {
    /// `X-WR-CALNAME`, the name Google and Apple show.
    pub name: Option<String>,
    pub prodid: Option<String>,
    pub version: Option<String>,
    pub method: Option<String>,
    /// The TZIDs of its `VTIMEZONE` components.
    pub timezones: Vec<String>,
    pub events: Vec<Event>,
    pub todos: u32,
    pub journals: u32,
    /// The line of `BEGIN:VCALENDAR` (0 when events stood outside any
    /// calendar and were gathered here).
    pub line: u32,
}

/// Everything read from one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub calendars: Vec<Calendar>,
    /// Sorted: most severe first, then by line.
    pub findings: Vec<Finding>,
    pub layout: Layout,
}

impl Report {
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.calendars.iter().flat_map(|c| c.events.iter())
    }

    /// The most severe finding's severity, if any.
    pub fn worst(&self) -> Option<crate::Severity> {
        self.findings.iter().map(Finding::severity).max()
    }
}

/// Zones whose offset has not changed since 1990 and has no daylight time:
/// enough to compare a UTC end with a zoned start. Windows names included.
const FIXED: &[(&str, i32)] = &[
    ("Asia/Seoul", 9 * 3600),
    ("Korea Standard Time", 9 * 3600),
    ("Asia/Tokyo", 9 * 3600),
    ("Tokyo Standard Time", 9 * 3600),
    ("Asia/Shanghai", 8 * 3600),
    ("China Standard Time", 8 * 3600),
    ("Asia/Hong_Kong", 8 * 3600),
    ("Asia/Taipei", 8 * 3600),
    ("Asia/Singapore", 8 * 3600),
    ("Asia/Manila", 8 * 3600),
    ("Asia/Bangkok", 7 * 3600),
    ("Asia/Ho_Chi_Minh", 7 * 3600),
    ("Asia/Jakarta", 7 * 3600),
    ("Asia/Kolkata", 19_800),
    ("UTC", 0),
    ("Etc/UTC", 0),
    ("GMT", 0),
    ("Etc/GMT", 0),
];

/// Offset east of UTC in seconds of a zone with no daylight time, from the
/// table of fixed zones; `None` when unknown or with daylight time.
pub fn fixed_offset(tzid: &str) -> Option<i32> {
    FIXED.iter().find(|(n, _)| *n == tzid).map(|(_, o)| *o)
}

const IANA_AREAS: &[&str] = &[
    "Africa", "America", "Antarctica", "Arctic", "Asia", "Atlantic", "Australia", "Brazil", "Canada", "Chile", "Etc", "Europe",
    "Indian", "Mexico", "Pacific", "US",
];

/// The names without an area in the tz database (2026f), most of them old
/// names of a zone that has one (`ROK` is `Asia/Seoul`).
const IANA_PLAIN: &[&str] = &[
    "CET", "CST6CDT", "Cuba", "EET", "EST", "EST5EDT", "Egypt", "Eire", "GB", "GB-Eire", "GMT", "GMT+0", "GMT-0", "GMT0",
    "Greenwich", "HST", "Hongkong", "Iceland", "Iran", "Israel", "Jamaica", "Japan", "Kwajalein", "Libya", "MET", "MST",
    "MST7MDT", "NZ", "NZ-CHAT", "Navajo", "PRC", "PST8PDT", "Poland", "Portugal", "ROC", "ROK", "Singapore", "Turkey", "UCT",
    "UTC", "Universal", "W-SU", "WET", "Zulu",
];

/// Whether `tzid` looks like an IANA time zone name (`Asia/Seoul`, `UTC`,
/// also an old one such as `Japan` or `US/Pacific`): Google and Apple
/// calendars resolve those without a VTIMEZONE.
pub fn iana_like(tzid: &str) -> bool {
    let t = tzid.strip_prefix('/').unwrap_or(tzid);
    match t.split_once('/') {
        Some((area, rest)) => {
            IANA_AREAS.contains(&area)
                && !rest.is_empty()
                && rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'/'))
        }
        None => IANA_PLAIN.contains(&t),
    }
}

struct Sink {
    out: Vec<Finding>,
    per: BTreeMap<Check, (usize, u32, u32)>, // listed, extra count, first extra line
}

impl Sink {
    fn push(&mut self, check: Check, line: u32, count: u32, message: String) {
        let e = self.per.entry(check).or_insert((0, 0, 0));
        if e.0 < MAX_PER_CHECK {
            e.0 += 1;
            self.out.push(Finding::new(check, line, count, message));
        } else {
            if e.1 == 0 {
                e.2 = line;
            }
            e.1 = e.1.saturating_add(count);
        }
    }

    fn count(&mut self, check: Check, c: Count, message: impl FnOnce(u32) -> String) {
        if c.n > 0 {
            let m = message(c.n);
            self.push(check, c.first, c.n, m);
        }
    }

    fn finish(mut self) -> Vec<Finding> {
        for (check, (_, extra, line)) in core::mem::take(&mut self.per) {
            if extra > 0 {
                self.out.push(Finding::new(check, line, extra, format!("같은 문제가 {extra}건 더 있어요")));
            }
        }
        let mut v = self.out;
        v.sort_by(|a, b| b.severity().cmp(&a.severity()).then(a.line.cmp(&b.line)).then(a.check.cmp(&b.check)));
        v
    }
}

/// Reads an iCalendar file: calendars, events and every finding. Never
/// fails and never panics; a file that is not a calendar gives no calendars
/// and a `no-calendar` finding.
///
/// ```
/// let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//x//y//KO\r\n\
/// BEGIN:VEVENT\r\nUID:1\r\nDTSTAMP:20260301T000000Z\r\nDTSTART;VALUE=DATE:20260302\r\n\
/// DTEND;VALUE=DATE:20260302\r\nSUMMARY:개학식\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
/// let r = icskit::read(ics.as_bytes());
/// let ev = r.events().next().unwrap();
/// assert_eq!(ev.summary.as_deref(), Some("개학식"));
/// // DTEND of an all-day event is exclusive: the 2nd to the 2nd is no day at all.
/// assert_eq!(r.findings[0].check, icskit::Check::EndNotAfterStart);
/// ```
pub fn read(bytes: &[u8]) -> Report {
    let t = tree(bytes);
    let mut s = Sink { out: Vec::new(), per: BTreeMap::new() };
    let lay = &t.layout;
    s.count(Check::NotUtf8, lay.not_utf8, |n| {
        format!("UTF-8이 아닌 글자가 있는 줄이 {n}개예요(옛 한글 CP949 등). 휴대폰 달력에서 한글이 깨져 보여요")
    });
    s.count(Check::SplitUtf8, lay.split, |n| {
        format!(
            "줄을 접을 때 글자를 바이트 중간에서 자른 곳이 {n}군데예요. 줄마다 따로 읽는 앱에서는 그 글자가 \u{FFFD}로 깨져요"
        )
    });
    if lay.bom {
        s.push(
            Check::Bom,
            1,
            1,
            String::from("파일 맨 앞에 BOM(EF BB BF)이 있어요. 대부분 괜찮지만 일부 앱은 첫 줄을 읽지 못해요"),
        );
    }
    let mut bare = lay.lf;
    if lay.cr.n > 0 {
        if bare.n == 0 || lay.cr.first < bare.first {
            bare.first = lay.cr.first;
        }
        bare.n = bare.n.saturating_add(lay.cr.n);
    }
    s.count(Check::BareLf, bare, |n| format!("줄바꿈이 CRLF가 아닌 줄이 {n}개예요. 대부분 읽지만 규격과 달라요"));
    s.count(Check::LongLine, lay.long, |n| {
        format!("75바이트가 넘는 줄이 {n}개예요. 규격은 75바이트마다 줄을 접게 해요")
    });
    s.count(Check::ControlChar, lay.control, |n| {
        format!("값에 제어 문자가 든 줄이 {n}개예요. 일부 앱이 파일을 거부해요")
    });
    for (line, why) in &t.bad_lines {
        s.push(Check::BadLine, *line, 1, format!("형식이 틀린 줄이에요({why}). 이 줄은 읽지 않아요"));
    }
    for (line, why) in &t.unbalanced {
        s.push(Check::Unbalanced, *line, 1, why.clone());
    }
    if t.too_deep.n > 0 {
        s.push(
            Check::Unbalanced,
            t.too_deep.first,
            t.too_deep.n,
            format!("구성 요소가 {}단계보다 깊게 들어 있어요. 그 안은 위 단계로 읽었어요", crate::parse::MAX_DEPTH),
        );
    }
    s.count(Check::StrayLine, t.stray, |n| {
        format!("달력(BEGIN:VCALENDAR … END:VCALENDAR) 밖에 있는 줄이 {n}개예요. 읽지 않고 버려요")
    });

    let mut cals = Vec::new();
    let mut loose = Calendar::default();
    let mut loose_lines = Count::default();
    let mut st = State::default();
    for root in &t.roots {
        if root.name == "VCALENDAR" {
            cals.push(calendar(root, &mut s, &mut st));
        } else if root.name == "VEVENT" {
            loose_lines.add(root.line);
            loose.events.push(event(root, &BTreeSet::new(), &mut s, &mut st));
        } else {
            loose_lines.add(root.line);
        }
    }
    if cals.is_empty() {
        let n = loose.events.len();
        let msg = if n > 0 {
            format!("BEGIN:VCALENDAR가 없어요. 일정 {n}개가 달력 밖에 있어서 달력 앱이 파일을 거부해요")
        } else {
            String::from("BEGIN:VCALENDAR가 없어요. iCalendar(.ics) 달력 파일이 아니에요")
        };
        s.push(Check::NoCalendar, 0, 1, msg);
    } else if loose_lines.n > 0 {
        s.push(
            Check::StrayLine,
            loose_lines.first,
            loose_lines.n,
            format!("VCALENDAR 밖에 있는 구성 요소가 {}개예요. 달력 앱은 읽지 않아요", loose_lines.n),
        );
    }
    if !loose.events.is_empty() {
        cals.push(loose);
    }
    st.finish(&mut s);
    Report { calendars: cals, findings: s.finish(), layout: t.layout }
}

/// Counts gathered over the whole file, reported once.
#[derive(Default)]
struct State {
    uids: BTreeMap<(String, String), (u32, u32)>, // (uid, recurrence-id) -> (count, first line)
    missing_uid: Count,
    missing_dtstamp: Count,
    floating: Count,
    empty_summary: Count,
    other: Count,
    tz_reported: BTreeSet<String>,
}

impl State {
    fn finish(self, s: &mut Sink) {
        for ((uid, _), (n, line)) in &self.uids {
            if *n > 1 {
                s.push(
                    Check::DuplicateUid,
                    *line,
                    *n,
                    format!("UID가 같은 일정이 {n}개예요(UID: {uid}). 가져올 때 하나만 남고 나머지는 사라져요"),
                );
            }
        }
        s.count(Check::MissingUid, self.missing_uid, |n| {
            format!("UID가 없는 일정이 {n}개예요. 같은 파일을 다시 가져오면 일정이 두 번 생겨요")
        });
        s.count(Check::MissingDtstamp, self.missing_dtstamp, |n| {
            format!("DTSTAMP가 없거나 틀린 일정이 {n}개예요. 규격상 20260301T000000Z 같은 UTC 시각이 꼭 있어야 해요")
        });
        s.count(Check::FloatingTime, self.floating, |n| {
            format!(
                "시간대 없이 시각만 쓴 값이 {n}개예요. 휴대폰의 현재 시간대로 읽어서 해외에서는 시각이 달라 보여요"
            )
        });
        s.count(Check::EmptySummary, self.empty_summary, |n| {
            format!("제목(SUMMARY)이 없는 일정이 {n}개예요. 달력에 '(제목 없음)'으로 보여요")
        });
        s.count(Check::OtherComponents, self.other, |n| {
            format!("할 일(VTODO)·일지(VJOURNAL) {n}개가 있어요. 휴대폰 달력 대부분은 이것을 가져오지 않아요")
        });
    }
}

fn text_of(p: &Prop, s: &mut Sink) -> String {
    let (t, notes) = unescape_text(&p.value);
    if notes.unescaped && matches!(p.name.as_str(), "SUMMARY" | "LOCATION" | "DESCRIPTION" | "COMMENT") {
        s.push(
            Check::UnescapedText,
            p.line,
            1,
            format!("{}에 \\ 없이 쓴 쉼표(,)나 세미콜론(;)이 있어요. 일부 앱은 거기서 글을 자르거나 나눠요", p.name),
        );
    }
    if notes.bad_escape {
        s.push(Check::BadEscape, p.line, 1, format!("{}에 규격에 없는 \\ 이스케이프가 있어요. 앱마다 다르게 보여요", p.name));
    }
    t
}

/// What a calendar, an event and an alarm have at most once (RFC 5545 §3.6,
/// §3.6.1, §3.6.6).
const CALENDAR_ONCE: &[&str] = &["CALSCALE", "METHOD", "PRODID", "VERSION"];
const EVENT_ONCE: &[&str] = &[
    "CLASS", "CREATED", "DESCRIPTION", "DTEND", "DTSTAMP", "DTSTART", "DURATION", "GEO", "LAST-MODIFIED", "LOCATION", "ORGANIZER",
    "PRIORITY", "RECURRENCE-ID", "SEQUENCE", "STATUS", "SUMMARY", "TRANSP", "UID", "URL",
];
const ALARM_ONCE: &[&str] = &["ACTION", "DURATION", "REPEAT", "TRIGGER"];

/// Reports every line after the first of a property in `names`: icskit goes
/// by the first one.
fn once(c: &Component, names: &[&str], what: &str, s: &mut Sink) {
    let mut seen = BTreeSet::new();
    for p in &c.props {
        if names.contains(&p.name.as_str()) && !seen.insert(p.name.as_str()) {
            s.push(
                Check::BadLine,
                p.line,
                1,
                format!("한 {what}에 {}이(가) 여러 번 있어요. 규격상 한 번만 써야 하고 앱마다 다른 줄을 따라요", p.name),
            );
        }
    }
}

fn calendar(c: &Component, s: &mut Sink, st: &mut State) -> Calendar {
    once(c, CALENDAR_ONCE, "달력", s);
    let mut cal = Calendar { line: c.line, ..Calendar::default() };
    cal.version = c.prop("VERSION").map(|p| p.value.trim().to_string());
    cal.prodid = c.prop("PRODID").map(|p| unescape_text(&p.value).0);
    cal.method = c.prop("METHOD").map(|p| p.value.trim().to_ascii_uppercase());
    cal.name = c.prop("X-WR-CALNAME").map(|p| unescape_text(&p.value).0);
    match cal.version.as_deref() {
        None => s.push(
            Check::MissingVersion,
            c.line,
            1,
            String::from("VERSION:2.0이 없어요. 아웃룩 등 일부 앱이 파일을 거부해요"),
        ),
        Some("2.0") => {}
        Some(v) => s.push(
            Check::BadValue,
            c.prop("VERSION").map_or(c.line, |p| p.line),
            1,
            format!("VERSION이 2.0이 아니에요(값: {v}). 1.0은 옛 vCalendar 형식이라 요즘 달력 앱은 읽지 못해요"),
        ),
    }
    if cal.prodid.is_none() {
        s.push(
            Check::MissingProdid,
            c.line,
            1,
            String::from("PRODID(만든 프로그램)가 없어요. 규격상 꼭 있어야 하고 일부 앱이 거부해요"),
        );
    }
    for ch in &c.children {
        if ch.name == "VTIMEZONE" {
            if let Some(p) = ch.prop("TZID") {
                cal.timezones.push(unescape_text(p.value.trim()).0);
            }
            for part in &ch.children {
                for name in ["TZOFFSETFROM", "TZOFFSETTO"] {
                    if let Some(p) = part.prop(name) {
                        if let Err(why) = parse_offset(&p.value) {
                            s.push(Check::BadValue, p.line, 1, format!("{name} 값 '{}'이(가) 틀렸어요: {why}", p.value));
                        }
                    }
                }
            }
        }
    }
    let tz: BTreeSet<&str> = cal.timezones.iter().map(String::as_str).collect();
    for ch in &c.children {
        match ch.name.as_str() {
            "VEVENT" => cal.events.push(event(ch, &tz, s, st)),
            "VTODO" => {
                cal.todos += 1;
                st.other.add(ch.line);
            }
            "VJOURNAL" => {
                cal.journals += 1;
                st.other.add(ch.line);
            }
            _ => {}
        }
    }
    if cal.events.is_empty() {
        s.push(Check::NoEvents, c.line, 1, String::from("일정(VEVENT)이 하나도 없어요. 가져와도 달력에 아무것도 생기지 않아요"));
    }
    cal
}

/// Reads `v`, the value of `p` or one of its values, with the `VALUE` and
/// `TZID` of `p`, and reports it when it is wrong. A `TZID` that has no place
/// there leaves a date to go on with.
fn read_when(p: &Prop, v: &str, value: Option<&str>, tzid: Option<&str>, s: &mut Sink) -> Option<When> {
    match parse_when(v, value, tzid) {
        Ok(w) => Some(w),
        Err(why) => {
            let w = parse_when(v, value, None).ok();
            let how = if w.is_some() { "이(가) 틀렸어요" } else { "을(를) 읽을 수 없어요" };
            s.push(Check::BadValue, p.line, 1, format!("{} 값 '{v}'{how}: {why}", p.name));
            w
        }
    }
}

fn when_of(p: &Prop, s: &mut Sink, st: &mut State, tz: &BTreeSet<&str>) -> Option<When> {
    let w = read_when(p, &p.value, p.param("VALUE"), p.param("TZID"), s)?;
    if let Zone::Tzid(id) = &w.zone {
        zone_check(id, p.line, tz, s, st);
    }
    if w.zone == Zone::Floating && !w.is_date() {
        st.floating.add(p.line);
    }
    Some(w)
}

fn zone_check(id: &str, line: u32, tz: &BTreeSet<&str>, s: &mut Sink, st: &mut State) {
    if tz.contains(id) || !st.tz_reported.insert(id.to_string()) {
        return;
    }
    if iana_like(id) {
        s.push(
            Check::MissingVtimezone,
            line,
            1,
            format!("시간대 '{id}'의 정의(VTIMEZONE)가 파일에 없어요. 구글·애플은 괜찮지만 아웃룩은 시각이 틀릴 수 있어요"),
        );
    } else {
        s.push(
            Check::UnknownTzid,
            line,
            1,
            format!(
                "알 수 없는 시간대예요(TZID: {id}). VTIMEZONE 정의도 없고 Asia/Seoul 같은 표준 이름도 아니라 앱마다 시각을 다르게 읽어요"
            ),
        );
    }
}

/// Whether the value of `p` is a time in UTC, as DTSTAMP and a TRIGGER that
/// is not a duration must be (RFC 5545 §3.8.7.2, §3.8.6.3).
fn is_utc(p: &Prop) -> bool {
    parse_when(&p.value, p.param("VALUE"), p.param("TZID")).is_ok_and(|w| w.zone == Zone::Utc)
}

fn label(ev: &Event) -> String {
    match ev.summary.as_deref() {
        Some(t) if !t.is_empty() => {
            let short: String = t.chars().take(30).collect();
            if short.len() < t.len() { format!("'{short}…'") } else { format!("'{short}'") }
        }
        _ => String::from("제목 없는 일정"),
    }
}

/// Seconds since 1970 on the UTC clock, when the zone allows it.
fn utc_secs(w: &When) -> Option<i64> {
    match &w.zone {
        Zone::Utc => Some(w.wall_secs()),
        Zone::Tzid(t) => fixed_offset(t).map(|o| w.wall_secs() - o as i64),
        Zone::Floating => None,
    }
}

fn event(c: &Component, tz: &BTreeSet<&str>, s: &mut Sink, st: &mut State) -> Event {
    once(c, EVENT_ONCE, "일정", s);
    let mut ev = Event { line: c.line, ..Event::default() };
    for p in &c.props {
        match p.name.as_str() {
            "UID" if ev.uid.is_none() => ev.uid = Some(unescape_text(p.value.trim()).0),
            "SUMMARY" if ev.summary.is_none() => ev.summary = Some(text_of(p, s)),
            "LOCATION" if ev.location.is_none() => ev.location = Some(text_of(p, s)),
            "DESCRIPTION" if ev.description.is_none() => ev.description = Some(text_of(p, s)),
            "STATUS" if ev.status.is_none() => ev.status = Some(p.value.trim().to_ascii_uppercase()),
            "URL" if ev.url.is_none() => ev.url = Some(p.value.trim().to_string()),
            "CATEGORIES" => ev.categories.extend(split_text_list(&p.value)),
            "COMMENT" => {
                text_of(p, s);
            }
            _ => {}
        }
    }
    if let Some(p) = c.prop("DTSTART") {
        ev.start = when_of(p, s, st, tz);
    } else {
        s.push(
            Check::MissingDtstart,
            c.line,
            1,
            format!("{}에 시작(DTSTART)이 없어요. 달력 앱이 이 일정을 건너뛰어요", label(&ev)),
        );
    }
    let dtend = c.prop("DTEND");
    let dur = c.prop("DURATION");
    if let Some(p) = dtend {
        ev.end = when_of(p, s, st, tz);
    }
    if let Some(p) = dur {
        match parse_duration(&p.value) {
            Ok(d) => ev.duration = Some(d),
            Err(why) => s.push(Check::BadValue, p.line, 1, format!("DURATION 값 '{}'을(를) 읽을 수 없어요: {why}", p.value)),
        }
    }
    if let (Some(_), Some(p)) = (dtend, dur) {
        s.push(
            Check::DtendAndDuration,
            p.line,
            1,
            format!("{}에 끝(DTEND)과 기간(DURATION)이 함께 있어요. 규격상 하나만 써야 하고 앱마다 다른 쪽을 따라요", label(&ev)),
        );
    }
    if let Some(p) = c.prop("RECURRENCE-ID") {
        ev.recurrence_id = when_of(p, s, st, tz);
    }
    if let (Some(a), Some(b)) = (&ev.start, &ev.end) {
        let line = dtend.map_or(c.line, |p| p.line);
        if a.is_date() != b.is_date() {
            s.push(
                Check::MixedDateTypes,
                line,
                1,
                format!(
                    "{}의 시작은 {} 끝은 {}. 하루 종일 일정인지 아닌지 앱마다 다르게 읽어요",
                    label(&ev),
                    if a.is_date() { "날짜만 있고" } else { "시각까지 있고" },
                    if b.is_date() { "날짜만 있어요" } else { "시각까지 있어요" }
                ),
            );
        } else {
            let order = if a.zone == b.zone {
                Some((a.wall_secs(), b.wall_secs()))
            } else {
                utc_secs(a).zip(utc_secs(b))
            };
            if let Some((x, y)) = order {
                if y <= x {
                    let msg = if a.is_date() {
                        format!(
                            "{}의 끝(DTEND {})이 시작({})보다 앞이거나 같아요. 하루 종일 일정의 DTEND는 마지막 날의 다음 날이어야 해요",
                            label(&ev),
                            b.iso(),
                            a.iso()
                        )
                    } else {
                        format!(
                            "{}의 끝({})이 시작({})보다 앞이거나 같아요. 길이가 없는 일정에는 DTEND를 쓰지 않아야 해요",
                            label(&ev),
                            b.iso(),
                            a.iso()
                        )
                    };
                    s.push(Check::EndNotAfterStart, line, 1, msg);
                }
            }
        }
    }
    if let (Some(a), Some(d)) = (&ev.start, &ev.duration) {
        let line = dur.map_or(c.line, |p| p.line);
        if d.total_secs() <= 0 {
            s.push(
                Check::EndNotAfterStart,
                line,
                1,
                format!("{}의 기간(DURATION {})이 0보다 길지 않아요", label(&ev), d.ics()),
            );
        } else if a.is_date() && d.total_secs() % 86_400 != 0 {
            s.push(
                Check::MixedDateTypes,
                line,
                1,
                format!("{}은(는) 하루 종일 일정인데 기간(DURATION {})에 시간이 들어 있어요", label(&ev), d.ics()),
            );
        }
    }
    if let Some(p) = c.prop("RRULE") {
        match parse_rrule(&p.value) {
            Ok(r) => {
                if let Some(a) = &ev.start {
                    if let Err(why) = r.check_until(a) {
                        let check = if why.contains("UTC") { Check::BadValue } else { Check::MixedDateTypes };
                        s.push(check, p.line, 1, format!("{}: {why}", label(&ev)));
                    }
                }
                ev.rrule_canonical = Some(r.canonical());
                ev.rrule = Some(p.value.trim().to_string());
            }
            Err(why) => s.push(Check::BadValue, p.line, 1, format!("RRULE 값 '{}'을(를) 읽을 수 없어요: {why}", p.value)),
        }
    }
    for name in ["EXDATE", "RDATE"] {
        for p in c.props_named(name) {
            let (value, tzid) = (p.param("VALUE"), p.param("TZID"));
            if value.is_some_and(|v| v.eq_ignore_ascii_case("PERIOD")) {
                continue;
            }
            for v in p.value.split(',') {
                let Some(w) = read_when(p, v, value, tzid, s) else { continue };
                if ev.start.as_ref().is_some_and(|a| a.is_date() != w.is_date()) {
                    s.push(
                        Check::MixedDateTypes,
                        p.line,
                        1,
                        format!("{}의 {name} 값 '{v}'이(가) 시작과 종류(날짜/시각)가 달라요", label(&ev)),
                    );
                }
            }
        }
    }
    match c.prop("DTSTAMP") {
        None => st.missing_dtstamp.add(c.line),
        Some(p) => {
            if !is_utc(p) {
                st.missing_dtstamp.add(p.line);
            }
        }
    }
    for a in &c.children {
        if a.name != "VALARM" {
            continue;
        }
        once(a, ALARM_ONCE, "알림", s);
        let trigger = a.prop("TRIGGER");
        if let Some(p) = trigger {
            let ok = if p.param("VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE-TIME")) {
                is_utc(p)
            } else {
                parse_duration(&p.value).is_ok()
            };
            if !ok {
                s.push(
                    Check::BadValue,
                    p.line,
                    1,
                    format!(
                        "알림 TRIGGER 값 '{}'이(가) 틀렸어요. -PT10M 같은 기간이나 VALUE=DATE-TIME을 붙인 UTC 시각이어야 해요",
                        p.value
                    ),
                );
            }
        }
        ev.alarms.push(Alarm {
            action: a.prop("ACTION").map(|p| p.value.trim().to_ascii_uppercase()),
            trigger: trigger.map(|p| p.value.trim().to_string()),
            line: a.line,
        });
    }
    match &ev.uid {
        None => st.missing_uid.add(c.line),
        Some(u) if u.is_empty() => st.missing_uid.add(c.line),
        Some(u) => {
            let rid = ev.recurrence_id.as_ref().map(When::iso).unwrap_or_default();
            let e = st.uids.entry((u.clone(), rid)).or_insert((0, c.line));
            e.0 += 1;
        }
    }
    if ev.summary.as_deref().is_none_or(|t| t.trim().is_empty()) {
        st.empty_summary.add(c.line);
    }
    ev
}

