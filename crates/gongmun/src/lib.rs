//! 공문서 표기 점검·자동 수정 (Korean public-document notation checker).
//!
//! `gongmun` finds the notation slips that the Korean government's document
//! manual (「행정업무운영 편람」, 행정안전부) and the education offices' guides
//! ask writers to fix by hand, and proposes the corrected text:
//!
//! - dates `2026.12.9` → `2026. 12. 9.`, wrong weekdays `2026. 12. 9.(목)` → `(수)`;
//! - times `오후 3시 20분` → `15:20`, `6:00 PM` → `18:00`, `9:5` → `09:05`;
//! - amounts `113,560원` → `금113,560원(금일십일만삼천오백육십원)`, and a Korean
//!   reading that disagrees with the digits;
//! - item symbols `1.` `가.` `1)` `가)` `(1)` `(가)` `①` `㉮`: skipped levels, broken
//!   sequences, the space after the symbol;
//! - the `끝.` mark (two spaces, missing, repeated), `붙임` (two spaces, numbering
//!   of one or several attachments, `1부.`);
//! - colons, commas, brackets (no space before, `[ ]` outside nested parentheses,
//!   particles after a bracket chosen by the word before it);
//! - spelling, spacing, loanword and plain-word lists, honorifics.
//!
//! Every [`Finding`] names its rule, says why in plain Korean, carries a fix when
//! the fix is mechanical, and cites the page of the manual it comes from.
//!
//! ```
//! use gongmun::{check, fix_all, amount_hangul, Options};
//! let text = "회의: 2026.12.9(목) 오후 3시, 참가비 113,560원";
//! let found = check(text, &Options { require_end: false, ..Options::default() });
//! assert!(found.iter().any(|f| f.rule_id == "date-weekday"));
//! assert_eq!(
//!     fix_all(text, &[]),
//!     "회의: 2026. 12. 9.(수) 15:00, 참가비 금113,560원(금일십일만삼천오백육십원)  끝."
//! );
//! assert_eq!(amount_hangul(113_560), "일십일만삼천오백육십");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod amount;
mod date;
mod ending;
mod items;
mod punct;
mod text;
mod time;
mod words;

pub use amount::{amount_hangul, amount_text, parse_hangul_amount};
pub use date::weekday;
pub use items::{Marker, marker_text, parse_marker};
pub use text::commas;
pub use words::word_list;

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

/// How sure the rule is that the text is wrong.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    /// The manual states the rule and the text breaks it.
    Error,
    /// A recommendation or a guess from context; read before fixing.
    Advice,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Advice => "advice",
        }
    }
}

/// One problem found in the text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Finding {
    /// Byte range in the checked text (UTF-8, on character boundaries).
    pub span: Range<usize>,
    /// Stable rule id, see [`RULES`].
    pub rule_id: &'static str,
    pub level: Level,
    /// Why, in plain Korean.
    pub message: String,
    /// Replacement for `span`, when the fix is mechanical.
    pub fix: Option<String>,
    /// Where the rule comes from (document and page).
    pub source: &'static str,
}

/// Settings.
#[derive(Clone, Debug)]
pub struct Options {
    /// Accept a colon spaced on both sides (`장소 : 본관`). The 2025 manual
    /// marks it wrong (44쪽); the 경기도교육청 guide allows it (12쪽).
    pub colon_both_sides: bool,
    /// 민원 문서: honorifics are allowed (경기도교육청 안내 18쪽).
    pub petition: bool,
    /// The text is a whole document body: report a missing `끝.` mark.
    pub require_end: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            colon_both_sides: false,
            petition: false,
            require_end: true,
        }
    }
}

/// The edition of the manual the rules and page numbers refer to.
pub const EDITION: &str = "2025 행정업무운영 편람(행정안전부, 2025. 12. 17.)";
/// The second source.
pub const GUIDE: &str = "경기도교육청 「공문서로 소통하기」(2024. 10., 2020 편람 기준)";

/// A rule: id, short Korean title, level and source.
#[derive(Clone, Copy, Debug)]
pub struct Rule {
    pub id: &'static str,
    pub title: &'static str,
    pub level: Level,
    pub source: &'static str,
}

