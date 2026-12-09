//! Check an Excel file before sending it.
//!
//! `sendcheck` reads an `.xlsx` (with [`zipkit`]), lists every place a
//! recipient could find text the sender never saw on screen (with
//! [`ooxmlscan`]), finds the Korean personal data in each place (with
//! [`kpii`]) and writes a copy without it: hidden places removed, and the
//! personal data in the hidden places that stay masked (`홍*동`).
//!
//! ```no_run
//! let bytes = std::fs::read("명단.xlsx").unwrap();
//! let checked = sendcheck::check(&bytes, &sendcheck::Settings::default()).unwrap();
//! println!("{}", sendcheck::json::check(&checked));
//! let copy = sendcheck::copy(&bytes, &sendcheck::CopyOptions::recommended()).unwrap();
//! assert_eq!(copy.after.hidden_pii, 0);
//! std::fs::write("명단-보내기용.xlsx", &copy.bytes).unwrap();
//! ```
//!
//! The WebAssembly exports (`mem_alloc`, `mem_free`, `op_check`, `op_copy`)
//! live in the `wasm` module, the only place with `unsafe` code.
#![deny(unsafe_code)]

pub mod json;
pub mod open;
pub mod opts;
#[cfg(target_arch = "wasm32")]
mod wasm;

use std::string::String;
use std::vec::Vec;

pub use open::{Limits, Opened, Refusal};
use ooxmlscan::clean::{self, Options as CleanOptions};
use ooxmlscan::{Action, DocKind, Package, Report, ScanLimits, TextItem, Where};

/// What to look for and how much a file may cost.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Personal-data scanner options (kinds, lowest confidence, latest birth year).
    pub pii: kpii::Options,
    /// Container limits.
    pub limits: Limits,
    /// Scanner limits.
    pub scan: ScanLimits,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            pii: kpii::Options::default(),
            limits: Limits::default(),
            scan: ScanLimits::default(),
        }
    }
}

/// One piece of personal data in one text item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    /// Index into [`Report::texts`].
    pub text: usize,
    /// Byte range and kind, relative to the text item's text.
    pub found: kpii::Finding,
}

/// A checked file.
#[derive(Clone, Debug)]
pub struct Checked {
    pub report: Report,
    /// Personal data, in text order.
    pub hits: Vec<Hit>,
    /// Hidden sheets that formulas elsewhere refer to, with the number of references.
    pub references: Vec<(String, u64)>,
    pub summary: Summary,
    /// Input size in bytes.
    pub size: usize,
    /// Number of parts in the package.
    pub parts: usize,
}

/// Counts that say whether a file is safe to send.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Findings in hidden places.
    pub hidden_places: usize,
    /// Items (cells, comments, records ...) in hidden places.
    pub hidden_items: u64,
    /// Personal data in hidden places.
    pub hidden_pii: usize,
    /// Personal data in visible cells and text.
    pub visible_pii: usize,
    /// Hidden findings that the recommended copy removes.
    pub removable: usize,
}

/// Is the text item in a hidden place?
pub fn is_hidden(t: &TextItem) -> bool {
    t.place.is_hidden()
}

/// Labels under which ooxmlscan reports a person: document authors, comment
/// authors, co-authors, people who changed or shared the workbook.
pub const PERSON_FIELDS: [&str; 9] = [
    "만든 이",
    "마지막으로 수정한 사람",
    "관리자",
    "메모 작성자",
    "이름",
    "공동 작업자",
    "변경한 사람",
    "공유 사용자",
    "새로 고친 사람",
];

/// Words that fill a person field without naming anyone.
const NOT_NAMES: [&str; 26] = [
    "관리자", "사용자", "작성자", "담당자", "선생님", "교감", "교장", "교사", "직원", "학생", "담당", "미상", "익명", "고객",
    "회원", "본인", "팀장", "과장", "부장", "대리", "사원", "주임", "선생", "행정실", "교무실", "총무",
];

fn hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

