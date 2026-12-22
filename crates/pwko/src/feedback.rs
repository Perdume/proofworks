//! What to tell the person, in Korean: zxcvbn's warning and suggestions for
//! the longest match (`feedback.py`, translated, plus the Korean patterns),
//! one finding per pattern of the cheapest cover, and crack times in words.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::math::round_half_even;
use crate::{Dict, LIMIT, Match, Pattern, Report, Typed};

/// How much a finding matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Worth knowing.
    Low,
    /// Makes the password weaker than it looks.
    Medium,
    /// Makes the password easy to guess, or puts personal data in it.
    High,
}

impl Severity {
    /// `low`, `medium` or `high`.
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
        }
    }
}

/// One thing that makes the password easier to guess.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// `pwko/<kebab-name>`: `weak`, `word`, `name`, `korean-word`,
    /// `korean-keyboard`, `keyboard`, `repeat`, `sequence`, `year`, `date`,
    /// `birthday`, `phone`, `rrn`, `truncated`.
    pub rule: &'static str,
    /// How much it matters.
    pub severity: Severity,
    /// What it is, in Korean.
    pub message: String,
    /// Characters `start..end` of the password it is about (none for `weak`
    /// and `truncated`).
    pub span: Option<(usize, usize)>,
    /// Those characters.
    pub token: String,
}

/// Every rule pwko reports: (rule, severity, meaning). `pwko rules` prints it.
pub const RULES: [(&str, &str, &str); 14] = [
    ("pwko/weak", "high|medium", "the score is below the minimum asked for (--min-score, default 3)"),
    (
        "pwko/word",
        "by score",
        "a common English word (English Wikipedia list) or a word people pick as a password (password, admin, iloveyou)",
    ),
    (
        "pwko/name",
        "by score",
        "a person's name: Korean in Hangul, romanized or typed in English mode, or a US census name",
    ),
    ("pwko/korean-word", "by score", "a common Korean word, in Hangul or romanized"),
    (
        "pwko/korean-keyboard",
        "by score",
        "Hangul typed in English mode (dkssud = 안녕) or English typed in Hangul mode",
    ),
    ("pwko/keyboard", "by score", "keys next to each other (qwerty, 1q2w3e4r, qwer1234, ㅂㅈㄷㄱ)"),
    ("pwko/repeat", "by score", "the same characters again (aaa, abcabc)"),
    ("pwko/sequence", "by score", "characters in order (abcd, 9876, 가나다라, 일이삼사)"),
    ("pwko/year", "by score", "a recent year"),
    ("pwko/date", "by score", "a date"),
    ("pwko/birthday", "by score", "a Korean-order birthday: YYMMDD, YYYYMMDD, MMDD, 95년3월15일"),
    ("pwko/phone", "high", "a Korean phone number, whole or in part"),
    ("pwko/rrn", "high", "a resident registration number (주민등록번호)"),
    ("pwko/truncated", "low", "only the first 100 characters were scored"),
];

/// zxcvbn's `display_time`, in Korean: `1초 미만`, `3분`, `2시간`, `5일`,
/// `4개월`, `12년`, `100년 이상`.
pub fn crack_time_text(seconds: f64) -> String {
    let minute = 60.0;
    let hour = minute * 60.0;
    let day = hour * 24.0;
    let month = day * 31.0;
    let year = month * 12.0;
    let century = year * 100.0;
    let (base, unit) = if seconds < 1.0 {
        return "1초 미만".into();
    } else if seconds < minute {
        (seconds, "초")
    } else if seconds < hour {
        (seconds / minute, "분")
    } else if seconds < day {
        (seconds / hour, "시간")
    } else if seconds < month {
        (seconds / day, "일")
    } else if seconds < year {
        (seconds / month, "개월")
    } else if seconds < century {
        (seconds / year, "년")
    } else {
        return "100년 이상".into();
    };
    format!("{}{unit}", round_half_even(base) as u64)
}

