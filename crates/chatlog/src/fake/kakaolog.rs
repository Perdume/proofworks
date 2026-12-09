//! Stand-in for the `kakaolog` engine (brief R5-05, PR #213) until it is
//! merged.
//!
//! Same names, fields and methods as that crate's public API, so swapping it
//! for the real crate is a change of `use` paths: [`parse`], [`parse_str`],
//! [`detect`], [`Chat`], [`Msg`], [`Format`], [`Encoding`], [`Kind`],
//! [`Reason`].
//!
//! Deliberately small: the three Korean `.txt` exports (PC, Android, iPhone)
//! and the plainest doubt rules. The real engine adds the English and CSV
//! exports, the full system-line table, the longest-run ORDER rule, limits and
//! fuzzing.
use std::fmt;

/// Year, month, day, hour (0..=23), minute.
pub type At = (u16, u8, u8, u8, u8);

/// An export format: device family and language setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Format {
    /// Windows PC, Korean: `[이름] [오후 3:04] 내용`.
    PcKo,
    /// Windows PC, English.
    PcEn,
    /// Android, Korean: `2024년 1월 1일 오후 3:04, 이름 : 내용`.
    AndroidKo,
    /// Android, English.
    AndroidEn,
    /// iPhone, Korean: `2024. 1. 1. 오후 3:04, 이름 : 내용`.
    IosKo,
    /// iPhone, English.
    IosEn,
    /// `2024-01-01 오후 3:04, 이름 : 내용`.
    MobileKoDash,
    /// PC / Mac CSV.
    Csv,
    /// Nothing matched.
    Unknown,
}

impl Format {
    /// Stable id (`pc-ko`, `android-ko`, ...).
    pub fn id(self) -> &'static str {
        match self {
            Format::PcKo => "pc-ko",
            Format::PcEn => "pc-en",
            Format::AndroidKo => "android-ko",
            Format::AndroidEn => "android-en",
            Format::IosKo => "ios-ko",
            Format::IosEn => "ios-en",
            Format::MobileKoDash => "mobile-ko-dash",
            Format::Csv => "csv",
            Format::Unknown => "unknown",
        }
    }

    /// Plain Korean name for a user interface.
    pub fn label_ko(self) -> &'static str {
        match self {
            Format::PcKo => "PC(윈도우) 한국어",
            Format::PcEn => "PC(윈도우) 영어",
            Format::AndroidKo => "안드로이드 한국어",
            Format::AndroidEn => "안드로이드 영어",
            Format::IosKo => "아이폰 한국어",
            Format::IosEn => "아이폰 영어",
            Format::MobileKoDash => "모바일 한국어(새 날짜 모양)",
            Format::Csv => "PC·맥 CSV",
            Format::Unknown => "알 수 없음",
        }
    }
}

/// How the bytes were decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Encoding {
    Utf8,
    /// UTF-8 starting with EF BB BF.
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Not valid UTF-8: this many invalid sequences became U+FFFD.
    Utf8Lossy {
        replaced: u32,
    },
    /// Text handed over as `&str`.
    Text,
}

impl Encoding {
    /// Stable id.
    pub fn id(self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf-8",
            Encoding::Utf8Bom => "utf-8-bom",
            Encoding::Utf16Le => "utf-16le",
            Encoding::Utf16Be => "utf-16be",
            Encoding::Utf8Lossy { .. } => "utf-8-lossy",
            Encoding::Text => "text",
        }
    }
}

/// What a message is, read from its placeholder text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Text,
    Photo,
    Video,
    Voice,
    File,
    Emoticon,
    Deleted,
    /// Joins, leaves, invitations: lines without a sender.
    System,
}

impl Kind {
    pub const ALL: [Kind; 8] = [Kind::Text, Kind::Photo, Kind::Video, Kind::Voice, Kind::File, Kind::Emoticon, Kind::Deleted, Kind::System];

