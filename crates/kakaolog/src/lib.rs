//! KakaoTalk chat export reader.
//!
//! `kakaolog` reads the files KakaoTalk writes with "대화 내보내기" (export
//! chat) into a message table: PC `.txt` (Korean and English settings),
//! Android `.txt`, iPhone `.txt` and the PC/Mac `.csv`. Every export shape is
//! one entry of a data table ([`Format`], SPEC.md gives the source of each),
//! so a new KakaoTalk shape is a one-line change.
//!
//! ```
//! let file = "\u{FEFF}우리 반 님과 카카오톡 대화\n저장한 날짜 : 2024-01-02 09:00:00\n\n\
//! --------------- 2024년 1월 1일 월요일 ---------------\n\
//! [박[팀장]] [오전 12:00] 새해 복 많이\n받으세요 : )\n\
//! 김민수님이 들어왔습니다.\n\
//! [김민수] [오후 12:30] 사진\n";
//! let chat = kakaolog::parse(file.as_bytes());
//! assert_eq!(chat.format, kakaolog::Format::PcKo);
//! assert_eq!(chat.room.as_deref(), Some("우리 반"));
//! let m = &chat.messages;
//! assert_eq!((m[0].sender.as_str(), m[0].at), ("박[팀장]", (2024, 1, 1, 0, 0)));
//! assert_eq!(m[0].text, "새해 복 많이\n받으세요 : )");
//! assert_eq!(m[1].kind, kakaolog::Kind::System);
//! assert_eq!((m[2].kind, m[2].line_no), (kakaolog::Kind::Photo, 8));
//! assert!(m.iter().all(|m| m.doubt.is_none()));
//! ```
//!
//! **The format is ambiguous.** `.txt` exports have no escaping: a chat
//! pasted inside a message is, byte for byte, the same as real messages. The
//! reader does not guess. It reads every message-shaped line as a message and
//! marks the ones that may be pasted text with [`Msg::doubt`] (see
//! [`Reason`]). Lines it cannot read are never dropped: they continue the
//! previous message, or are listed in [`Chat::unparsed`].
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod csv;
mod decode;
mod doubt;
mod format;
mod kind;
mod out;
mod pattern;
mod render;
pub mod synth;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use decode::Encoding;
pub use doubt::Reason;
pub use format::Format;
pub use kind::Kind;
pub use render::{render, render_day, render_line, render_with_lines};

use doubt::Facts;
use pattern::{Caps, matches};

/// Year, month, day, hour (0..=23), minute. `(0, 0, 0, h, m)` when a PC
/// export line comes before any day divider.
pub type At = (u16, u8, u8, u8, u8);

/// One message (or system line) of the export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Msg {
    pub at: At,
    /// Seconds, when the export has them (CSV).
    pub sec: Option<u8>,
    /// `false` when the line has no time of its own (PC system lines, CSV
    /// rows without a date) and `at` was taken from the message before.
    pub timed: bool,
    /// Empty for system lines.
    pub sender: String,
    pub kind: Kind,
    /// The text, with continuation lines joined by `\n`.
    pub text: String,
    /// First physical line (1-based) of the message in the file.
    pub line_no: u32,
    /// Last physical line of the message.
    pub last_line: u32,
    /// Set when the line may be text pasted inside the previous message.
    pub doubt: Option<Reason>,
}

/// A read export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chat {
    pub format: Format,
    pub encoding: Encoding,
    /// Room name from the title line (`<방> 님과 카카오톡 대화`).
    pub room: Option<String>,
    /// Saved-date text after `저장한 날짜 :` / `Date Saved :`, verbatim.
    pub saved: Option<String>,
    pub messages: Vec<Msg>,
    /// Lines that are neither part of a message nor export furniture
    /// (text before the first message; broken CSV records).
    pub unparsed: Vec<u32>,
    /// Number of physical lines.
    pub lines: u32,
}

impl Chat {
    /// Number of messages with a doubt mark.
    pub fn doubtful(&self) -> usize {
        self.messages.iter().filter(|m| m.doubt.is_some()).count()
    }
}

/// Lines looked at by [`detect`].
const DETECT_LINES: usize = 4000;

/// Read an export from bytes (UTF-8 with or without BOM, or UTF-16 with BOM).
pub fn parse(bytes: &[u8]) -> Chat {
    let (text, encoding) = decode::decode(bytes);
    let mut chat = parse_str(&text);
    chat.encoding = encoding;
    chat
}

/// Read an export from bytes in a given format.
pub fn parse_bytes_as(bytes: &[u8], format: Format) -> Chat {
    let (text, encoding) = decode::decode(bytes);
    let mut chat = parse_as(&text, format);
    chat.encoding = encoding;
    chat
}

/// Read an export from text, detecting the format.
pub fn parse_str(text: &str) -> Chat {
    parse_as(text, detect(text))
}