/// True when the last letter of `word` ends in a consonant sound (받침), for
/// 을/를 and 이에요/예요: Hangul by its final, anything else by its name: ㅋ
/// 키읔, 3 삼, r 알. That is how keys are read out, not how an English word
/// is, so the messages hang no particle on one.
fn has_final(word: &str) -> bool {
    match word.chars().last() {
        Some(c @ '가'..='힣') => (c as u32 - 0xAC00) % 28 != 0,
        Some('ㄱ'..='ㅎ') => true,
        Some(c) => matches!(c.to_ascii_lowercase(), '0' | '1' | '3' | '6' | '7' | '8' | 'l' | 'm' | 'n' | 'r'),
        None => false,
    }
}

fn eul(word: &str) -> &'static str {
    if has_final(word) { "을" } else { "를" }
}

fn ieyo(word: &str) -> &'static str {
    if has_final(word) { "이에요" } else { "예요" }
}

fn quoted(s: &str) -> String {
    format!("'{s}'")
}

fn l33t_text(m: &Match) -> String {
    let subs: Vec<String> = m.l33t.iter().map(|(k, v)| format!("{v}→{k}")).collect();
    subs.join(", ")
}

/// (rule, message) of one match of the cover.
fn describe(m: &Match) -> (&'static str, String) {
    let w = &m.word;
    match (m.pattern, m.typed) {
        (Pattern::Dictionary, Typed::HangulOnQwerty) => {
            ("pwko/korean-keyboard", format!("한글 {}{} 영문 자판으로 친 것이에요", quoted(w), eul(w)))
        }
        (Pattern::Dictionary, Typed::QwertyInHangul) => {
            ("pwko/korean-keyboard", format!("영문 단어를 한글 자판으로 친 것이에요: {}", quoted(w)))
        }
        (Pattern::Dictionary, _) => {
            let mut extra = String::new();
            if m.reversed {
                extra += ", 거꾸로 씀";
            }
            if !m.l33t.is_empty() {
                extra += &format!(", {} 바꿔 씀", l33t_text(m));
            }
            let extra = if extra.is_empty() { extra } else { format!(" ({})", &extra[2..]) };
            match m.dict {
                Some(Dict::KoreanWords) => {
                    ("pwko/korean-word", format!("흔한 한국어 낱말 {}{}{extra}", quoted(w), ieyo(w)))
                }
                Some(Dict::KoreanRomanized) => {
                    let h = crate::dict::korean_word(m.rank).unwrap_or(w);
                    ("pwko/korean-word", format!("한국어 낱말 {}{} 로마자로 쓴 것이에요{extra}", quoted(h), eul(h)))
                }
                Some(d) if d.is_names() => ("pwko/name", format!("흔한 영어 이름이에요: {}{extra}", quoted(w))),
                Some(Dict::PasswordWords) => {
                    ("pwko/word", format!("비밀번호로 흔히 쓰는 말이에요: {}{extra}", quoted(w)))
                }
                _ => ("pwko/word", format!("흔한 영어 단어예요: {}{extra}", quoted(w))),
            }
        }
        (Pattern::Name, Typed::HangulOnQwerty) => {
            ("pwko/name", format!("한글 이름 {}{} 영문 자판으로 친 것이에요", quoted(w), eul(w)))
        }
        (Pattern::Name, _) if m.token.is_ascii() => {
            ("pwko/name", format!("한국 이름 {}{} 로마자로 쓴 것이에요", quoted(w), eul(w)))
        }
        (Pattern::Name, _) => ("pwko/name", format!("한국 이름 {}{}", quoted(w), ieyo(w))),
        (Pattern::Spatial, Typed::QwertyInHangul) => {
            ("pwko/korean-keyboard", format!("자판 무늬 {}{} 한글 자판으로 친 것이에요", quoted(w), eul(w)))
        }
        (Pattern::Spatial, _) if m.turns == 1 => ("pwko/keyboard", "자판에서 한 줄로 이어진 글쇠예요".into()),
        (Pattern::Spatial, _) => ("pwko/keyboard", "자판에서 이웃한 글쇠를 이어 쳤어요".into()),
        (Pattern::Walk, Typed::QwertyInHangul) => {
            ("pwko/korean-keyboard", format!("자판 따라 치기 {}{} 한글 자판으로 친 것이에요", quoted(w), eul(w)))
        }
        (Pattern::Walk, _) if m.kind == "columns" => {
            ("pwko/keyboard", "자판을 세로줄로 따라 쳤어요 (1q2w3e4r처럼)".into())
        }
        (Pattern::Walk, _) => ("pwko/keyboard", "자판 줄을 같은 자리에서 이어 쳤어요 (qwer1234처럼)".into()),
        (Pattern::Repeat, _) => {
            let count = m.repeat_count;
            ("pwko/repeat", format!("{}{} {}번 되풀이했어요", quoted(&m.base_token), eul(&m.base_token), count as u64))
        }
        (Pattern::Sequence, _) => ("pwko/sequence", "차례로 이어지는 문자예요".into()),
        (Pattern::HangulSequence, Typed::HangulOnQwerty) => {
            ("pwko/korean-keyboard", format!("차례로 이어지는 한글 {}{} 영문 자판으로 친 것이에요", quoted(w), eul(w)))
        }
        (Pattern::HangulSequence, _) => ("pwko/sequence", "차례로 이어지는 한글이에요 (가나다라, 일이삼사처럼)".into()),
        (Pattern::Regex, _) => ("pwko/year", "최근 연도예요".into()),
        (Pattern::Date, _) => ("pwko/date", "날짜예요".into()),
        (Pattern::Birthday, _) => (
            "pwko/birthday",
            match m.kind {
                "yymmdd" => "생년월일(YYMMDD) 모양이에요".into(),
                "yyyymmdd" => "생년월일(YYYYMMDD) 모양이에요".into(),
                "mmdd" => "생일(월일) 모양이에요".into(),
                "hangul-year" => "태어난 해 모양이에요".into(),
                _ => "생일·기념일 같은 날짜예요".into(),
            },
        ),
        (Pattern::Phone, _) => ("pwko/phone", "전화번호예요: 주변 사람도 알고, 여러 곳에 저장돼 있어요".into()),
        (Pattern::Rrn, _) => ("pwko/rrn", "주민등록번호 모양이에요: 비밀번호에 넣으면 안 돼요".into()),
        (Pattern::Bruteforce, _) => ("", String::new()),
    }
}

