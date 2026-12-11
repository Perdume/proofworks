//! iCalendar (`.ics`, RFC 5545) writer, reader and checker.
//!
//! `icskit` writes the calendar files that phone and PC calendars (Google,
//! Apple, Samsung, Outlook, Naver) import the same way, reads any `.ics`
//! into calendars and events, and reports what would make an app refuse a
//! file, drop or duplicate events, or show garbled Korean, in plain Korean.
//!
//! ```
//! use icskit::{Clock, Date, NewCalendar, NewEvent, Span, Time};
//!
//! let d = |m, d| Date::new(2026, m, d).unwrap();
//! let mut cal = NewCalendar::new(Clock::seoul(), (d(3, 1), Time::new(0, 0, 0).unwrap()));
//! cal.name = Some(String::from("2026 학사일정"));
//! // "3월 2일~4일": both days included; the file gets the exclusive DTEND 20260305.
//! cal.events.push(NewEvent::new(Span::Days { first: d(3, 2), last: d(3, 4) }, "입학식, 신입생 적응 주간"));
//! let at = |h| (d(3, 9), Time::new(h, 0, 0).unwrap());
//! let mut meeting = NewEvent::new(Span::Timed { start: at(15), end: Some(at(16)) }, "학부모 총회");
//! meeting.alarms.push(30);
//! cal.events.push(meeting);
//! let ics = icskit::write(&cal).unwrap();
//! assert!(ics.contains("DTEND;VALUE=DATE:20260305\r\n"));
//! assert!(ics.contains("SUMMARY:입학식\\, 신입생 적응 주간\r\n"));
//! assert!(ics.contains("DTSTART;TZID=Asia/Seoul:20260309T150000\r\n"));
//!
//! let report = icskit::read(ics.as_bytes());
//! assert!(report.findings.is_empty());
//! let first = report.events().next().unwrap();
//! assert_eq!(first.summary.as_deref(), Some("입학식, 신입생 적응 주간"));
//! assert_eq!(first.last_day(), Some(d(3, 4)));
//! ```
//!
//! **Korean text and line folding.** A content line longer than 75 octets
//! is folded onto continuation lines. A Hangul syllable is 3 octets in
//! UTF-8; a writer that folds at exactly 75 octets cuts one in two, and a
//! reader that decodes each physical line on its own shows `�`. [`fold`]
//! cuts only between characters (checked for every Hangul syllable at every
//! offset), and [`read`] reports files folded the other way (`split-utf8`).
//!
//! **All-day events end the day after.** DTEND is exclusive: an event on
//! the 2nd to the 4th has `DTEND;VALUE=DATE:20260305`. [`Span::Days`]
//! takes the last day included, as people write it; `DTEND` equal to
//! `DTSTART` is reported (`end-not-after-start`).
//!
//! The checks are listed in [`Check`] with [`Check::about`]; each finding
//! has a line number and a Korean message ([`Finding`]).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod findings;
mod json;
mod line;
mod parse;
mod read;
mod rrule;
mod text;
mod time;
mod write;

pub use findings::{Check, Finding, Severity};
pub use json::json_str;
pub use line::{Count, Eol, Layout, Logical, MAX_OCTETS, Param, Prop, fold, param_value, parse_line, scan, unfold};
pub use parse::{Component, MAX_DEPTH, Tree, tree};
pub use read::{Alarm, Calendar, Event, MAX_PER_CHECK, Report, fixed_offset, iana_like, read};
pub use rrule::{Freq, Rule, parse_rrule};
pub use text::{TextNotes, escape_text, split_text_list, unescape_text};
pub use time::{
    Date, Duration, Time, When, Zone, month_days, parse_date, parse_date_time, parse_duration, parse_offset, parse_when,
};
pub use write::{Clock, NewCalendar, NewEvent, Span, WriteError, stable_uid, write};