    /// Stable id.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Photo => "photo",
            Kind::Video => "video",
            Kind::Voice => "voice",
            Kind::File => "file",
            Kind::Emoticon => "emoticon",
            Kind::Deleted => "deleted",
            Kind::System => "system",
        }
    }

    /// Inverse of [`Kind::id`].
    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }

    /// Plain Korean name for a user interface.
    pub fn label_ko(self) -> &'static str {
        match self {
            Kind::Text => "글",
            Kind::Photo => "사진",
            Kind::Video => "동영상",
            Kind::Voice => "음성",
            Kind::File => "파일",
            Kind::Emoticon => "이모티콘",
            Kind::Deleted => "삭제됨",
            Kind::System => "알림",
        }
    }
}

/// Why a message may be text pasted inside the previous message (bit set).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Reason(u8);

impl Reason {
    /// The time is earlier than the message before it.
    pub const ORDER: Reason = Reason(1);
    /// The date in the line differs from the day header above it.
    pub const DATE: Reason = Reason(2);
    /// A day divider that went back in time appeared above this line.
    pub const DAY: Reason = Reason(4);
    /// The previous message ends with export furniture.
    pub const TRAIL: Reason = Reason(8);
    /// A sender not seen before, at a time not later than the last message.
    pub const NAME: Reason = Reason(16);
    pub const ALL: [Reason; 5] = [Reason::ORDER, Reason::DATE, Reason::DAY, Reason::TRAIL, Reason::NAME];

    pub const fn empty() -> Reason {
        Reason(0)
    }
    pub const fn bits(self) -> u8 {
        self.0
    }
    pub const fn from_bits(bits: u8) -> Reason {
        Reason(bits & 31)
    }
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub const fn contains(self, other: Reason) -> bool {
        self.0 & other.0 == other.0
    }
    pub const fn union(self, other: Reason) -> Reason {
        Reason(self.0 | other.0)
    }
    /// The single reasons in this set.
    pub fn iter(self) -> impl Iterator<Item = Reason> {
        Reason::ALL.into_iter().filter(move |r| self.contains(*r))
    }
    /// Id of a single reason (`order`, `date`, `day`, `trail`, `name`).
    pub fn id(self) -> &'static str {
        match self.0 {
            1 => "order",
            2 => "date",
            4 => "day",
            8 => "trail",
            16 => "name",
            _ => "mixed",
        }
    }
    /// Inverse of [`Reason::id`].
    pub fn from_id(id: &str) -> Option<Reason> {
        Reason::ALL.into_iter().find(|r| r.id() == id)
    }
    /// Plain Korean explanation of a single reason.
    pub fn label_ko(self) -> &'static str {
        match self.0 {
            1 => "시각이 앞뒤 메시지 순서와 맞지 않아요",
            2 => "줄 안의 날짜가 날짜 줄과 달라요",
            4 => "위에 날짜가 거꾸로 가는 날짜 줄이 있어요",
            8 => "앞 메시지가 내보내기 파일의 머리줄·날짜 줄로 끝나요",
            16 => "그때까지 나온 적 없는 이름이에요",
            _ => "여러 이유",
        }
    }
}

impl fmt::Debug for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reason(")?;
        for (k, r) in self.iter().enumerate() {
            if k > 0 {
                f.write_str("|")?;
            }
            f.write_str(r.id())?;
        }
        f.write_str(")")
    }
}

impl std::ops::BitOr for Reason {
    type Output = Reason;
    fn bitor(self, rhs: Reason) -> Reason {
        self.union(rhs)
    }
}

impl std::ops::BitOrAssign for Reason {
    fn bitor_assign(&mut self, rhs: Reason) {
        *self = self.union(rhs);
    }
}

/// One message (or system line) of the export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Msg {
    pub at: At,
    /// Seconds, when the export has them (CSV).
    pub sec: Option<u8>,
    /// `false` when the line has no time of its own and `at` was borrowed.
    pub timed: bool,
    /// Empty for system lines.
    pub sender: String,
    pub kind: Kind,
    /// The text, with continuation lines joined by `\n`.
    pub text: String,
    /// First physical line (1-based).
    pub line_no: u32,
    /// Last physical line.
    pub last_line: u32,
    /// Set when the line may be text pasted inside the previous message.
    pub doubt: Option<Reason>,
}