pub(crate) fn findings(r: &Report, min_score: u8) -> Vec<Finding> {
    let mut out = Vec::new();
    if r.score < min_score {
        let fast = crack_time_text(r.crack_times.offline_slow);
        out.push(Finding {
            rule: "pwko/weak",
            severity: if r.score <= 1 { Severity::High } else { Severity::Medium },
            message: format!(
                "점수 {}/4로 기준 {min_score}에 못 미쳐요: 약 10^{:.1}번이면 맞혀요 (느린 해시를 쓴 서버가 털리면 {fast})",
                r.score, r.guesses_log10
            ),
            span: None,
            token: String::new(),
        });
    }
    let by_score = match r.score {
        0 | 1 => Severity::High,
        2 => Severity::Medium,
        _ => Severity::Low,
    };
    for m in &r.sequence {
        let (rule, message) = describe(m);
        if rule.is_empty() {
            continue;
        }
        let severity = if matches!(m.pattern, Pattern::Phone | Pattern::Rrn) { Severity::High } else { by_score };
        out.push(Finding { rule, severity, message, span: Some((m.i, m.j + 1)), token: m.token.clone() });
    }
    if r.analyzed < r.chars {
        out.push(Finding {
            rule: "pwko/truncated",
            severity: Severity::Low,
            message: format!("앞 {LIMIT}자만 셌어요 (전체 {}자): 뒤의 글자가 강도를 낮추지는 않아요", r.chars),
            span: None,
            token: String::new(),
        });
    }
    out
}

