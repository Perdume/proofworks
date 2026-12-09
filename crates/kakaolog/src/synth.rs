//! Synthetic chats for tests, demos and fixtures. No real conversation is
//! used anywhere: real exports are personal data.
//!
//! [`synth`] makes a chat with the awkward cases on purpose: names with
//! colons, brackets, spaces and emoji; midnight and noon; day and year
//! changes; multi-line text whose lines look almost like message lines;
//! placeholders and system lines. With a [`Paste`] mode some messages carry a
//! pasted chat in the same export format, and [`Synth::fakes`] says which
//! text lines are pasted message lines, so recall of the doubt marks can be
//! measured.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{At, Format, Kind, Msg, render_day, render_line, render_with_lines};

/// SplitMix64.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `0..n` (`n > 0`).
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
    /// True with probability `permille / 1000`.
    pub fn chance(&mut self, permille: u32) -> bool {
        self.below(1000) < permille as u64
    }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len() as u64) as usize]
    }
}

/// How pasted chats are put into messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paste {
    None,
    /// One line of the same room from the past week ("아래 봐" + line).
    Quote,
    /// Two to six lines from the past month, half the time from another
    /// room, sometimes with a day divider or the title and saved lines.
    Block,
    /// The message just above, quoted again (same minute and name).
    SameMinute,
}

impl Paste {
    pub const ALL: [Paste; 3] = [Paste::Quote, Paste::Block, Paste::SameMinute];
    pub fn id(self) -> &'static str {
        match self {
            Paste::None => "none",
            Paste::Quote => "quote",
            Paste::Block => "block",
            Paste::SameMinute => "same-minute",
        }
    }
    pub fn from_id(id: &str) -> Option<Paste> {
        [Paste::None, Paste::Quote, Paste::Block, Paste::SameMinute]
            .into_iter()
            .find(|p| p.id() == id)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub format: Format,
    pub messages: usize,
    pub seed: u64,
    pub paste: Paste,
    /// Messages that get a paste, per thousand.
    pub rate_permille: u32,
}

impl Options {
    pub fn new(format: Format, messages: usize, seed: u64) -> Options {
        Options {
            format,
            messages,
            seed,
            paste: Paste::None,
            rate_permille: 0,
        }
    }
}

/// A generated chat.
#[derive(Clone, Debug)]
pub struct Synth {
    pub format: Format,
    pub room: String,
    pub saved: String,
    /// What the reader must return (line numbers and doubt aside) when
    /// there is no paste.
    pub msgs: Vec<Msg>,
    /// `(message index, text line index)` of every pasted message line.
    pub fakes: Vec<(usize, usize)>,
}

impl Synth {
    /// The export file and the first line of every message.
    pub fn render(&self) -> (String, Vec<u32>) {
        if self.format == Format::Csv {
            return render_with_lines(self.format, None, None, &self.msgs);
        }
        render_with_lines(self.format, Some(&self.room), Some(&self.saved), &self.msgs)
    }
    /// Physical line numbers of the pasted message lines.
    pub fn fake_lines(&self, first_line: &[u32]) -> Vec<u32> {
        self.fakes
            .iter()
            .map(|&(i, k)| first_line[i] + k as u32)
            .collect()
    }
}

/// Sender names with the awkward characters on purpose. None contains
/// `" : "` (see SPEC.md §6: such a name cannot be read in mobile formats).
pub const NAMES: &[&str] = &[
    "김민수",
    "이 서연",
    "박[팀장]",
    "최: 지우",
    "Jay",
    "😀하늘",
    "(주)한빛",
    "미나] [B",
    "최 :D",
    "J.K. 🏳️‍🌈",
    "오후 3시",
    "[알림]",
    "사랑해💕💕",
    "정 다운",
];
/// Names of people from other rooms (pasted blocks).
pub const STRANGERS: &[&str] = &["낯선이", "Kim", "모르는 사람", "외부[손님]", "타방: 회원"];
const ROOMS: &[&str] = &[
    "우리 반 단톡 🎒",
    "산악회",
    "3학년 2반 학부모",
    "프로젝트: 알파",
    "[공지] 동아리",
];