/// Read an export from text in a given format.
pub fn parse_as(text: &str, format: Format) -> Chat {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    match format {
        Format::Csv => parse_csv(text),
        Format::Unknown => {
            let lines = split_lines(text);
            Chat {
                format,
                encoding: Encoding::Text,
                room: None,
                saved: None,
                messages: Vec::new(),
                unparsed: lines
                    .iter()
                    .filter(|(_, l)| !l.trim().is_empty())
                    .map(|(n, _)| *n)
                    .collect(),
                lines: lines.len() as u32,
            }
        }
        _ => parse_txt(text, format),
    }
}

/// Which format `text` is in: the CSV header, or the `.txt` format whose
/// message and day lines match most of the first lines.
pub fn detect(text: &str) -> Format {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let first = text.split('\n').next().unwrap_or("").trim_end_matches('\r');
    if format::csv_header(&first.split(',').collect::<Vec<_>>()) {
        return Format::Csv;
    }
    let lines = split_lines(text);
    let sample = &lines[..lines.len().min(DETECT_LINES)];
    let mut best = (0usize, Format::Unknown);
    for f in Format::TXT {
        let spec = f.spec().expect("txt format");
        let score = sample
            .iter()
            .filter(|(_, l)| {
                spec.msg
                    .iter()
                    .chain(spec.sys)
                    .chain(spec.day)
                    .any(|p| matches(p, l).is_some())
            })
            .count();
        if score > best.0 {
            best = (score, f);
        }
    }
    best.1
}

/// Physical lines with their 1-based numbers. `\r\n` and `\n` end lines; a
/// file with no `\n` at all is split at `\r`. A final line break does not
/// start another line.
fn split_lines(text: &str) -> Vec<(u32, &str)> {
    let sep = if !text.contains('\n') && text.contains('\r') {
        '\r'
    } else {
        '\n'
    };
    let mut out = Vec::new();
    let body = text.strip_suffix(sep).unwrap_or(text);
    if text.is_empty() {
        return out;
    }
    for (k, l) in body.split(sep).enumerate() {
        let l = if sep == '\n' {
            l.strip_suffix('\r').unwrap_or(l)
        } else {
            l
        };
        out.push((k as u32 + 1, l));
    }
    out
}

fn date_of(c: &Caps) -> (u16, u8, u8) {
    (c.y, c.mo, c.d)
}

fn first_match(pats: &[&[pattern::T]], line: &str) -> Option<Caps> {
    pats.iter().find_map(|p| matches(p, line))
}

/// A line that only export files contain: title, saved date, a day divider of
/// any format, or a message / system line of another `.txt` format.
fn furniture(line: &str, own: Format) -> bool {
    if format::title(line).is_some() || format::saved(line).is_some() {
        return true;
    }
    if format::csv_header(&line.split(',').collect::<Vec<_>>()) {
        return true;
    }
    Format::TXT.iter().any(|&f| {
        let spec = f.spec().expect("txt format");
        first_match(spec.day, line).is_some()
            || (f != own
                && (first_match(spec.msg, line).is_some() || first_match(spec.sys, line).is_some()))
    })
}