/// A read export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chat {
    pub format: Format,
    pub encoding: Encoding,
    /// Room name from the title line.
    pub room: Option<String>,
    /// Saved-date text, verbatim.
    pub saved: Option<String>,
    pub messages: Vec<Msg>,
    /// Lines that are neither part of a message nor export furniture.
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

fn decode(bytes: &[u8]) -> (String, Encoding) {
    let utf16 = |be: bool| {
        let units =
            bytes[2..].chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) });
        char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect::<String>()
    };
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return (utf16(false), Encoding::Utf16Le);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return (utf16(true), Encoding::Utf16Be);
    }
    let (body, bom) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(b) => (b, true),
        None => (bytes, false),
    };
    match std::str::from_utf8(body) {
        Ok(s) => (s.to_string(), if bom { Encoding::Utf8Bom } else { Encoding::Utf8 }),
        Err(_) => {
            let s = String::from_utf8_lossy(body).into_owned();
            let replaced = s.chars().filter(|&c| c == '\u{FFFD}').count() as u32;
            (s, Encoding::Utf8Lossy { replaced })
        }
    }
}

/// Read an export from bytes (UTF-8 with or without BOM, or UTF-16 with BOM).
pub fn parse(bytes: &[u8]) -> Chat {
    let (text, encoding) = decode(bytes);
    let mut chat = parse_str(&text);
    chat.encoding = encoding;
    chat
}

/// Read an export from text, detecting the format.
pub fn parse_str(text: &str) -> Chat {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let format = detect(text);
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let n = if text.ends_with('\n') { lines.len() - 1 } else { lines.len() };
    let mut chat =
        Chat { format, encoding: Encoding::Text, room: None, saved: None, messages: Vec::new(), unparsed: Vec::new(), lines: n as u32 };
    if format == Format::Unknown {
        chat.unparsed = (0..n).filter(|&i| !lines[i].trim().is_empty()).map(|i| i as u32 + 1).collect();
        return chat;
    }
    read(&mut chat, &lines[..n]);
    chat
}

/// Which of the formats this stand-in knows matches most of the first lines.
pub fn detect(text: &str) -> Format {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut best = (0usize, Format::Unknown);
    for f in [Format::PcKo, Format::AndroidKo, Format::IosKo] {
        let hits = text.split('\n').take(4000).filter(|l| message(f, l.trim_end_matches('\r')).is_some()).count();
        if hits > best.0 {
            best = (hits, f);
        }
    }
    best.1
}

/// A message line: date (if the line has one), hour, minute, sender (empty
/// for a system line), text.
type Line<'a> = (Option<(u16, u8, u8)>, u8, u8, &'a str, &'a str);

fn num<T: std::str::FromStr>(s: &str) -> Option<T> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// `오전 9:05` / `오후 12:00` / `13:30` → (hour, minute), and the rest.
fn clock(s: &str, ampm_required: bool) -> Option<(u8, u8, &str)> {
    let (pm, s) = if let Some(r) = s.strip_prefix("오전 ") {
        (Some(false), r)
    } else if let Some(r) = s.strip_prefix("오후 ") {
        (Some(true), r)
    } else if ampm_required {
        return None;
    } else {
        (None, s)
    };
    let colon = s.find(':')?;
    let h: u8 = num(&s[..colon])?;
    let rest = &s[colon + 1..];
    if rest.len() < 2 || !rest.is_char_boundary(2) {
        return None;
    }
    let m: u8 = num(&rest[..2])?;
    let h = match pm {
        Some(pm) if (1..=12).contains(&h) => (h % 12) + if pm { 12 } else { 0 },
        None if h < 24 => h,
        _ => return None,
    };
    (m < 60).then_some((h, m, &rest[2..]))
}