/// First lines of text messages.
const FIRST_LINES: &[&str] = &[
    "안녕",
    "내일 3시 : 회의",
    "ㅋㅋ [오후 3:04] 흉내",
    "[사진]",
    "오늘 점심 뭐 먹지?",
    "Re: 회의록",
    "😀",
    "https://example.com/a?b=c",
    "회비는 2만원 : 버스 포함",
    "  앞에 공백",
    "a] [오후 3:04] b",
    "12:30, 이름 : 흉내",
    "[김민수] [오후 3:04]은 PC 형식",
    "사진 보내줘",
    "끝에 공백 ",
];
/// Continuation lines: none of them is a message, system, day or furniture
/// line of any format.
const SAFE_LINES: &[&str] = &[
    "줄2 : 둘째 줄",
    "  들여쓴 줄",
    "https://example.com/a?b=c&d=e",
    "😀👍🏻 이모지",
    "탭\t포함",
    "끝에 공백 ",
    "2024년 1월 1일 월요일 회의",
    "[김민수] 대괄호 이름 흉내",
    "ㅋㅋ [오후 3:04] 흉내",
    "--- 구분선 ---",
    "저장한 날짜는 몰라",
    "1. 첫째 2. 둘째",
    "가나다라마바사아자차카타파하가나다라마바사아자차카타파하가나다라마바사아자차카타파하",
];
const PLACEHOLDERS_KO: &[&str] = &[
    "사진",
    "사진 3장",
    "이모티콘",
    "동영상",
    "음성메시지",
    "파일: 보고서_최종.pdf",
    "삭제된 메시지입니다.",
];
const PLACEHOLDERS_EN: &[&str] = &[
    "Photo",
    "3 photos",
    "Emoticon",
    "Video",
    "Voice Message",
    "File: report.pdf",
    "This message was deleted.",
];

/// Days since 2000-01-01 to a civil date.
fn civil(days: i64) -> (u16, u8, u8) {
    let z = days + 730_425; // 2000-03-01 based shift: days from 0000-03-01
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    (y as u16, m as u8, d as u8)
}

fn days_from_civil(y: u16, m: u8, d: u8) -> i64 {
    let y = y as i64 - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 730_425
}

/// Minutes since 2000-01-01 00:00 to [`At`].
fn at_of(t: i64) -> At {
    let (y, m, d) = civil(t.div_euclid(1440));
    let mi = t.rem_euclid(1440);
    (y, m, d, (mi / 60) as u8, (mi % 60) as u8)
}

fn minutes_of(at: At) -> i64 {
    days_from_civil(at.0, at.1, at.2) * 1440 + at.3 as i64 * 60 + at.4 as i64
}

fn msg(at: At, sender: &str, text: String, kind: Kind) -> Msg {
    Msg {
        at,
        sec: None,
        timed: true,
        sender: sender.to_string(),
        kind,
        text,
        line_no: 0,
        last_line: 0,
        doubt: None,
    }
}

/// The saved-date text a real export of `format` would carry.
pub fn saved_text(format: Format, at: At) -> String {
    let (y, mo, d, h, mi) = at;
    let (ap, h12) = (
        if h >= 12 { "오후" } else { "오전" },
        if h % 12 == 0 { 12 } else { h % 12 },
    );
    let en = if h >= 12 { "PM" } else { "AM" };
    let mon = crate::pattern::MONTHS[mo as usize - 1];
    match format {
        Format::AndroidKo => format!("{y}년 {mo}월 {d}일 {ap} {h12}:{mi:02}"),
        Format::IosKo => format!("{y}. {mo}. {d}. {ap} {h12}:{mi:02}"),
        Format::MobileKoDash => format!("{y}-{mo:02}-{d:02} {ap} {h12}:{mi:02}"),
        Format::AndroidEn => format!("{mon} {d}, {y}, {h12}:{mi:02} {en}"),
        Format::IosEn => format!("{} {d}, {y} at {h12}:{mi:02} {en}", &mon[..3]),
        _ => format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:00"),
    }
}