/// The first word of a person field that looks like a Korean name (two to
/// four Hangul syllables that are not a title), as a byte range.
pub fn person_name(text: &str) -> Option<(usize, usize)> {
    let mut start = None;
    let mut words = Vec::new();
    for (i, c) in text.char_indices().chain(core::iter::once((text.len(), ' '))) {
        match (hangul(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                words.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    words.into_iter().find(|&(s, e)| {
        let w = &text[s..e];
        let n = w.chars().count();
        (2..=4).contains(&n) && !NOT_NAMES.contains(&w)
    })
}

/// Find personal data in every text item.
pub fn find_pii(report: &Report, opts: &kpii::Options) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (i, t) in report.texts.iter().enumerate() {
        let mut found = match t.at {
            Where::Cell { .. } => kpii::scan_cell(&t.text, &t.context, opts),
            Where::Label(_) => kpii::scan_with_hint(&t.text, &t.context, opts),
        };
        if matches!(t.at, Where::Label(_))
            && opts.kinds.has(kpii::Kind::Name)
            && PERSON_FIELDS.contains(&t.context.as_str())
            && !found.iter().any(|f| f.kind == kpii::Kind::Name)
        {
            if let Some((s, e)) = person_name(&t.text) {
                if !found.iter().any(|f| f.start < e && s < f.end) {
                    found.push(kpii::Finding {
                        start: s,
                        end: e,
                        kind: kpii::Kind::Name,
                        confidence: kpii::Confidence::Medium,
                        reason: kpii::Reason::Header,
                        detail: 0,
                    });
                    found.sort_by_key(|f| f.start);
                }
            }
        }
        let numeric = matches!(t.handle, ooxmlscan::Handle::Cell { .. }) && clean::is_plain_number(&t.text);
        found.retain(|f| {
            let v = t.text.get(f.start..f.end).unwrap_or("");
            !already_masked(v) && !(numeric && zero_masked(f, v))
        });
        hits.extend(found.into_iter().map(|f| Hit { text: i, found: f }));
    }
    hits
}

/// A value that was masked already (`홍*동`, `010-****-5678`, `[이름]`): not
/// counted again, so a copy checks clean.
pub fn already_masked(v: &str) -> bool {
    let v = v.trim();
    v.contains('*') || v.contains('＊') || (v.starts_with('[') && v.ends_with(']'))
}

/// A number cell masked by [`copy`]: the digits a display limit hides are 0
/// already (`9001011000000`).
fn zero_masked(f: &kpii::Finding, v: &str) -> bool {
    let m = kpii::mask_one(f.kind, v, f.detail, kpii::Style::Partial);
    m.contains('*') && m.replace('*', "0") == v
}

/// Count what a report and its personal data say.
pub fn summarize(report: &Report, hits: &[Hit], remove: &CleanOptions) -> Summary {
    let mut s = Summary::default();
    for f in report.hidden_findings() {
        s.hidden_places += 1;
        s.hidden_items += f.count;
        if remove.covers(f.action) {
            s.removable += 1;
        }
    }
    for h in hits {
        if is_hidden(&report.texts[h.text]) {
            s.hidden_pii += 1;
        } else {
            s.visible_pii += 1;
        }
    }
    s
}

fn workbook(opened: Opened, s: &Settings) -> Result<(Package, Vec<String>, Report), Refusal> {
    let (kind, _) = ooxmlscan::doc_kind(&opened.package);
    if kind != DocKind::Spreadsheet {
        return Err(if kind == DocKind::Unknown { Refusal::NotOffice } else { Refusal::OtherKind(kind) });
    }
    let report = ooxmlscan::scan_with(&opened.package, s.scan);
    Ok((opened.package, opened.order, report))
}

/// Check a file.
pub fn check(bytes: &[u8], s: &Settings) -> Result<Checked, Refusal> {
    let (pkg, _, report) = workbook(open::open(bytes, &s.limits)?, s)?;
    let hits = find_pii(&report, &s.pii);
    let references = clean::hidden_sheet_references(&pkg, &report);
    let summary = summarize(&report, &hits, &CopyOptions::recommended().remove);
    Ok(Checked { report, hits, references, summary, size: bytes.len(), parts: pkg.len() })
}

/// Which personal data a copy masks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskScope {
    /// None.
    Off,
    /// Only what sits in hidden places (the visible content stays as it is).
    Hidden,
    /// Everywhere, visible cells included.
    All,
}

impl MaskScope {
    pub fn id(self) -> &'static str {
        match self {
            MaskScope::Off => "off",
            MaskScope::Hidden => "hidden",
            MaskScope::All => "all",
        }
    }
    pub fn from_id(s: &str) -> Option<MaskScope> {
        match s {
            "off" | "none" => Some(MaskScope::Off),
            "hidden" => Some(MaskScope::Hidden),
            "all" => Some(MaskScope::All),
            _ => None,
        }
    }
}