pub(crate) mod src {
    pub const DATE: &str = "규정 제7조제5항; 2025 편람 49쪽 2), 44쪽 9); 경기도교육청 안내 5쪽";
    pub const WEEKDAY: &str = "달력 계산; 날짜 표기 2025 편람 49쪽, 경기도교육청 안내 5쪽";
    pub const TIME: &str = "규정 제7조제5항; 2025 편람 49쪽 3); 경기도교육청 안내 6쪽";
    pub const RANGE: &str = "2025 편람 44쪽 8) 물결표; 경기도교육청 안내 5·6쪽";
    pub const AMOUNT: &str = "시행규칙 제2조제2항; 2025 편람 49쪽 4); 경기도교육청 안내 7쪽";
    pub const THOUSAND: &str = "2025 편람 37쪽 (‘천 원’ 단위 대신 만 단위)";
    pub const ITEM: &str = "시행규칙 제2조제1항; 2025 편람 51~53쪽; 경기도교육청 안내 8쪽";
    pub const ITEM_SPACE: &str = "2025 편람 53쪽 라) 항목기호와 내용 사이 1타";
    pub const END: &str = "시행규칙 제4조제5항; 2025 편람 61쪽; 경기도교육청 안내 11쪽";
    pub const ATTACH: &str = "시행규칙 제4조제4항; 2025 편람 59~60쪽; 경기도교육청 안내 10쪽";
    pub const COLON: &str = "2025 편람 44쪽 8); 경기도교육청 안내 12쪽";
    pub const COMMA: &str = "경기도교육청 안내 13쪽";
    pub const DEUNG: &str = "경기도교육청 안내 13쪽";
    pub const PAREN: &str = "경기도교육청 안내 14쪽";
    pub const PAREN_JOSA: &str = "2025 편람 42쪽 (괄호 뒤 조사); 경기도교육청 안내 14쪽";
    pub const DUEUM: &str = "2025 편람 41쪽 (두음 법칙: 연도, 연간, 남녀)";
    pub const YUL: &str = "한글 맞춤법 제11항 붙임 1; 2025 편람 41쪽 (백분율, 자부담률, 집행률)";
    pub const SPACING: &str = "2025 편람 43~44쪽; 경기도교육청 안내 16쪽";
    pub const HONORIFIC: &str = "경기도교육청 안내 18쪽 (극존칭 지양, 민원 서류 예외)";
    pub const FOREIGN: &str = "규정 제7조제1항; 2025 편람 36·38쪽; 경기도교육청 안내 4쪽";
}