/// `2024년 1월 1일` → date and rest.
fn ko_date(s: &str) -> Option<((u16, u8, u8), &str)> {
    let (y, r) = s.split_once("년 ")?;
    let (m, r) = r.split_once("월 ")?;
    let (d, r) = r.split_once('일')?;
    let date = (num(y)?, num(m)?, num(d)?);
    valid(date).then_some((date, r))
}

/// `2024. 1. 1.` → date and rest.
fn dot_date(s: &str) -> Option<((u16, u8, u8), &str)> {
    let (y, r) = s.split_once(". ")?;
    let (m, r) = r.split_once(". ")?;
    let (d, r) = r.split_once('.')?;
    let date = (num(y)?, num(m)?, num(d)?);
    valid(date).then_some((date, r))
}

fn valid((y, m, d): (u16, u8, u8)) -> bool {
    y >= 1900 && (1..=12).contains(&m) && (1..=31).contains(&d)
}

fn message(f: Format, l: &str) -> Option<Line<'_>> {
    match f {
        Format::PcKo => {
            let rest = l.strip_prefix('[')?;
            let mut from = 0;
            while let Some(p) = rest[from..].find("] [").map(|p| p + from) {
                if let Some((h, m, r)) = clock(&rest[p + 3..], true) {
                    if let Some(text) = r.strip_prefix("] ").or_else(|| (r == "]").then_some("")) {
                        return Some((None, h, m, &rest[..p], text));
                    }
                }
                from = p + 3;
            }
            None
        }
        Format::AndroidKo | Format::IosKo => {
            let (date, r) = if f == Format::AndroidKo { ko_date(l)? } else { dot_date(l)? };
            let (h, m, r) = clock(r.strip_prefix(' ')?, f == Format::AndroidKo)?;
            if let Some(r) = r.strip_prefix(", ") {
                return Some(match r.split_once(" : ") {
                    Some((who, text)) => (Some(date), h, m, who, text),
                    None if system_text(r) => (Some(date), h, m, "", r),
                    None => (Some(date), h, m, r.strip_suffix(" :").unwrap_or(r), ""),
                });
            }
            let r = r.strip_prefix(": ")?;
            Some((Some(date), h, m, "", r))
        }
        _ => None,
    }
}

/// `--------------- 2024년 1월 1일 월요일 ---------------` (PC) or
/// `2024년 1월 1일 월요일` (mobile).
fn day_line(f: Format, l: &str) -> Option<(u16, u8, u8)> {
    let inner = if f == Format::PcKo { l.strip_prefix("--------------- ")?.strip_suffix(" ---------------")? } else { l };
    let (date, rest) = ko_date(inner)?;
    let w = rest.strip_prefix(' ')?;
    (w.chars().count() == 3 && w.ends_with("요일")).then_some(date)
}

const SYSTEM_ENDS: [&str; 6] =
    ["님이 들어왔습니다.", "님이 나갔습니다.", "초대했습니다.", "내보냈습니다.", "님이 퇴장하셨습니다.", "님이 방장이 되었습니다."];

fn system_text(s: &str) -> bool {
    SYSTEM_ENDS.iter().any(|e| s.ends_with(e))
}

/// Names a system line mentions (`A님이 B님을 초대했습니다.` → A, B).
fn system_names(s: &str) -> Vec<String> {
    s.split("님")
        .filter_map(|p| {
            let p = ["이 ", "을 ", ", ", "과 ", "와 "].iter().find_map(|x| p.strip_prefix(x)).unwrap_or(p).trim();
            (!p.is_empty() && !p.ends_with('.')).then(|| p.to_string())
        })
        .take(8)
        .collect()
}