/// Generate a chat.
pub fn synth(o: &Options) -> Synth {
    let mut r = Rng::new(o.seed);
    let f = o.format;
    let en = f.english();
    // people and room
    let k = 2 + r.below(6) as usize;
    let mut pool: Vec<&str> = NAMES.to_vec();
    let mut people = Vec::new();
    for _ in 0..k {
        let i = r.below(pool.len() as u64) as usize;
        people.push(pool.swap_remove(i));
    }
    let room = if k == 2 {
        people[1].to_string()
    } else {
        r.pick(ROOMS).to_string()
    };
    // start: sometimes just before a new year
    let year = 2019 + r.below(6) as u16;
    let start = if r.chance(300) {
        days_from_civil(year, 12, 24 + r.below(7) as u8)
    } else {
        days_from_civil(year, 1 + r.below(12) as u8, 1 + r.below(28) as u8)
    };
    let mut t = start * 1440 + 8 * 60 + r.below(120) as i64;
    let mut msgs: Vec<Msg> = Vec::with_capacity(o.messages);
    for i in 0..o.messages {
        // time moves forward only
        match r.below(1000) {
            0..=399 => {}
            400..=799 => t += 1 + r.below(5) as i64,
            800..=949 => t += 6 + r.below(115) as i64,
            950..=969 => t = (t.div_euclid(1440) + 1) * 1440, // exactly midnight
            970..=984 => {
                let noon = t.div_euclid(1440) * 1440 + 720; // exactly noon
                t = if t < noon { noon } else { noon + 1440 };
            }
            _ => t = (t.div_euclid(1440) + 1 + r.below(3) as i64) * 1440 + r.below(1440) as i64,
        }
        let at = at_of(t);
        let sender = *r.pick(&people);
        let roll = r.below(1000);
        let m = if i > 0 && roll < 30 {
            // system line
            let a = *r.pick(&people);
            let b = *people.iter().find(|p| **p != a).expect("two people");
            let text = if en {
                if r.chance(500) {
                    format!("{a} joined this chatroom.")
                } else {
                    format!("{a} left this chatroom.")
                }
            } else {
                match r.below(4) {
                    0 => format!("{a}님이 들어왔습니다."),
                    1 => format!("{a}님이 나갔습니다."),
                    2 => format!("{a}님이 {b}님을 초대했습니다."),
                    _ => "채팅방 관리자가 메시지를 가렸습니다.".to_string(),
                }
            };
            let mut m = msg(at, "", text, Kind::System);
            if !f.dated_lines() || f == Format::Csv {
                // PC lines and CSV rows without a date take the time before.
                let prev = msgs.last().expect("i > 0");
                m.at = prev.at;
                m.sec = prev.sec;
                m.timed = false;
            }
            m
        } else if roll < 120 {
            let p = if en { PLACEHOLDERS_EN } else { PLACEHOLDERS_KO };
            let text = r.pick(p).to_string();
            let kind = crate::kind::classify(&text);
            msg(at, sender, text, kind)
        } else {
            let mut text = r.pick(FIRST_LINES).to_string();
            if r.chance(120) {
                for _ in 0..1 + r.below(3) {
                    text.push('\n');
                    if r.chance(100) {
                        text.push('\n'); // a blank line inside the message
                    }
                    text.push_str(r.pick(SAFE_LINES));
                }
            }
            let kind = crate::kind::classify(&text);
            msg(at, sender, text, kind)
        };
        msgs.push(m);
        if f == Format::Csv {
            let n = msgs.len();
            let prev = if n >= 2 && msgs[n - 2].at == msgs[n - 1].at {
                msgs[n - 2].sec.unwrap_or(0)
            } else {
                0
            };
            let last = msgs.last_mut().expect("pushed");
            if last.timed {
                // seconds never go back within a minute
                last.sec = Some(prev + r.below(60 - prev as u64) as u8);
            } else if r.chance(300) && last.kind == Kind::System {
                // a deleted-message row without date and user
                last.text = if en {
                    "The message has been deleted.".to_string()
                } else {
                    "삭제된 메시지입니다.".to_string()
                };
                last.kind = Kind::Deleted;
            }
        }
    }
    let saved_at = at_of(t + 1440 + 7);
    let saved = saved_text(f, saved_at);
    let mut s = Synth {
        format: f,
        room,
        saved,
        msgs,
        fakes: Vec::new(),
    };
    if o.paste != Paste::None && f != Format::Csv {
        paste(&mut s, o, &people, &mut r);
    }
    s
}