fn parse_txt(text: &str, format: Format) -> Chat {
    let spec = format.spec().expect("txt format");
    let lines = split_lines(text);
    let mut msgs: Vec<Msg> = Vec::new();
    let mut facts: Vec<Facts> = Vec::new();
    let mut unparsed = Vec::new();
    let mut room: Option<String> = None;
    let mut saved: Option<String> = None;
    let mut seen_content = false;
    let mut cur_day: Option<(u16, u8, u8)> = None;
    let mut day_group: u32 = 0;
    let mut groups: u32 = 0;
    let mut prev_furniture = false;
    let dated = format.dated_lines();

    for &(no, line) in &lines {
        if msgs.is_empty() {
            if line.trim().is_empty() {
                continue;
            }
            if !seen_content && room.is_none() && saved.is_none() {
                if let Some(r) = format::title(line) {
                    room = Some(r.to_string());
                    continue;
                }
            }
            if !seen_content && saved.is_none() {
                if let Some(s) = format::saved(line) {
                    saved = Some(s.to_string());
                    continue;
                }
            }
        }
        if let Some(c) = first_match(spec.day, line) {
            let date = date_of(&c);
            if cur_day.is_none_or(|d| date > d) {
                cur_day = Some(date);
                day_group = 0;
                prev_furniture = false;
                seen_content = true;
                continue;
            }
            // A day divider that does not move forward: text of the message
            // above (pasted), and the lines after it are suspect.
            if !dated && day_group == 0 && !msgs.is_empty() {
                groups += 1;
                day_group = groups;
            }
            continuation(&mut msgs, &mut unparsed, no, line);
            prev_furniture = !msgs.is_empty();
            continue;
        }
        let (caps, system) = match first_match(spec.msg, line) {
            Some(c) => (Some(c), false),
            None => (first_match(spec.sys, line), true),
        };
        if let Some(c) = caps {
            let date = if c.has_date {
                date_of(&c)
            } else {
                cur_day.unwrap_or((0, 0, 0))
            };
            let (sender, kind) = if system {
                (String::new(), Kind::System)
            } else {
                (line[c.name.0..c.name.1].to_string(), Kind::Text)
            };
            msgs.push(Msg {
                at: (date.0, date.1, date.2, c.h, c.mi),
                sec: c.sec,
                timed: true,
                sender,
                kind,
                text: line[c.text.0..c.text.1].to_string(),
                line_no: no,
                last_line: no,
                doubt: None,
            });
            facts.push(Facts {
                date_mismatch: dated && cur_day.is_some_and(|d| d != date),
                day_group,
                trail: prev_furniture,
            });
            prev_furniture = false;
            seen_content = true;
            continue;
        }
        if !dated && kind::untimed_system(line) {
            let day = cur_day.unwrap_or((0, 0, 0));
            let at = match msgs.last() {
                Some(m) if (m.at.0, m.at.1, m.at.2) == day => m.at,
                _ => (day.0, day.1, day.2, 0, 0),
            };
            msgs.push(Msg {
                at,
                sec: None,
                timed: false,
                sender: String::new(),
                kind: Kind::System,
                text: line.to_string(),
                line_no: no,
                last_line: no,
                doubt: None,
            });
            facts.push(Facts {
                date_mismatch: false,
                day_group,
                trail: prev_furniture,
            });
            prev_furniture = false;
            seen_content = true;
            continue;
        }
        continuation(&mut msgs, &mut unparsed, no, line);
        prev_furniture = !msgs.is_empty() && furniture(line, format);
        seen_content = true;
    }

    for m in &mut msgs {
        // Blank lines at the end separate blocks; they are not message text.
        while m.text.ends_with('\n') {
            m.text.pop();
            m.last_line -= 1;
        }
        if m.kind != Kind::System {
            m.kind = kind::classify(&m.text);
        }
    }
    doubt::mark(&mut msgs, &facts, room.as_deref(), dated);
    Chat {
        format,
        encoding: Encoding::Text,
        room,
        saved,
        messages: msgs,
        unparsed,
        lines: lines.len() as u32,
    }
}

/// Append `line` to the last message, or record it as unparsed.
fn continuation(msgs: &mut [Msg], unparsed: &mut Vec<u32>, no: u32, line: &str) {
    match msgs.last_mut() {
        Some(m) => {
            m.text.push('\n');
            m.text.push_str(line);
            m.last_line = no;
        }
        None => {
            if !line.trim().is_empty() {
                unparsed.push(no);
            }
        }
    }
}

fn parse_csv(text: &str) -> Chat {
    let recs = csv::records(text);
    let lines = split_lines(text).len() as u32;
    let mut msgs: Vec<Msg> = Vec::new();
    let mut unparsed = Vec::new();
    for (k, rec) in recs.iter().enumerate() {
        let f = &rec.fields;
        // An open quote at the end runs past the final line break.
        let last = rec.last_line.min(lines).max(rec.first_line);
        if k == 0 && format::csv_header(&f.iter().map(String::as_str).collect::<Vec<_>>()) {
            continue;
        }
        if f.len() == 1 && f[0].trim().is_empty() {
            continue;
        }
        if rec.unterminated || f.len() < 3 {
            unparsed.extend(rec.first_line..=last);
            continue;
        }
        let date = f[0].trim();
        let user = f[1].as_str();
        let message = if f.len() == 3 {
            f[2].clone()
        } else {
            f[2..].join(",")
        };
        if date.is_empty() {
            let at = msgs.last().map_or((0, 0, 0, 0, 0), |m| m.at);
            let sec = msgs.last().and_then(|m| m.sec);
            let kind = match kind::classify(&message) {
                Kind::Text if user.trim().is_empty() => Kind::System,
                k => k,
            };
            msgs.push(Msg {
                at,
                sec,
                timed: false,
                sender: user.to_string(),
                kind,
                text: message,
                line_no: rec.first_line,
                last_line: last,
                doubt: None,
            });
            continue;
        }
        match first_match(format::CSV_DATES, date) {
            Some(c) => msgs.push(Msg {
                at: (c.y, c.mo, c.d, c.h, c.mi),
                sec: c.sec,
                timed: true,
                sender: user.to_string(),
                kind: kind::classify(&message),
                text: message,
                line_no: rec.first_line,
                last_line: last,
                doubt: None,
            }),
            None => unparsed.extend(rec.first_line..=last),
        }
    }
    Chat {
        format: Format::Csv,
        encoding: Encoding::Text,
        room: None,
        saved: None,
        messages: msgs,
        unparsed,
        lines,
    }
}

/// Day of week, Monday = 0.
pub(crate) fn weekday(y: u16, m: u8, d: u8) -> usize {
    // Sakamoto, Sunday = 0
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = y as i32;
    if m < 3 {
        y -= 1;
    }
    let w =
        (y + y / 4 - y / 100 + y / 400 + T[(m as usize).clamp(1, 12) - 1] + d as i32).rem_euclid(7);
    ((w + 6) % 7) as usize
}