fn kind_of(text: &str) -> Kind {
    match text {
        "사진" | "<사진 읽지 않음>" => Kind::Photo,
        "동영상" | "<동영상 읽지 않음>" => Kind::Video,
        "음성메시지" => Kind::Voice,
        "이모티콘" => Kind::Emoticon,
        "삭제된 메시지입니다." => Kind::Deleted,
        t if t.starts_with("파일: ") => Kind::File,
        t if t.strip_prefix("사진 ").and_then(|r| r.strip_suffix('장')).is_some_and(|n| num::<u32>(n).is_some()) => Kind::Photo,
        _ => Kind::Text,
    }
}

fn furniture(f: Format, l: &str) -> bool {
    l.ends_with("님과 카카오톡 대화")
        || l.ends_with("과 카카오톡 대화")
        || l.starts_with("저장한 날짜 : ")
        || day_line(f, l).is_some()
        || [Format::PcKo, Format::AndroidKo, Format::IosKo].into_iter().any(|g| g != f && message(g, l).is_some())
}

fn read(chat: &mut Chat, lines: &[&str]) {
    let f = chat.format;
    let mut day: Option<(u16, u8, u8)> = None;
    let mut seen: Vec<String> = Vec::new();
    let mut last_key: Option<At> = None; // last unmarked message time
    let mut prev_key: Option<At> = None; // time of the message before
    let mut back = false; // after a PC day divider that went back
    let mut trail = false; // the current message's last line was furniture
    for (i, &l) in lines.iter().enumerate() {
        let no = i as u32 + 1;
        if chat.messages.is_empty() && i < 3 {
            if let Some(room) = l.strip_suffix(" 님과 카카오톡 대화").or_else(|| l.strip_suffix("과 카카오톡 대화")) {
                chat.room = Some(room.trim_start_matches('\u{FEFF}').to_string());
                if !room.contains(' ') && !room.contains('(') {
                    seen.push(room.to_string());
                }
                continue;
            }
            if let Some(s) = l.strip_prefix("저장한 날짜 : ") {
                chat.saved = Some(s.to_string());
                continue;
            }
        }
        if let Some(d) = day_line(f, l) {
            let forward = day.is_none_or(|old| d > old);
            if f != Format::PcKo || forward || chat.messages.is_empty() {
                day = Some(d);
                back = false;
                trail = false;
                continue;
            }
            // a PC divider going back: pasted text, kept in the message
            back = true;
        }
        if let Some((date, h, m, who, text)) = message(f, l) {
            let date = date.or(day).unwrap_or((0, 0, 0));
            let at = (date.0, date.1, date.2, h, m);
            let mut why = Reason::empty();
            if prev_key.is_some_and(|p| at < p) {
                why |= Reason::ORDER;
            }
            if let (Some(line_date), Some(d)) = (message(f, l).and_then(|x| x.0), day) {
                if line_date != d {
                    why |= Reason::DATE;
                }
            }
            if back {
                why |= Reason::DAY;
            }
            if trail {
                why |= Reason::TRAIL;
            }
            if !who.is_empty() && !seen.iter().any(|s| s == who) && last_key.is_some_and(|k| at <= k) {
                why |= Reason::NAME;
            }
            if !who.is_empty() && !seen.iter().any(|s| s == who) {
                seen.push(who.to_string());
            }
            let kind = if who.is_empty() { Kind::System } else { Kind::Text };
            if kind == Kind::System {
                seen.extend(system_names(text));
            }
            chat.messages.push(Msg {
                at,
                sec: None,
                timed: true,
                sender: who.to_string(),
                kind,
                text: text.to_string(),
                line_no: no,
                last_line: no,
                doubt: (!why.is_empty()).then_some(why),
            });
            prev_key = Some(at);
            if why.is_empty() {
                last_key = Some(at);
            }
            trail = false;
            continue;
        }
        if f == Format::PcKo && system_text(l) && !l.starts_with(char::is_whitespace) && !chat.messages.is_empty() {
            let (y, mo, d) = day.unwrap_or((0, 0, 0));
            let (h, mi) = chat.messages.last().filter(|p| (p.at.0, p.at.1, p.at.2) == (y, mo, d)).map_or((0, 0), |p| (p.at.3, p.at.4));
            seen.extend(system_names(l));
            chat.messages.push(Msg {
                at: (y, mo, d, h, mi),
                sec: None,
                timed: false,
                sender: String::new(),
                kind: Kind::System,
                text: l.to_string(),
                line_no: no,
                last_line: no,
                doubt: None,
            });
            trail = false;
            continue;
        }
        match chat.messages.last_mut() {
            Some(m) => {
                m.text.push('\n');
                m.text.push_str(l);
                m.last_line = no;
                trail = furniture(f, l);
            }
            None if l.trim().is_empty() => {}
            None => chat.unparsed.push(no),
        }
    }
    for m in &mut chat.messages {
        if m.kind != Kind::System {
            // trailing blank lines belong to no one
            while m.text.ends_with('\n') && m.last_line > m.line_no {
                m.text.pop();
                m.last_line -= 1;
            }
            m.kind = kind_of(&m.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_formats() {
        let pc = "우리 반 님과 카카오톡 대화\n저장한 날짜 : 2024-01-02 09:00:00\n\n--------------- 2024년 1월 1일 월요일 ---------------\n[박[팀장]] [오전 12:00] 새해\n둘째 줄\n김민수님이 들어왔습니다.\n[김민수] [오후 12:30] 사진\n";
        let c = parse(pc.as_bytes());
        assert_eq!((c.format, c.room.as_deref(), c.lines), (Format::PcKo, Some("우리 반"), 8));
        let m = &c.messages;
        assert_eq!(
            (m[0].sender.as_str(), m[0].at, m[0].text.as_str(), m[0].last_line),
            ("박[팀장]", (2024, 1, 1, 0, 0), "새해\n둘째 줄", 6)
        );
        assert_eq!((m[1].kind, m[1].timed), (Kind::System, false));
        assert_eq!((m[2].kind, m[2].line_no, m[2].at.3), (Kind::Photo, 8, 12));
        let and =
            "2024년 3월 1일 금요일\n2024년 3월 1일 오후 1:00, 최 :D : 공지 : 10시\n2024년 3월 1일 오후 1:01, 정 다운님이 나갔습니다.\n";
        let c = parse(and.as_bytes());
        assert_eq!(c.format, Format::AndroidKo);
        assert_eq!((c.messages[0].sender.as_str(), c.messages[0].text.as_str()), ("최 :D", "공지 : 10시"));
        assert_eq!(c.messages[1].kind, Kind::System);
        let ios = "2024. 5. 31. 13:30, (주)한빛 : 24시간\n2024. 5. 31. 오후 12:00: 담임님이 들어왔습니다.\n";
        let c = parse(ios.as_bytes());
        assert_eq!((c.format, c.messages[0].at.3, c.messages[1].kind), (Format::IosKo, 13, Kind::System));
        assert_eq!(c.messages[1].doubt, Some(Reason::ORDER));
    }

    #[test]
    fn pasted_lines_are_marked() {
        let pc = "--------------- 2024년 1월 4일 목요일 ---------------\n[김민수] [오후 2:00] 시작\n[이 서연] [오후 3:10] 붙여요\n[박[팀장]] [오후 1:15] 그건 다음 주에\n[이 서연] [오후 3:11] 확인\n";
        let c = parse(pc.as_bytes());
        assert_eq!(c.messages[2].doubt, Some(Reason::ORDER | Reason::NAME));
        assert_eq!(c.doubtful(), 1);
    }

    #[test]
    fn utf16_and_unknown() {
        let s = "[가] [오전 9:00] 안녕\n";
        let mut b = vec![0xFF, 0xFE];
        b.extend(s.encode_utf16().flat_map(|u| u.to_le_bytes()));
        let c = parse(&b);
        assert_eq!((c.encoding, c.messages.len()), (Encoding::Utf16Le, 1));
        let c = parse(b"hello\n\nworld\n");
        assert_eq!((c.format, c.unparsed.clone()), (Format::Unknown, vec![1, 3]));
    }
}