/// Every rule, in report order.
pub static RULES: &[Rule] = &[
    Rule {
        id: "date",
        title: "날짜 표기",
        level: Level::Error,
        source: src::DATE,
    },
    Rule {
        id: "date-weekday",
        title: "요일",
        level: Level::Error,
        source: src::WEEKDAY,
    },
    Rule {
        id: "time",
        title: "시각 표기",
        level: Level::Error,
        source: src::TIME,
    },
    Rule {
        id: "range",
        title: "기간·시간 물결표",
        level: Level::Error,
        source: src::RANGE,
    },
    Rule {
        id: "amount",
        title: "금액 표기",
        level: Level::Error,
        source: src::AMOUNT,
    },
    Rule {
        id: "amount-mismatch",
        title: "금액 한글 불일치",
        level: Level::Error,
        source: src::AMOUNT,
    },
    Rule {
        id: "amount-thousand",
        title: "천 원 단위",
        level: Level::Advice,
        source: src::THOUSAND,
    },
    Rule {
        id: "item-space",
        title: "항목 기호 뒤 띄어쓰기",
        level: Level::Error,
        source: src::ITEM_SPACE,
    },
    Rule {
        id: "item-order",
        title: "항목 기호 단계",
        level: Level::Error,
        source: src::ITEM,
    },
    Rule {
        id: "item-seq",
        title: "항목 번호 순서",
        level: Level::Error,
        source: src::ITEM,
    },
    Rule {
        id: "end",
        title: "끝 표시 형식",
        level: Level::Error,
        source: src::END,
    },
    Rule {
        id: "end-missing",
        title: "끝 표시 없음",
        level: Level::Error,
        source: src::END,
    },
    Rule {
        id: "end-extra",
        title: "끝 표시 위치·중복",
        level: Level::Error,
        source: src::END,
    },
    Rule {
        id: "attach",
        title: "붙임 표시 형식",
        level: Level::Error,
        source: src::ATTACH,
    },
    Rule {
        id: "attach-number",
        title: "붙임 번호",
        level: Level::Error,
        source: src::ATTACH,
    },
    Rule {
        id: "colon",
        title: "쌍점 띄어쓰기",
        level: Level::Error,
        source: src::COLON,
    },
    Rule {
        id: "comma",
        title: "쉼표 띄어쓰기",
        level: Level::Error,
        source: src::COMMA,
    },
    Rule {
        id: "deung",
        title: "‘등’ 사용",
        level: Level::Advice,
        source: src::DEUNG,
    },
    Rule {
        id: "paren-space",
        title: "괄호 붙여 쓰기",
        level: Level::Error,
        source: src::PAREN,
    },
    Rule {
        id: "paren-nested",
        title: "괄호 안의 괄호",
        level: Level::Error,
        source: src::PAREN,
    },
    Rule {
        id: "paren-josa",
        title: "괄호 뒤 조사",
        level: Level::Error,
        source: src::PAREN_JOSA,
    },
    Rule {
        id: "spelling",
        title: "맞춤법·외래어 표기",
        level: Level::Error,
        source: src::DUEUM,
    },
    Rule {
        id: "spacing",
        title: "띄어쓰기",
        level: Level::Error,
        source: src::SPACING,
    },
    Rule {
        id: "purify",
        title: "쉬운 우리말(다듬은 말)",
        level: Level::Advice,
        source: src::FOREIGN,
    },
    Rule {
        id: "foreign",
        title: "외국 글자는 괄호 안에",
        level: Level::Advice,
        source: src::FOREIGN,
    },
    Rule {
        id: "honorific",
        title: "극존칭",
        level: Level::Error,
        source: src::HONORIFIC,
    },
];

/// The rule with this id.
pub fn rule(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.id == id)
}

fn rule_rank(id: &str) -> usize {
    RULES.iter().position(|r| r.id == id).unwrap_or(RULES.len())
}

/// Shared state for one check.
pub(crate) struct Ctx<'a> {
    pub t: &'a str,
    pub opts: &'a Options,
    pub lines: Vec<text::Line>,
    pub out: Vec<Finding>,
}

impl Ctx<'_> {
    pub fn push(
        &mut self,
        span: Range<usize>,
        rule_id: &'static str,
        message: String,
        fix: Option<String>,
    ) {
        let r = rule(rule_id).expect("rule id registered");
        self.push_src(span, rule_id, r.level, message, fix, r.source);
    }
    pub fn push_src(
        &mut self,
        span: Range<usize>,
        rule_id: &'static str,
        level: Level,
        message: String,
        fix: Option<String>,
        source: &'static str,
    ) {
        debug_assert!(span.start <= span.end && span.end <= self.t.len());
        debug_assert!(self.t.is_char_boundary(span.start) && self.t.is_char_boundary(span.end));
        if let Some(f) = &fix {
            if *f == self.t[span.clone()] {
                return;
            }
        }
        self.out.push(Finding {
            span,
            rule_id,
            level,
            message,
            fix,
            source,
        });
    }
}

/// Finds every notation problem in `text`. Findings come sorted by position.
pub fn check(text: &str, opts: &Options) -> Vec<Finding> {
    let mut cx = Ctx {
        t: text,
        opts,
        lines: text::lines(text),
        out: Vec::new(),
    };
    date::scan(&mut cx);
    time::scan(&mut cx);
    amount::scan(&mut cx);
    let blocks = ending::attach_blocks(&cx);
    items::scan(&mut cx, &blocks);
    ending::scan(&mut cx, &blocks);
    punct::scan(&mut cx);
    words::scan(&mut cx);
    let mut out = cx.out;
    out.sort_by(|a, b| {
        (a.span.start, a.span.end, rule_rank(a.rule_id)).cmp(&(
            b.span.start,
            b.span.end,
            rule_rank(b.rule_id),
        ))
    });
    out.dedup_by(|a, b| a.span == b.span && a.rule_id == b.rule_id);
    out
}

