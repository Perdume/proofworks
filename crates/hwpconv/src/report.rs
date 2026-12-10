//! The conversion report: what was moved, what is approximated, what is left
//! out, in plain Korean for the page, as findings for the command line.

use crate::model::Tally;
use crate::{Opened, json_str};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// What a report line says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Moved as it is.
    Kept,
    /// Moved, but not as it looks in 한글.
    Approx,
    /// Not moved.
    Dropped,
    /// Something about the file itself (damage, old Hangul characters).
    Warn,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Kept => "kept",
            Kind::Approx => "approx",
            Kind::Dropped => "dropped",
            Kind::Warn => "warn",
        }
    }
}

/// One sentence of the report, with the command line's finding for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub text: String,
    /// `hwpconv/<rule>` and severity, for lines that are findings.
    pub rule: Option<(&'static str, &'static str)>,
}

/// The report of one document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Format version, `5.0.1.7`.
    pub version: String,
    pub tally: Tally,
    pub stats: hwp5read::Stats,
    pub warnings: Vec<hwp5read::Warning>,
    /// Pictures stored in the file, and how many of them are in a format the
    /// writers take.
    pub stored_pictures: usize,
    pub usable_pictures: usize,
    /// Characters of text (white space not counted).
    pub chars: usize,
    pub lines: Vec<Line>,
}

fn line(kind: Kind, text: String) -> Line {
    Line {
        kind,
        text,
        rule: None,
    }
}

fn finding(kind: Kind, text: String, rule: &'static str, severity: &'static str) -> Line {
    Line {
        kind,
        text,
        rule: Some((rule, severity)),
    }
}

/// "문단 3개, 표 1개" from the nonzero parts.
fn list(parts: &[(usize, String)]) -> String {
    let v: Vec<&str> = parts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(_, s)| s.as_str())
        .collect();
    v.join(", ")
}

