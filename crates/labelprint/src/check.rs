//! What to look at before printing: postcodes that cannot be right, addresses whose
//! postcode is in another 시·도, areas renamed or moved, the same person twice, rows left
//! out. Each note names the row as the spreadsheet shows it.

use std::collections::BTreeMap;

use crate::fields::{List, Record};
use crate::region::{self, Change, Postcode};

/// How much a note matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Low,
    Medium,
    High,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
        }
    }
    pub fn parse(s: &str) -> Option<Severity> {
        match s {
            "low" => Some(Severity::Low),
            "medium" => Some(Severity::Medium),
            "high" => Some(Severity::High),
            _ => None,
        }
    }
}

/// One note about one row (row 0: the whole list).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Short id; the rule is `labelprint/<id>`.
    pub id: &'static str,
    pub severity: Severity,
    pub row: usize,
    pub message: String,
}

impl Finding {
    pub fn rule(&self) -> String {
        format!("labelprint/{}", self.id)
    }
}

/// Every check: id, severity, what it means (for `labelprint checks` and the page).
pub const CHECKS: &[(&str, Severity, &str)] = &[
    ("no-address", Severity::High, "주소 열을 찾지 못했어요(주소가 든 열을 골라 주세요)"),
    ("no-labels", Severity::High, "인쇄할 주소가 하나도 없어요"),
    ("too-many-rows", Severity::High, "한 번에 읽는 20,000줄을 넘어 뒤의 줄이 빠졌어요"),
    ("overflow", Severity::High, "가장 작은 글자로도 칸에 다 들어가지 않아 일부가 잘려요"),
    ("missing-address", Severity::Medium, "주소가 비어 있어 라벨을 만들지 않은 줄"),
    ("hidden-rows", Severity::Medium, "엑셀에서 숨기거나 필터로 거른 줄도 인쇄해요"),
    ("address-parts", Severity::Medium, "주소의 일부가 다른 열(시도, 건물번호, 동, 호)에 있어 인쇄하지 않아요"),
    ("old-postcode", Severity::Medium, "옛 6자리 우편번호(2015년 8월부터 5자리)"),
    ("bad-postcode", Severity::Medium, "우편번호 모양이 아니거나 없는 번호"),
    ("region-mismatch", Severity::Medium, "우편번호와 주소의 시·도가 달라요"),
    ("area-moved", Severity::Medium, "옮겨 간 지역(군위군은 2023년 7월부터 대구)"),
    ("new-postcode-area", Severity::Medium, "2026년 7월 새 우편번호를 받은 지역(인천 영종·검단)"),
    ("duplicate", Severity::Low, "같은 사람·같은 소속·같은 주소가 두 번 이상"),
    ("lost-zero", Severity::Low, "엑셀이 앞의 0을 지운 우편번호(고쳐서 인쇄)"),
    ("missing-postcode", Severity::Low, "우편번호가 없어요"),
    ("missing-name", Severity::Low, "받는 분 이름이 없어요(주소만 인쇄)"),
    ("renamed-area", Severity::Low, "2026년 7월 이름이 바뀐 지역(전남광주통합특별시, 인천 제물포·영종·서해·검단구)"),
    ("small-text", Severity::Low, "칸에 맞추느라 글자가 7pt보다 작아요"),
];

/// The severity of check `id`.
pub fn severity(id: &str) -> Severity {
    CHECKS.iter().find(|c| c.0 == id).map(|c| c.1).unwrap_or(Severity::Low)
}

fn f(id: &'static str, row: usize, message: String) -> Finding {
    Finding { id, severity: severity(id), row, message }
}

/// The final sound of `word` as read aloud: none, ㄹ, or another consonant (digits by
/// their Korean reading: 일, 칠, 팔 end in ㄹ; 영, 삼, 육 in another; 이, 사, 오, 구 in none).
fn last_sound(word: &str) -> u8 {
    match word.chars().rev().find(|c| !c.is_whitespace() && !matches!(c, ')' | ']' | '-' | '.')) {
        Some(c @ '\u{AC00}'..='\u{D7A3}') => match (c as u32 - 0xAC00) % 28 {
            0 => 0,
            8 => 2,
            _ => 1,
        },
        Some('1' | '7' | '8') => 2,
        Some('0' | '3' | '6') => 1,
        _ => 0,
    }
}