/// zxcvbn's `get_feedback`, in Korean.
pub(crate) fn feedback(score: u8, sequence: &[Match]) -> (String, Vec<String>) {
    if sequence.is_empty() {
        return (
            String::new(),
            vec![
                "낱말 몇 개를 이어 쓰세요. 흔한 문구는 피하세요.".into(),
                "기호·숫자·대문자가 꼭 있어야 하는 건 아니에요.".into(),
            ],
        );
    }
    if score > 2 {
        return (String::new(), Vec::new());
    }
    let mut longest = &sequence[0];
    for m in &sequence[1..] {
        if m.token.chars().count() > longest.token.chars().count() {
            longest = m;
        }
    }
    let extra = String::from("낱말 한두 개를 더 붙이세요. 흔하지 않은 낱말일수록 좋아요.");
    match match_feedback(longest, sequence.len() == 1) {
        Some((warning, mut suggestions)) => {
            suggestions.insert(0, extra);
            (warning, suggestions)
        }
        None => (String::new(), vec![extra]),
    }
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn match_feedback(m: &Match, sole: bool) -> Option<(String, Vec<String>)> {
    let w = &m.word;
    Some(match (m.pattern, m.typed) {
        (Pattern::Dictionary, _) => return Some(dictionary_feedback(m, sole)),
        (Pattern::Spatial | Pattern::Walk, Typed::QwertyInHangul) => {
            ("한글 자판으로 쳐도 자판 무늬는 금방 맞혀요.".into(), s(&["자판 모양을 따르지 않는 글자를 쓰세요."]))
        }
        (Pattern::Spatial, _) => (
            if m.turns == 1 {
                "자판에서 한 줄로 이어진 글쇠는 금방 맞혀요."
            } else {
                "짧은 자판 무늬는 금방 맞혀요."
            }
            .into(),
            s(&["더 길고 여러 번 꺾이는 자판 무늬를 쓰세요."]),
        ),
        (Pattern::Walk, _) => (
            "1q2w3e4r, qwer1234처럼 자판을 따라 친 무늬는 금방 맞혀요.".into(),
            s(&["자판 모양을 따르지 않는 글자를 쓰세요."]),
        ),
        (Pattern::Repeat, _) => (
            if m.base_token.chars().count() == 1 {
                "\"aaa\"처럼 같은 글자를 되풀이하면 금방 맞혀요."
            } else {
                "\"abcabcabc\"처럼 되풀이해도 \"abc\"보다 조금 어려울 뿐이에요."
            }
            .into(),
            s(&["낱말과 글자를 되풀이하지 마세요."]),
        ),
        (Pattern::Sequence, _) => {
            ("\"abc\"나 \"6543\"처럼 이어지는 문자는 금방 맞혀요.".into(), s(&["이어지는 문자는 피하세요."]))
        }
        (Pattern::HangulSequence, _) => {
            ("\"가나다라\"처럼 이어지는 한글은 금방 맞혀요.".into(), s(&["이어지는 문자는 피하세요."]))
        }
        (Pattern::Regex, _) => {
            ("최근 연도는 금방 맞혀요.".into(), s(&["최근 연도는 피하세요.", "나와 관련된 연도는 피하세요."]))
        }
        (Pattern::Date, _) => ("날짜는 대개 금방 맞혀요.".into(), s(&["나와 관련된 날짜와 연도는 피하세요."])),
        (Pattern::Birthday, _) => {
            ("생일이나 기념일은 금방 맞혀요.".into(), s(&["생일·기념일처럼 나와 관련된 날짜는 피하세요."]))
        }
        (Pattern::Phone, _) => {
            ("전화번호는 주변 사람도 알고 있어요.".into(), s(&["전화번호는 비밀번호에 넣지 마세요."]))
        }
        (Pattern::Rrn, _) => {
            ("주민등록번호는 비밀번호로 쓰면 안 돼요.".into(), s(&["주민등록번호는 비밀번호에 넣지 마세요."]))
        }
        (Pattern::Name, Typed::HangulOnQwerty) => (
            format!("한글 이름 {}{} 영문 자판으로 쳐도 금방 맞혀요.", quoted(w), eul(w)),
            s(&["나와 가족의 이름은 피하세요."]),
        ),
        (Pattern::Name, _) => ("한국 이름은 금방 맞혀요.".into(), s(&["나와 가족의 이름은 피하세요."])),
        (Pattern::Bruteforce, _) => return None,
    })
}

fn dictionary_feedback(m: &Match, sole: bool) -> (String, Vec<String>) {
    let w = &m.word;
    let warning: String = match (m.typed, m.dict) {
        (Typed::HangulOnQwerty, _) => {
            format!("한글 {}{} 영문 자판으로 친 것이에요. 한/영 전환만으로는 어려워지지 않아요.", quoted(w), eul(w))
        }
        (Typed::QwertyInHangul, _) => "영문 단어를 한글 자판으로 쳐도 어려워지지 않아요.".into(),
        (_, Some(Dict::PasswordWords)) if sole && m.l33t.is_empty() && !m.reversed => "아주 흔한 비밀번호예요.".into(),
        (_, Some(Dict::PasswordWords)) if m.guesses_log10 <= 4.0 => "흔히 쓰는 비밀번호와 비슷해요.".into(),
        (_, Some(Dict::EnglishWikipedia)) if sole => "단어 하나만으로는 금방 맞혀요.".into(),
        (_, Some(d)) if d.is_names() => if sole {
            "이름이나 성만으로는 금방 맞혀요."
        } else {
            "흔한 이름과 성은 금방 맞혀요."
        }
        .into(),
        (_, Some(d)) if d.is_korean() && sole => "한국어 낱말 하나만으로는 금방 맞혀요.".into(),
        _ => String::new(),
    };
    let mut sug = Vec::new();
    let cs: Vec<char> = m.token.chars().collect();
    let up = |c: &char| c.is_ascii_uppercase();
    let start_upper = cs.len() >= 2 && up(&cs[0]) && !cs[1..].iter().any(up);
    let all_upper = !cs.iter().any(char::is_ascii_lowercase) && m.token.to_lowercase() != m.token;
    // a capital that is the Shift of a typed jamo is no variation
    if m.typed == Typed::AsIs || m.uppercase_variations > 1.0 {
        if start_upper {
            sug.push("첫 글자만 대문자로 써도 별로 어려워지지 않아요.".into());
        } else if all_upper {
            sug.push("모두 대문자로 써도 모두 소문자와 거의 같아요.".into());
        }
    }
    if m.reversed && cs.len() >= 4 {
        sug.push("낱말을 거꾸로 써도 별로 어려워지지 않아요.".into());
    }
    if !m.l33t.is_empty() {
        sug.push("'a' 대신 '@'처럼 뻔하게 바꿔 써도 별로 어려워지지 않아요.".into());
    }
    (warning, sug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(crack_time_text(0.5), "1초 미만");
        assert_eq!(crack_time_text(2.5), "2초");
        assert_eq!(crack_time_text(3.5), "4초");
        assert_eq!(crack_time_text(90.0), "2분");
        assert_eq!(crack_time_text(7200.0), "2시간");
        assert_eq!(crack_time_text(86400.0 * 3.0), "3일");
        assert_eq!(crack_time_text(86400.0 * 31.0 * 2.0), "2개월");
        assert_eq!(crack_time_text(86400.0 * 31.0 * 12.0 * 5.0), "5년");
        assert_eq!(crack_time_text(1e20), "100년 이상");
        assert_eq!(crate::math::floor(2.7), 2.0);
    }

    #[test]
    fn particles() {
        assert_eq!(eul("사랑해"), "를");
        assert_eq!(eul("안녕"), "을");
        assert_eq!(eul("1004"), "를");
        assert_eq!(eul("2580"), "을");
        for c in 'ㄱ'..='ㅎ' {
            assert_eq!(eul(&String::from(c)), "을", "{c}");
        }
        for c in 'ㅏ'..='ㅣ' {
            assert_eq!(eul(&String::from(c)), "를", "{c}");
        }
        for c in 'a'..='z' {
            assert_eq!(eul(&String::from(c)), if "lmnr".contains(c) { "을" } else { "를" }, "{c}");
        }
    }
}