/// Build the report of an opened document converted with `tally`.
pub fn report(o: &Opened, tally: &Tally) -> Report {
    let d = &o.doc;
    let s = d.stats;
    let mut lines = Vec::new();
    let t = tally;
    let tables = if t.merged > 0 {
        format!(
            "표 {}개(칸 {}개, 합친 칸 {}개)",
            t.tables, t.cells, t.merged
        )
    } else {
        format!("표 {}개(칸 {}개)", t.tables, t.cells)
    };
    let moved = list(&[
        (t.paragraphs, format!("문단 {}개", t.paragraphs)),
        (t.tables, tables),
        (t.pictures, format!("그림 {}개", t.pictures)),
    ]);
    if moved.is_empty() {
        lines.push(line(
            Kind::Kept,
            String::from("옮길 내용이 없는 빈 문서예요."),
        ));
    } else {
        lines.push(line(Kind::Kept, format!("{moved}를 옮겼어요.")));
    }
    lines.push(line(
        Kind::Kept,
        String::from("글자 모양은 굵게·기울임·밑줄·취소선·위아래 첨자·크기·글꼴까지, 문단은 정렬과 번호까지 옮겨요."),
    ));
    if t.notes > 0 {
        lines.push(line(
            Kind::Approx,
            format!(
                "각주·미주 {}개는 그 문단 바로 뒤에 작은 글씨 문단으로 넣었어요.",
                t.notes
            ),
        ));
    }
    if t.headers_footers > 0 {
        lines.push(line(
            Kind::Approx,
            format!(
                "머리말·꼬리말 {}개는 쪽마다 되풀이되지 않고 본문 그 자리에 한 번 들어가요.",
                t.headers_footers
            ),
        ));
    }
    if s.text_boxes > 0 {
        lines.push(finding(
            Kind::Approx,
            format!(
                "글상자 {}개는 글만 본문 그 자리에 문단으로 넣었어요(위치와 테두리는 빠져요).",
                s.text_boxes
            ),
            "text-box-as-paragraphs",
            "low",
        ));
    }
    if t.pictures_as_text > 0 {
        lines.push(finding(
            Kind::Approx,
            format!(
                "그림 {}개는 문서 안에 그림 파일이 없거나(바깥 파일 연결) 열 수 없는 형식이라 [그림: …] 글로 남겼어요.",
                t.pictures_as_text
            ),
            "picture-as-text",
            "medium",
        ));
    }
    if t.tables_as_rows > 0 {
        lines.push(finding(
            Kind::Approx,
            format!(
                "칸 배치가 손상된 표 {}개는 칸을 차례대로 한 줄씩 옮겼어요.",
                t.tables_as_rows
            ),
            "table-as-rows",
            "medium",
        ));
    }
    lines.push(line(
        Kind::Approx,
        String::from("쪽 배치(여백·쪽 나눔·다단), 줄과 문단 간격, 표 칸 너비는 비슷하게만 맞춰요."),
    ));
    for w in &d.warnings {
        let n = w.count;
        let (kind, text, sev) = match w.code {
            "equation" => (
                Kind::Dropped,
                format!("수식 {n}개는 옮기지 못했어요."),
                "medium",
            ),
            "ole" => (
                Kind::Dropped,
                format!("OLE 개체(다른 프로그램 내용) {n}개는 옮기지 못했어요."),
                "medium",
            ),
            "chart" => (
                Kind::Dropped,
                format!("차트 {n}개는 옮기지 못했어요."),
                "medium",
            ),
            "text_art" => (
                Kind::Dropped,
                format!("글맵시 {n}개는 옮기지 못했어요."),
                "medium",
            ),
            "hidden_comment" => (
                Kind::Dropped,
                format!("숨은 설명 {n}개는 옮기지 않았어요."),
                "low",
            ),
            "form" => (
                Kind::Dropped,
                format!("양식 개체(입력 칸·단추) {n}개는 옮기지 못했어요."),
                "medium",
            ),
            "pua" => (
                Kind::Warn,
                format!(
                    "한글 전용 글자(대개 옛한글) {n}개는 그대로 두었어요. 다른 프로그램에서는 빈 네모로 보일 수 있어요."
                ),
                "medium",
            ),
            "pua_mapped" => (
                Kind::Warn,
                format!("옛한글 {n}자를 표준 자모로 바꾸었어요."),
                "low",
            ),
            "missing_section" => (
                Kind::Warn,
                format!("본문 구역 {n}개가 파일에 없어요."),
                "high",
            ),
            "damaged" => (
                Kind::Warn,
                String::from("파일 일부가 손상되어 읽을 수 있는 데까지만 옮겼어요."),
                "high",
            ),
            "deep_nesting" => (
                Kind::Dropped,
                format!("너무 깊게 겹친 표·글상자 {n}개는 건너뛰었어요."),
                "medium",
            ),
            "big_table" => (
                Kind::Approx,
                format!("칸 배치가 비정상적으로 큰 표 {n}개는 칸을 차례대로만 옮겼어요."),
                "medium",
            ),
            "unknown_control" => (
                Kind::Dropped,
                format!("이 프로그램이 모르는 개체 {n}개는 건너뛰었어요."),
                "low",
            ),
            _ => (Kind::Warn, w.message.clone(), "low"),
        };
        lines.push(finding(kind, text, kebab(w.code), sev));
    }
    lines.push(line(
        Kind::Dropped,
        String::from("도형(선·상자 등), 글자 색, 문단 테두리와 배경은 옮기지 않아요."),
    ));
    let chars = hwp5read::plain(d)
        .chars()
        .filter(|c| !c.is_whitespace())
        .count();
    let v = d.info.version;
    Report {
        version: format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3]),
        tally: *tally,
        stats: s,
        warnings: d.warnings.clone(),
        stored_pictures: o.pictures.0.len(),
        usable_pictures: o.pictures.0.iter().filter(|p| p.format.is_some()).count(),
        chars,
        lines,
    }
}