/// How to make a copy.
#[derive(Clone, Copy, Debug)]
pub struct CopyOptions {
    /// Hidden places to remove.
    pub remove: CleanOptions,
    /// Personal data to mask (masking runs first, removal second).
    pub mask: MaskScope,
    /// [`kpii::Style::Partial`] (`홍*동`) or [`kpii::Style::Full`] (`[이름]`).
    pub style: kpii::Style,
    pub settings: Settings,
}

/// Actions a recommended copy leaves out, because they can change what the
/// recipient sees: clearing hidden cells changes formulas that add them up,
/// and removing an external link's cached values changes the cells that show them.
pub const NOT_RECOMMENDED: [Action; 2] = [Action::ClearHiddenCells, Action::RemoveExternalCache];

impl CopyOptions {
    /// Remove every hidden place that removing does not change what the
    /// recipient sees, and mask the personal data in hidden places that stay.
    pub fn recommended() -> CopyOptions {
        let mut remove = CleanOptions::all();
        remove.clear_hidden_cells = false;
        remove.remove_external_cache = false;
        CopyOptions { remove, mask: MaskScope::Hidden, style: kpii::Style::Partial, settings: Settings::default() }
    }
}

/// A copy and what it took.
#[derive(Clone, Debug)]
pub struct Copied {
    /// The new `.xlsx`.
    pub bytes: Vec<u8>,
    /// What was done, one Korean sentence each.
    pub done: Vec<String>,
    /// What could not be done and why.
    pub warnings: Vec<String>,
    /// Text items whose personal data was masked.
    pub masked: usize,
    /// Text items with personal data that could not be rewritten (binary metadata).
    pub unmaskable: usize,
    /// Hidden sheets kept because formulas refer to them.
    pub kept_sheets: Vec<String>,
    pub before: Summary,
    /// The copy, checked again from its bytes.
    pub after: Summary,
    /// Hidden findings left in the copy whose action was asked for (should be none).
    pub left: Vec<String>,
    /// Structural problems found in the copy (should be none).
    pub problems: Vec<String>,
}

/// Mask the personal data of the chosen text items.
fn masked_changes(report: &Report, hits: &[Hit], scope: MaskScope, style: kpii::Style) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < hits.len() {
        let t = hits[i].text;
        let mut j = i;
        while j < hits.len() && hits[j].text == t {
            j += 1;
        }
        let item = &report.texts[t];
        let wanted = match scope {
            MaskScope::Off => false,
            MaskScope::Hidden => is_hidden(item),
            MaskScope::All => true,
        };
        if wanted {
            let found: Vec<kpii::Finding> = hits[i..j].iter().map(|h| h.found).collect();
            let numeric = matches!(item.handle, ooxmlscan::Handle::Cell { .. }) && clean::is_plain_number(&item.text);
            let new = if numeric {
                // A number cell stays a number cell (a format such as `;;;`
                // hides numbers only): the masked digits become 0.
                let m = kpii::mask(&item.text, &found, kpii::Style::Partial);
                m.text.replace('*', "0")
            } else {
                kpii::mask(&item.text, &found, style).text
            };
            if new != item.text {
                out.push((t, new));
            }
        }
        i = j;
    }
    out
}

