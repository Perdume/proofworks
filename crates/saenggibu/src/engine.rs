//! The engines this product uses, behind one module so that swapping a
//! stand-in for the merged crate changes only this file.
//!
//! - NEIS bytes and 기재 금지 사항: `neiscount` (brief R2-07);
//! - `.xlsx` cells as Excel shows them: `xlsxread` (brief R2-01).
//!
//! What the page needs beyond the engine also lives here: which areas teachers
//! write sentences in (and their short names), area names that make sense on
//! their own, and owned findings.

use std::ops::Range;

pub use neiscount::{Boundary, ByteRules, Count, Level, Limit, RuleSet, Trim, count, trim_to};
pub use xlsxread::{SheetState, Workbook};

/// The NEIS engine, for the page's 자세히 section.
pub const NEISCOUNT: &str = "neiscount";

/// A finding, owned (the engine's borrows its rule set).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Byte range in the text.
    pub span: Range<usize>,
    /// Rule id, e.g. `lang-test`.
    pub rule_id: String,
    /// Category id, e.g. `lang-test`.
    pub category: String,
    /// Category name, e.g. `공인어학시험`.
    pub label: String,
    /// Why, for teachers.
    pub message: String,
    /// Where the 기재요령 says so, e.g. `2026 기재요령 p.18 3.가`.
    pub source: String,
}

/// Findings in `text` written in `area` (the area's allowances apply, e.g.
/// 교내대회 in 수상명).
pub fn check_area(text: &str, rs: &RuleSet, area: &str) -> Vec<Found> {
    neiscount::check_area(text, rs, Some(area))
        .into_iter()
        .map(|f| Found {
            span: f.span,
            rule_id: f.rule_id.into(),
            category: f.category.into(),
            label: f.label.into(),
            message: f.message.into(),
            source: f.source.into(),
        })
        .collect()
}

/// Levels from 고등학교 down, the order the page lists them.
pub const LEVELS: [Level; 3] = [Level::High, Level::Middle, Level::Elementary];

/// (year, level) of every built-in rule set, newest year first (worked out
/// once: it reads every rules file).
pub fn rulesets() -> Vec<(u16, Level)> {
    static SETS: std::sync::OnceLock<Vec<(u16, Level)>> = std::sync::OnceLock::new();
    SETS.get_or_init(|| {
        let mut out = Vec::new();
        for (y, _) in neiscount::BUILTIN.iter().rev() {
            for l in LEVELS {
                if RuleSet::builtin(*y, l).is_ok() {
                    out.push((*y, l));
                }
            }
        }
        out
    })
    .clone()
}

/// The rule set for a year and level.
pub fn ruleset(year: u16, level: Level) -> Option<RuleSet> {
    RuleSet::builtin(year, level).ok()
}

/// The newest year with rules for a level.
pub fn latest_year(level: Level) -> Option<u16> {
    rulesets().into_iter().filter(|(_, l)| *l == level).map(|(y, _)| y).max()
}

/// Areas teachers write sentences in, in the order the page lists them, with
/// the short names teachers use. Other areas of the limits table (성명, 주소,
/// 전공, 참가인원) are not offered but still accepted by id.
pub const PROSE: &[(&str, &str)] = &[
    ("subject_note", "세특"),
    ("individual_note", "개인별 세특"),
    ("subject_achievement", "교과 성취"),
    ("behavior", "행특"),
    ("autonomous", "자율·자치"),
    ("club", "동아리"),
    ("career", "진로"),
    ("activities", "창체"),
    ("activities_1_4", "창체(1~4학년)"),
    ("activities_5_6", "창체(5~6학년)"),
    ("volunteer", "봉사"),
    ("daily_life", "일상생활"),
    ("free_career", "자유학기 진로탐색"),
    ("free_topic", "자유학기 주제선택"),
    ("free_arts", "자유학기 예술·체육"),
    ("free_club", "자유학기 동아리"),
    ("reading_common", "독서 공통"),
    ("reading_subject", "독서 과목별"),
    ("attendance_note", "출결"),
    ("personal_note", "인적·학적"),
    ("award_name", "수상명"),
    ("license", "자격증"),
    ("remarks", "전공·과정 비고"),
];

/// The short name of an area (its id when it has none).
pub fn short(area: &str) -> &str {
    PROSE.iter().find(|(a, _)| *a == area).map_or(area, |(_, s)| s)
}

/// The rule set's prose areas, in [`PROSE`] order.
pub fn prose_limits(rs: &RuleSet) -> Vec<&Limit> {
    PROSE.iter().filter_map(|(a, _)| rs.limit(a)).collect()
}

/// An area name that makes sense on its own: the group joins a bare name
/// (`출결상황 특기사항`, `독서활동상황 공통`); a name that says which activity
/// it is stands alone (`진로활동 특기사항`).
pub fn area_name(l: &Limit) -> String {
    if l.group.is_empty() || l.name.contains(&l.group) || l.name.contains("활동") || l.name.chars().count() > 8 {
        l.name.clone()
    } else {
        format!("{} {}", l.group, l.name)
    }
}

/// `2026 기재요령(고) p.208`: where an area's limit (and the byte rule under
/// the limits table) is written.
pub fn limit_source(rs: &RuleSet, l: &Limit) -> String {
    let lv = match rs.level {
        Level::Elementary => "초",
        Level::Middle => "중",
        Level::High => "고",
    };
    format!("{} 기재요령({lv}) {}", rs.year, l.page)
}

/// Where the byte rule is written for this rule set (the footnote under the
/// limits table).
pub fn byte_source(rs: &RuleSet) -> String {
    rs.limits.first().map_or_else(String::new, |l| limit_source(rs, l))
}