fn paste(s: &mut Synth, o: &Options, people: &[&str], r: &mut Rng) {
    let f = o.format;
    let en = f.english();
    for i in 2..s.msgs.len() {
        if s.msgs[i].kind == Kind::System || !r.chance(o.rate_permille) {
            continue;
        }
        let container = minutes_of(s.msgs[i].at);
        let mut lines: Vec<String> = Vec::new();
        let mut fake_idx: Vec<usize> = Vec::new();
        match o.paste {
            Paste::None => return,
            Paste::Quote => {
                lines.push("아래 봐".to_string());
                let at = at_of(container - r.below(7 * 1440 + 1) as i64);
                fake_idx.push(lines.len());
                lines.push(render_line(
                    f,
                    &msg(at, r.pick(people), "전달된 말".to_string(), Kind::Text),
                ));
            }
            Paste::Block => {
                lines.push("이거 봐".to_string());
                let n = 2 + r.below(5) as i64;
                let mut t = container - r.below(30 * 1440 + 1) as i64;
                let names: &[&str] = if r.chance(500) { STRANGERS } else { people };
                match r.below(10) {
                    0 | 1 => {
                        let other = if en {
                            "KakaoTalk Chats with 다른 방".to_string()
                        } else {
                            "다른 방 님과 카카오톡 대화".to_string()
                        };
                        lines.push(other);
                        let sv = saved_text(f, at_of(container));
                        lines.push(if en {
                            format!("Date Saved : {sv}")
                        } else {
                            format!("저장한 날짜 : {sv}")
                        });
                        let a = at_of(t);
                        lines.push(render_day(f, (a.0, a.1, a.2)));
                    }
                    2..=5 => {
                        let a = at_of(t);
                        lines.push(render_day(f, (a.0, a.1, a.2)));
                    }
                    _ => {}
                }
                for k in 0..n {
                    let at = at_of(t);
                    fake_idx.push(lines.len());
                    let text = format!("전달된 말 {}", k + 1);
                    lines.push(render_line(f, &msg(at, r.pick(names), text, Kind::Text)));
                    t = (t + r.below(20) as i64).min(container);
                }
            }
            Paste::SameMinute => {
                let prev = &s.msgs[i - 1];
                if prev.kind != Kind::Text || prev.text.contains('\n') {
                    continue;
                }
                let quoted = render_line(f, prev);
                lines.push("방금 말한 거".to_string());
                fake_idx.push(lines.len());
                lines.push(quoted);
            }
        }
        let m = &mut s.msgs[i];
        m.text = lines.join("\n");
        m.kind = Kind::Text;
        for k in fake_idx {
            s.fakes.push((i, k));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar() {
        for d in [-1000i64, 0, 59, 60, 365, 7000, 9131] {
            let (y, m, dd) = civil(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(civil(0), (2000, 1, 1));
        assert_eq!(civil(59), (2000, 2, 29));
        assert_eq!(at_of(1439), (2000, 1, 1, 23, 59));
    }
}