/// Make a copy of a file.
pub fn copy(bytes: &[u8], o: &CopyOptions) -> Result<Copied, Refusal> {
    let s = &o.settings;
    let (mut pkg, order, mut report) = workbook(open::open(bytes, &s.limits)?, s)?;
    let hits = find_pii(&report, &s.pii);
    let before = summarize(&report, &hits, &o.remove);
    let mut done = Vec::new();
    let mut warnings = Vec::new();
    let mut masked = 0;
    let mut unmaskable = 0;
    let style = if o.style == kpii::Style::Token { kpii::Style::Full } else { o.style };
    let changes = masked_changes(&report, &hits, o.mask, style);
    if !changes.is_empty() {
        let (out, skipped) = clean::mask(&pkg, &report, &changes);
        masked = changes.len() - skipped.len();
        unmaskable = skipped.len();
        if masked > 0 {
            done.push(std::format!("숨은 곳의 개인정보가 든 글 {}개를 가렸어요.", ooxmlscan_fmt(masked as u64)));
        }
        warnings.extend(out.warnings);
        pkg = out.package;
        report = ooxmlscan::scan_with(&pkg, s.scan);
    }
    let mut kept_sheets = Vec::new();
    if o.remove != CleanOptions::none() {
        let out = clean::clean(&pkg, &report, &o.remove);
        done.extend(out.done);
        warnings.extend(out.warnings);
        kept_sheets = out.kept_sheets;
        pkg = out.package;
    }
    let problems = clean::check_package(&pkg);
    let bytes = open::write(&pkg, &order);
    // Check the copy from its own bytes, the way the recipient will open it.
    let (_, _, again) = workbook(open::open(&bytes, &s.limits)?, s)?;
    let again_hits = find_pii(&again, &s.pii);
    let after = summarize(&again, &again_hits, &o.remove);
    let left = again
        .hidden_findings()
        .filter(|f| o.remove.covers(f.action) && !kept_sheet(f, &kept_sheets))
        .map(|f| std::format!("{}: {}", f.place.label_ko(), f.summary))
        .collect();
    Ok(Copied { bytes, done, warnings, masked, unmaskable, kept_sheets, before, after, left, problems })
}

/// A finding that stays because its hidden sheet was kept on purpose.
fn kept_sheet(f: &ooxmlscan::Finding, kept: &[String]) -> bool {
    f.sheet.as_ref().is_some_and(|s| kept.iter().any(|k| k == s))
}

/// `1,234`.
pub fn ooxmlscan_fmt(n: u64) -> String {
    let d = std::format!("{n}");
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Korean label for a cleaning action, for buttons and lists.
pub fn action_label(a: Action) -> &'static str {
    match a {
        Action::RemoveComments => "메모 지우기",
        Action::ClearProperties => "작성자·회사 같은 문서 정보 지우기",
        Action::DropPivotRecords => "피벗 표에 남은 원본 데이터 사본 지우기",
        Action::RemoveHiddenSheets => "숨긴 시트 지우기",
        Action::ClearHiddenCells => "숨긴 행·열의 칸 비우기",
        Action::StripImageMetadata => "사진 속 위치(GPS)·촬영 정보 지우기",
        Action::RemoveThumbnail => "미리보기 그림 지우기",
        Action::RemovePrinterSettings => "프린터 설정 지우기",
        Action::RemoveExternalCache => "다른 파일에서 가져온 값 사본 지우기",
        Action::RemoveRevisions => "변경 기록 지우기",
        Action::RemoveCustomXml => "덧붙은 XML 데이터 지우기",
        Action::RemoveUnusedStrings => "지운 칸의 글 찌꺼기 지우기",
        Action::RemoveOrphanParts => "쓰이지 않는 파일 조각 지우기",
        Action::RemoveHiddenNames => "숨긴 이름 정의 지우기",
        Action::MaskOnly => "개인정보 가리기로만 처리",
        Action::ReportOnly => "직접 확인",
    }
}

/// Why an action is not in the recommended copy, if it is not.
pub fn action_caution(a: Action) -> Option<&'static str> {
    match a {
        Action::ClearHiddenCells => Some("숨긴 칸을 더하는 수식이 있으면 보이는 값이 바뀔 수 있어요."),
        Action::RemoveExternalCache => Some("다른 파일에서 가져온 값을 보여 주는 칸이 비게 될 수 있어요."),
        _ => None,
    }
}

/// Every cleaning action, in the order the app lists them.
pub const ACTIONS: [Action; 14] = [
    Action::RemoveHiddenSheets,
    Action::RemoveComments,
    Action::ClearProperties,
    Action::DropPivotRecords,
    Action::StripImageMetadata,
    Action::RemoveRevisions,
    Action::RemoveHiddenNames,
    Action::RemoveCustomXml,
    Action::RemoveThumbnail,
    Action::RemovePrinterSettings,
    Action::RemoveUnusedStrings,
    Action::RemoveOrphanParts,
    Action::ClearHiddenCells,
    Action::RemoveExternalCache,
];