/// `은` or `는` after `word`.
pub fn eun(word: &str) -> &'static str {
    if last_sound(word) == 0 { "는" } else { "은" }
}

/// `으로` or `로` after `word`.
pub fn euro(word: &str) -> &'static str {
    if last_sound(word) == 1 { "으로" } else { "로" }
}

/// What two rows for the same person at the same place have in common: the name, the company
/// and the address, however they are spaced (`None` without a name). `테헤란로 12-3` is not
/// `테헤란로 123`.
pub fn same(r: &Record) -> Option<String> {
    if r.name.is_empty() {
        return None;
    }
    let mut key = String::new();
    for part in [r.name.as_str(), "|", r.org.as_str(), "|", r.address1.as_str(), " ", r.address2.as_str()] {
        key.push_str(&part.to_lowercase());
    }
    let mut out = String::new();
    let mut gap = String::new();
    for c in key.chars() {
        if !c.is_alphanumeric() && c != '|' {
            gap.push(c);
            continue;
        }
        // between two numbers it matters what stood there
        if !gap.is_empty() && c.is_ascii_digit() && out.ends_with(|c: char| c.is_ascii_digit()) {
            out.push(if gap.contains(['-', '–', '—', '−', '~']) { '-' } else { ' ' });
        }
        gap.clear();
        out.push(c);
    }
    Some(out)
}