/// Applies the fixes of `findings` (already filtered) once. Overlapping fixes
/// after the first are left for the next pass.
pub fn apply(text: &str, findings: &[Finding]) -> String {
    let mut fs: Vec<&Finding> = findings.iter().filter(|f| f.fix.is_some()).collect();
    fs.sort_by_key(|f| (f.span.start, f.span.end));
    let mut out = String::with_capacity(text.len() + 64);
    let mut cursor = 0usize;
    let mut last_insert: Option<usize> = None;
    for f in fs {
        let (s, e) = (f.span.start, f.span.end);
        if s < cursor {
            continue;
        }
        if s == e && last_insert == Some(s) {
            continue;
        }
        out.push_str(&text[cursor..s]);
        out.push_str(f.fix.as_deref().unwrap_or(""));
        cursor = e;
        if s == e {
            last_insert = Some(s);
        }
    }
    out.push_str(&text[cursor..]);
    out
}

/// Fixes every finding of the given rules (all rules when `rule_ids` is empty)
/// with the default [`Options`], until nothing fixable is left.
pub fn fix_all(text: &str, rule_ids: &[&str]) -> String {
    fix_all_with(text, rule_ids, &Options::default())
}

/// [`fix_all`] with options.
pub fn fix_all_with(text: &str, rule_ids: &[&str], opts: &Options) -> String {
    let mut cur = String::from(text);
    for _ in 0..12 {
        let found: Vec<Finding> = check(&cur, opts)
            .into_iter()
            .filter(|f| f.fix.is_some() && (rule_ids.is_empty() || rule_ids.contains(&f.rule_id)))
            .collect();
        if found.is_empty() {
            break;
        }
        let next = apply(&cur, &found);
        if next == cur {
            break;
        }
        cur = next;
    }
    cur
}

/// UTF-16 offset of byte `i` (for JavaScript callers).
pub fn utf16_offset(text: &str, i: usize) -> usize {
    text[..i].chars().map(char::len_utf16).sum()
}

fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = core::fmt::Write::write_fmt(out, format_args!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Findings as a JSON array: byte span, UTF-16 span, rule, level, title,
/// message, fix (or null), source and the text the span covers.
pub fn findings_json(text: &str, findings: &[Finding]) -> String {
    use core::fmt::Write;
    let mut o = String::from("[");
    // UTF-16 offsets counted on from the previous finding: linear in the text
    // for sorted findings (as `check` returns them), not findings × text.
    let (mut at_byte, mut at_u16) = (0usize, 0usize);
    for (k, f) in findings.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        if f.span.start < at_byte {
            (at_byte, at_u16) = (0, 0);
        }
        at_u16 += utf16_offset(&text[at_byte..], f.span.start - at_byte);
        at_byte = f.span.start;
        let u0 = at_u16;
        let u1 = u0
            + text[f.span.clone()]
                .chars()
                .map(char::len_utf16)
                .sum::<usize>();
        let _ = write!(
            o,
            "{{\"start\":{},\"end\":{},\"u16_start\":{},\"u16_end\":{},\"rule\":",
            f.span.start, f.span.end, u0, u1
        );
        json_str(&mut o, f.rule_id);
        o.push_str(",\"level\":");
        json_str(&mut o, f.level.as_str());
        o.push_str(",\"title\":");
        json_str(&mut o, rule(f.rule_id).map_or("", |r| r.title));
        o.push_str(",\"text\":");
        json_str(&mut o, &text[f.span.clone()]);
        o.push_str(",\"message\":");
        json_str(&mut o, &f.message);
        o.push_str(",\"fix\":");
        match &f.fix {
            Some(x) => json_str(&mut o, x),
            None => o.push_str("null"),
        }
        o.push_str(",\"source\":");
        json_str(&mut o, f.source);
        o.push('}');
    }
    o.push(']');
    o
}

/// The rule table as JSON (id, title, level, source), for user interfaces.
pub fn rules_json() -> String {
    let mut o = String::from("[");
    for (k, r) in RULES.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str("{\"id\":");
        json_str(&mut o, r.id);
        o.push_str(",\"title\":");
        json_str(&mut o, r.title);
        o.push_str(",\"level\":");
        json_str(&mut o, r.level.as_str());
        o.push_str(",\"source\":");
        json_str(&mut o, r.source);
        o.push('}');
    }
    o.push(']');
    o
}
