//! Writing messages back in an export format, from the same pattern table
//! the reader uses (first alternative of each list). The tests use it for the
//! round trip generator -> writer -> reader; callers can use it to save a
//! filtered chat in the shape it came in.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::pattern::{MONTHS, MONTHS_ABBR, T, WEEKDAYS_EN, WEEKDAYS_KO};
use crate::{Format, Kind, Msg, weekday};

/// The whole export file. Title and saved lines are written when given.
pub fn render(format: Format, room: Option<&str>, saved: Option<&str>, msgs: &[Msg]) -> String {
    render_with_lines(format, room, saved, msgs).0
}

/// [`render`] and the first line number of every message.
pub fn render_with_lines(
    format: Format,
    room: Option<&str>,
    saved: Option<&str>,
    msgs: &[Msg],
) -> (String, Vec<u32>) {
    let mut o = String::new();
    let mut line: u32 = 0;
    let mut at = Vec::with_capacity(msgs.len());
    let push = |o: &mut String, s: &str, line: &mut u32| {
        o.push_str(s);
        o.push('\n');
        *line += 1 + s.matches('\n').count() as u32;
    };
    if format == Format::Csv {
        push(&mut o, "Date,User,Message", &mut line);
        for m in msgs {
            at.push(line + 1);
            let mut row = String::new();
            if m.timed {
                let (y, mo, d, h, mi) = m.at;
                let _ = write!(
                    row,
                    "{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{:02}",
                    m.sec.unwrap_or(0)
                );
            }
            row.push(',');
            csv_field(&mut row, &m.sender);
            row.push(',');
            csv_field(&mut row, &m.text);
            push(&mut o, &row, &mut line);
        }
        return (o, at);
    }
    if format.spec().is_none() {
        return (o, at);
    }
    if let Some(r) = room {
        let t = if format.english() {
            alloc::format!("KakaoTalk Chats with {r}")
        } else {
            alloc::format!("{r} 님과 카카오톡 대화")
        };
        push(&mut o, &t, &mut line);
    }
    if let Some(s) = saved {
        let t = if format.english() {
            alloc::format!("Date Saved : {s}")
        } else {
            alloc::format!("저장한 날짜 : {s}")
        };
        push(&mut o, &t, &mut line);
    }
    if room.is_some() || saved.is_some() {
        push(&mut o, "", &mut line);
    }
    let mut day: Option<(u16, u8, u8)> = None;
    for m in msgs {
        let d = (m.at.0, m.at.1, m.at.2);
        if day != Some(d) && (m.timed || day.is_none()) {
            day = Some(d);
            push(&mut o, &render_day(format, d), &mut line);
        }
        at.push(line + 1);
        let mut s = render_line(format, m);
        if let Some(nl) = m.text.find('\n') {
            s.push_str(&m.text[nl..]);
        }
        push(&mut o, &s, &mut line);
    }
    (o, at)
}

/// The first line of one message in `format` (no continuation lines).
pub fn render_line(format: Format, m: &Msg) -> String {
    let first = m.text.split('\n').next().unwrap_or("");
    let mut o = String::new();
    let Some(spec) = format.spec() else {
        return o;
    };
    if m.kind == Kind::System {
        match spec.sys.first() {
            Some(p) if m.timed => tokens(&mut o, p, m, first),
            _ => o.push_str(first),
        }
        return o;
    }
    tokens(&mut o, spec.msg[0], m, first);
    o
}

/// The day divider of `format` for a date.
pub fn render_day(format: Format, (y, mo, d): (u16, u8, u8)) -> String {
    let mut o = String::new();
    if let Some(spec) = format.spec() {
        let m = Msg {
            at: (y, mo, d, 0, 0),
            sec: None,
            timed: true,
            sender: String::new(),
            kind: Kind::Text,
            text: String::new(),
            line_no: 0,
            last_line: 0,
            doubt: None,
        };
        tokens(&mut o, spec.day[0], &m, "");
    }
    o
}

fn tokens(o: &mut String, pat: &[T], m: &Msg, first: &str) {
    let (y, mo, d, h, mi) = m.at;
    let mi_idx = (mo as usize).clamp(1, 12) - 1;
    for t in pat {
        match *t {
            T::L(s) => o.push_str(s),
            T::Sp => o.push(' '),
            T::Dash => o.push_str("---------------"),
            T::Y => {
                let _ = write!(o, "{y:04}");
            }
            T::Mo => {
                let _ = write!(o, "{mo}");
            }
            T::Mo2 => {
                let _ = write!(o, "{mo:02}");
            }
            T::D => {
                let _ = write!(o, "{d}");
            }
            T::D2 => {
                let _ = write!(o, "{d:02}");
            }
            T::MonName => o.push_str(MONTHS[mi_idx]),
            T::MonAbbr => o.push_str(MONTHS_ABBR[mi_idx]),
            T::WdKo => o.push_str(WEEKDAYS_KO[weekday(y, mo, d)]),
            T::WdEn => o.push_str(WEEKDAYS_EN[weekday(y, mo, d)]),
            T::ApKo => o.push_str(if h >= 12 { "오후" } else { "오전" }),
            T::ApEn => o.push_str(if h >= 12 { "PM" } else { "AM" }),
            T::H12 => {
                let _ = write!(o, "{}", if h % 12 == 0 { 12 } else { h % 12 });
            }
            T::H24 => {
                let _ = write!(o, "{h}");
            }
            T::Mi => {
                let _ = write!(o, "{mi:02}");
            }
            T::OptSec => {
                if let Some(s) = m.sec {
                    let _ = write!(o, ":{s:02}");
                }
            }
            T::Name(term) => {
                o.push_str(&m.sender);
                o.push_str(term);
            }
            T::Text => {
                if !first.is_empty() {
                    o.push(' ');
                    o.push_str(first);
                }
            }
            T::Rest => o.push_str(first),
        }
    }
}

fn csv_field(o: &mut String, s: &str) {
    o.push('"');
    for ch in s.chars() {
        if ch == '"' {
            o.push('"');
        }
        o.push(ch);
    }
    o.push('"');
}