/// The notes for a list (before layout; layout adds `overflow` and `small-text`).
pub fn check(list: &List) -> Vec<Finding> {
    let mut out = Vec::new();
    if list.mapping.get(crate::fields::Field::Address1).is_none() {
        out.push(f("no-address", 0, String::from("주소 열을 찾지 못했어요. 주소가 든 열을 '주소'로 골라 주세요")));
        return out;
    }
    for (row, had) in &list.skipped {
        out.push(f("missing-address", *row, format!("{row}행: 주소가 비어 있어 라벨을 만들지 않았어요({had})")));
    }
    if list.records.is_empty() {
        out.push(f("no-labels", 0, String::from("인쇄할 주소가 하나도 없어요")));
        return out;
    }
    if list.cut > 0 {
        let message = format!("한 번에 20,000줄까지 읽어서 뒤의 {}줄이 빠졌어요. 주소록을 나눠서 인쇄해 주세요", list.cut);
        out.push(f("too-many-rows", 0, message));
    }
    if !list.hidden.is_empty() {
        const SHOWN: usize = 10;
        let rows: Vec<String> = list.hidden.iter().take(SHOWN).map(|n| n.to_string()).collect();
        let more = if list.hidden.len() > SHOWN { " 등" } else { "" };
        let message = format!(
            "엑셀에서 숨기거나 필터로 거른 {}줄도 인쇄해요({}행{more}). 빼려면 엑셀에 보이는 줄만 복사해 붙여 넣어 주세요",
            list.hidden.len(),
            rows.join(", ")
        );
        out.push(f("hidden-rows", 0, message));
    }
    if !list.parts.is_empty() {
        let names: Vec<String> = list.parts.iter().map(|h| format!("‘{h}’")).collect();
        let message = format!(
            "주소의 일부가 든 {} 열은 인쇄하지 않아요({}줄의 주소에 빠져 있어요). 엑셀에서 주소나 상세주소 열에 합쳐 주세요",
            names.join(", "),
            list.parts_missing
        );
        out.push(f("address-parts", 0, message));
    }
    let has_code_col = list.mapping.get(crate::fields::Field::Postcode).is_some()
        || list.records.iter().any(|r| !r.postcode.is_empty());
    if !has_code_col {
        out.push(f("missing-postcode", 0, String::from("우편번호 열이 없어요. 우편번호 없이 주소만 인쇄해요")));
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for r in &list.records {
        record(r, has_code_col, &mut out);
        if let Some(k) = same(r) {
            let first = *seen.entry(k).or_insert(r.row);
            if first != r.row {
                out.push(f("duplicate", r.row, format!("{}행: {first}행과 같은 사람·같은 주소예요({})", r.row, r.name)));
            }
        }
    }
    out
}

fn record(r: &Record, has_code_col: bool, out: &mut Vec<Finding>) {
    let n = r.row;
    if r.name.is_empty() && r.org.is_empty() {
        out.push(f("missing-name", n, format!("{n}행: 받는 분 이름이 없어요. 주소만 인쇄해요")));
    }
    let code = region::postcode(&r.postcode);
    match &code {
        Postcode::Empty if has_code_col => out.push(f("missing-postcode", n, format!("{n}행: 우편번호가 비어 있어요"))),
        Postcode::Empty => {}
        Postcode::Old(c) => out.push(f(
            "old-postcode",
            n,
            format!("{n}행: {c}{} 2015년 7월까지 쓰던 6자리 우편번호예요. 5자리 새 우편번호로 고쳐 주세요", eun(c)),
        )),
        Postcode::Unknown(c) => out.push(f("bad-postcode", n, format!("{n}행: {}{} 시작하는 우편번호는 없어요", &c[..2], euro(&c[..2])))),
        Postcode::Bad(c) => out.push(f("bad-postcode", n, format!("{n}행: 우편번호가 5자리 숫자가 아니에요({c})"))),
        Postcode::LostZero(c, _) => out.push(f(
            "lost-zero",
            n,
            format!("{n}행: 엑셀이 우편번호 앞의 0을 지웠어요. {c}{} 고쳐 인쇄해요", euro(c)),
        )),
        Postcode::Valid(..) => {}
    }
    let addr = r.address1.as_str();
    if let (Some((ar, rest)), Postcode::Valid(c, cr) | Postcode::LostZero(c, cr)) = (region::address_region(addr), &code) {
        // 군위군 between 경북 and 대구: its own note says what to change
        let gunwi = rest.first().is_some_and(|w| w.starts_with("군위"))
            && matches!(ar, region::Region::Gyeongbuk | region::Region::Daegu)
            && (c.starts_with("39") || c.starts_with("431"));
        if !ar.accepts(*cr) && !gunwi {
            out.push(f(
                "region-mismatch",
                n,
                format!("{n}행: 우편번호 {c}{} {} 번호인데 주소는 {}{} 시작해요", eun(c), cr.name(), ar.name(), euro(ar.name())),
            ));
        }
    }
    for ch in region::changes(addr, &code) {
        match ch {
            Change::GunwiMoved => out.push(f(
                "area-moved",
                n,
                format!(
                    "{n}행: 군위군은 2023년 7월 1일부터 대구광역시예요. 주소를 '대구광역시 군위군'으로{} 고쳐 주세요",
                    if code.print().starts_with("39") { ", 우편번호를 431로 시작하는 새 번호로" } else { "" }
                ),
            )),
            Change::GunwiOldCode => out.push(f(
                "area-moved",
                n,
                format!("{n}행: 군위군 우편번호는 2023년 7월부터 431로 시작해요({}{} 옛 번호)", code.print(), eun(code.print())),
            )),
            Change::JeonnamGwangju => out.push(f(
                "renamed-area",
                n,
                format!("{n}행: 2026년 7월 1일부터 광주광역시·전라남도는 전남광주통합특별시예요. 주소 이름을 확인해 주세요"),
            )),
            Change::IncheonGu => out.push(f(
                "renamed-area",
                n,
                format!("{n}행: 2026년 7월 1일부터 인천 중구·동구·서구는 제물포구·영종구·서해구·검단구로 나뉘었어요. 구 이름을 확인해 주세요"),
            )),
            Change::IncheonNewCode => out.push(f(
                "new-postcode-area",
                n,
                format!("{n}행: 영종·검단은 2026년 7월 1일 영종구·검단구가 되며 새 우편번호를 받았어요. 우편번호와 구 이름을 확인해 주세요"),
            )),
        }
    }
}

/// The text printed for the postcode (a dropped leading 0 put back).
pub fn printed_postcode(cell: &str) -> String {
    match region::postcode(cell) {
        Postcode::Empty => String::new(),
        p => p.print().to_string(),
    }
}

/// Notes in a stable order: by severity (high first), then row, then id.
pub fn sort(fs: &mut [Finding]) {
    fs.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.row.cmp(&b.row)).then(a.id.cmp(b.id)));
}