/// `hwp5read`'s warning code as a rule name.
fn kebab(code: &'static str) -> &'static str {
    match code {
        "pua" => "old-hangul-kept",
        "pua_mapped" => "old-hangul-mapped",
        "equation" => "equation-dropped",
        "ole" => "ole-dropped",
        "chart" => "chart-dropped",
        "text_art" => "text-art-dropped",
        "hidden_comment" => "hidden-comment-dropped",
        "form" => "form-dropped",
        "missing_section" => "missing-section",
        "damaged" => "damaged",
        "deep_nesting" => "deep-nesting",
        "big_table" => "big-table",
        "unknown_control" => "unknown-control",
        _ => "other",
    }
}

impl Report {
    /// One line: what was moved.
    pub fn summary(&self) -> String {
        self.lines
            .first()
            .map(|l| l.text.clone())
            .unwrap_or_default()
    }

    /// Findings as `(rule, severity, message)`.
    pub fn findings(&self) -> Vec<(String, &'static str, String)> {
        self.lines
            .iter()
            .filter_map(|l| {
                l.rule
                    .map(|(r, s)| (format!("hwpconv/{r}"), s, l.text.clone()))
            })
            .collect()
    }

    /// The report's own fields as JSON members (no braces), for the command
    /// line's `--json` line and the page.
    pub fn json_fields(&self) -> String {
        let t = &self.tally;
        let s = &self.stats;
        let mut o = String::new();
        o.push_str(&format!("\"version\":{},", json_str(&self.version)));
        o.push_str(&format!(
            concat!(
                "\"moved\":{{\"paragraphs\":{},\"tables\":{},\"cells\":{},\"merged_cells\":{},\"pictures\":{},",
                "\"pictures_as_text\":{},\"notes\":{},\"headers_footers\":{},\"text_boxes\":{},\"tables_as_rows\":{}}},"
            ),
            t.paragraphs,
            t.tables,
            t.cells,
            t.merged,
            t.pictures,
            t.pictures_as_text,
            t.notes,
            t.headers_footers,
            s.text_boxes,
            t.tables_as_rows
        ));
        o.push_str(&format!(
            "\"read\":{{\"paragraphs\":{},\"tables\":{},\"pictures\":{},\"notes\":{},\"headers_footers\":{},\"text_boxes\":{},\"skipped\":{}}},",
            s.paragraphs, s.tables, s.images, s.notes, s.headers_footers, s.text_boxes, s.skipped
        ));
        o.push_str(&format!(
            "\"stored_pictures\":{},\"usable_pictures\":{},\"chars\":{},",
            self.stored_pictures, self.usable_pictures, self.chars
        ));
        o.push_str("\"warnings\":[");
        for (i, w) in self.warnings.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"code\":{},\"count\":{},\"message\":{}}}",
                json_str(w.code),
                w.count,
                json_str(&w.message)
            ));
        }
        o.push_str("],\"lines\":[");
        for (i, l) in self.lines.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            o.push_str(&format!(
                "{{\"kind\":\"{}\",\"text\":{}}}",
                l.kind.name(),
                json_str(&l.text)
            ));
        }
        o.push(']');
        o
    }
}

/// Why a file could not be converted, for the page and `--json`: the reason in
/// Korean and whether the author locked it.
pub fn error_fields(e: &hwp5read::Error) -> String {
    let kind = match e {
        hwp5read::Error::Encrypted => "encrypted",
        hwp5read::Error::Distribution => "distribution",
        hwp5read::Error::Drm => "drm",
        hwp5read::Error::Hwp3 => "hwp3",
        hwp5read::Error::Hwpx => "hwpx",
        hwp5read::Error::NotHwp => "not_hwp",
        _ => "damaged",
    };
    let detail = detail(e)
        .map(|d| format!(",\"detail\":{}", json_str(&d)))
        .unwrap_or_default();
    format!(
        "\"error\":{},\"error_kind\":\"{kind}\",\"locked\":{}{detail}",
        json_str(&message(e)),
        crate::locked(e)
    )
}

/// The reason a file could not be converted, in the page's words.
pub fn message(e: &hwp5read::Error) -> String {
    match e {
        hwp5read::Error::Encrypted => String::from(
            "암호가 걸린 문서라 바꿀 수 없어요. 한글에서 암호를 넣어 연 뒤 문서 암호를 지우고 다시 저장한 파일을 넣어 주세요.",
        ),
        hwp5read::Error::Distribution => String::from(
            "배포용 문서(복사·인쇄 제한)라 바꿀 수 없어요. 작성자가 한글에서 배포용 설정을 풀어 다시 저장한 파일을 받아 넣어 주세요.",
        ),
        hwp5read::Error::Drm => String::from(
            "보안(DRM)이 걸린 문서라 바꿀 수 없어요. 문서를 만든 기관의 보안 프로그램에서 해제한 파일을 넣어 주세요.",
        ),
        hwp5read::Error::Hwp3 => String::from(
            "한글 97 이전 형식(HWP 3.0)이라 바꿀 수 없어요. 한글에서 열어 새 형식(.hwp 또는 .hwpx)으로 저장해 주세요.",
        ),
        hwp5read::Error::Hwpx => String::from(
            "이미 HWPX 문서예요. 한글 2014 이후나 HWPX를 여는 프로그램에서 바로 열 수 있어요.",
        ),
        hwp5read::Error::NotHwp => String::from("한글(.hwp) 문서가 아니에요."),
        hwp5read::Error::TooLarge => {
            String::from("압축을 푼 내용이 너무 커서(한도 초과) 바꿀 수 없어요.")
        }
        _ => String::from(
            "문서가 손상되어 읽을 수 없어요. 한글에서 열린다면 다시 저장한 파일을 넣어 주세요.",
        ),
    }
}

/// What exactly is damaged, for "자세히" and the command line.
pub fn detail(e: &hwp5read::Error) -> Option<String> {
    match e {
        hwp5read::Error::Missing(s) => Some(format!("{s} stream missing")),
        hwp5read::Error::Inflate { stream, why } => Some(format!("{stream}: {why}")),
        hwp5read::Error::Cfb(c) => Some(format!("{c}")),
        _ => None,
    }
}
