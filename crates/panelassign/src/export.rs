//! Files to take away: the panel assignment as an Excel workbook (per applicant, per
//! reviewer, loads, exclusions, the certificate) and as a Hangul document (one page of
//! applicants per reviewer); the time assignment as an Excel workbook (timetable, per
//! person with the notice text, people without a time, the certificate).

use hwpxwrite::{Block, Doc, Inline, Options, Table};
use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};

use crate::alloc::Solution;
use crate::panel::{self, DECLARED, Policy, SAME_ORG};
use crate::slots;

/// A cell to write.
enum C {
    T(String),
    N(String),
    E,
}

fn t(s: &str) -> C {
    C::T(s.to_string())
}

fn n(x: impl ToString) -> C {
    C::N(x.to_string())
}

fn row(w: &mut WorkbookWriter, cells: &[C], look: Look) {
    let v: Vec<(Value<'_>, Look)> = cells
        .iter()
        .map(|c| match c {
            C::T(s) => (Value::Text(s), look),
            C::N(s) => (Value::Number(s), look),
            C::E => (Value::Empty, look),
        })
        .collect();
    w.push_row_styled(&v);
}

fn bold() -> Look {
    Look { bold: true, ..Look::default() }
}

fn warn() -> Look {
    Look { fill: Fill::Removed, ..Look::default() }
}

fn zip(pkg: &ooxml::Package) -> Vec<u8> {
    let mut z = zipkit::write::Writer::new();
    let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(6), ..Default::default() };
    for part in &pkg.parts {
        z.add_file(part.name.as_bytes(), &part.data, &fo).expect("workbook parts have short names");
    }
    z.finish(b"")
}

fn head() -> SheetOptions {
    SheetOptions { header_rows: 1, autofilter: true, ..SheetOptions::default() }
}

const INTERNAL: &str = "내부용: 제척 정보와 배정 근거가 들어 있어요. 지원자에게 그대로 공개하지 마세요.";

fn cert_sheet(w: &mut WorkbookWriter, sol: &Solution, labels: &[(String, String)], what: &str) {
    w.start_sheet("증명서", SheetOptions::default());
    row(w, &[t("최적 증명서")], bold());
    row(w, &[t(&format!("이 {what}이(가) 같은 규칙에서 가장 좋은 배정이라는 증명이에요. 아래 수(포텐셜)로 남은 길마다 '비용 + 출발 포텐셜 − 도착 포텐셜 ≥ 0'이 성립하면, 비용을 더 줄이는 배정이 없어요."))], Look::default());
    row(w, &[t("확인하는 법: 프로그램의 '이 배정이 최선인지 확인' 단추, 또는 명령줄 panelassign이 같은 계산을 다시 해요.")], Look::default());
    row(w, &[t("비용 합"), t(&sol.cost.to_string())], Look::default());
    row(w, &[], Look::default());
    row(w, &[t("번호"), t("종류"), t("이름"), t("포텐셜")], bold());
    for (k, p) in sol.potentials.iter().enumerate() {
        let (kind, name) = labels.get(k).cloned().unwrap_or_default();
        row(w, &[n(k), C::T(kind), C::T(name), t(&p.to_string())], Look::default());
    }
}

fn label(a: &panel::Applicant) -> String {
    if a.name.is_empty() || a.name == a.id { a.id.clone() } else { format!("{} {}", a.id, a.name) }
}

/// The panel assignment as an `.xlsx`.
pub fn panel_xlsx(p: &panel::Problem, a: &panel::Answer, title: &str) -> Vec<u8> {
    let mut w = WorkbookWriter::new();
    let per = p.per as usize;
    let has_name = p.applicants.iter().any(|x| !x.name.is_empty() && x.name != x.id);
    // summary
    w.start_sheet("요약", SheetOptions::default());
    row(&mut w, &[t(title)], bold());
    row(&mut w, &[t(INTERNAL)], warn());
    row(&mut w, &[], Look::default());
    let s = &a.stats;
    let g = &a.greedy;
    let lo = s.loads.iter().min().copied().unwrap_or(0);
    let hi = s.loads.iter().max().copied().unwrap_or(0);
    let lines: Vec<(&str, C)> = vec![
        ("지원자", n(p.applicants.len())),
        ("위원", n(p.reviewers.len())),
        ("지원자마다 위원", n(p.per)),
        ("못 채운 자리", n(s.missing)),
        ("분야 안 맞는 배정(점수 0)", if p.fields_used { n(s.by_score[0]) } else { t("분야 비교 안 함") }),
        ("점수 합", if p.fields_used { n(s.score_sum) } else { C::E }),
        ("점수 3(주 분야)", n(s.by_score[3])),
        ("점수 2(다른 분야)", n(s.by_score[2])),
        ("점수 1(이웃 분야)", n(s.by_score[1])),
        ("위원 부담", t(&format!("{lo}~{hi}건"))),
        ("같은 소속 제척", t(if p.excluded.iter().flatten().any(|&e| e & SAME_ORG != 0) { "켬" } else { "끔 또는 해당 없음" })),
        ("제척 목록", n(p.declared_pairs)),
        ("우선순위", t(if p.policy == Policy::FitFirst { "분야 안 맞는 배정 최소 → 점수 합 최대 → 부담 고르게" } else { "점수 합 최대 → 부담 고르게" })),
        ("앞에서부터 고르기였다면", t(&format!("못 채운 자리 {}, 분야 안 맞는 배정 {}, 점수 합 {}", g.missing, g.by_score[0], g.score_sum))),
    ];
    for (k, v) in lines {
        row(&mut w, &[t(k), v], Look::default());
    }
    // per applicant
    w.start_sheet("지원자별 위원", head());
    let mut h = vec![t("번호")];
    if has_name {
        h.push(t("이름"));
    }
    h.extend([t("소속"), t("분야")]);
    for k in 1..=per {
        h.push(t(&format!("위원{k}")));
        h.push(t(&format!("점수{k}")));
    }
    h.extend([t("못 채운 자리"), t("이유")]);
    row(&mut w, &h, bold());
    for (i, ap) in p.applicants.iter().enumerate() {
        let mut r = vec![t(&ap.id)];
        if has_name {
            r.push(t(&ap.name));
        }
        r.extend([t(&ap.org), t(&ap.field)]);
        let panel = &a.sol.assign[i];
        for k in 0..per {
            match panel.get(k) {
                Some(&j) => {
                    r.push(t(&p.reviewers[j as usize].name));
                    r.push(n(p.score[i][j as usize]));
                }
                None => {
                    r.push(C::E);
                    r.push(C::E);
                }
            }
        }
        let miss = a.sol.missing[i];
        if miss > 0 {
            r.push(n(miss));
            let u = a.unfilled.iter().find(|u| u.i == i);
            r.push(u.map_or(C::E, |u| C::T(panel::reason_words(u, p.per))));
            row(&mut w, &r, warn());
        } else {
            r.push(n(0));
            r.push(C::E);
            row(&mut w, &r, Look::default());
        }
    }
    // per reviewer
    w.start_sheet("위원별 명단", head());
    let mut h = vec![t("위원"), t("위원 소속"), t("순번"), t("지원자 번호")];
    if has_name {
        h.push(t("이름"));
    }
    h.extend([t("지원자 소속"), t("분야"), t("점수")]);
    row(&mut w, &h, bold());
    let by = by_reviewer(p, &a.sol);
    for (j, list) in by.iter().enumerate() {
        let rv = &p.reviewers[j];
        for (k, &i) in list.iter().enumerate() {
            let ap = &p.applicants[i];
            let mut r = vec![t(&rv.name), t(&rv.org), n(k + 1), t(&ap.id)];
            if has_name {
                r.push(t(&ap.name));
            }
            r.extend([t(&ap.org), t(&ap.field), n(p.score[i][j])]);
            row(&mut w, &r, Look::default());
        }
    }
    // loads
    w.start_sheet("위원별 부담", head());
    row(&mut w, &[t("위원"), t("소속"), t("분야"), t("정원"), t("정원 정한 방법"), t("맡은 수")], bold());
    for (j, rv) in p.reviewers.iter().enumerate() {
        row(
            &mut w,
            &[t(&rv.name), t(&rv.org), t(&rv.fields.join(", ")), n(p.caps[j]), t(if rv.quota.is_some() { "직접" } else { "고르게(자동)" }), n(s.loads[j])],
            Look::default(),
        );
    }
    // exclusions
    w.start_sheet("제척 내역", head());
    row(&mut w, &[t("지원자 번호"), t("지원자 소속"), t("위원"), t("위원 소속"), t("이유")], bold());
    for (i, ap) in p.applicants.iter().enumerate() {
        for (j, rv) in p.reviewers.iter().enumerate() {
            let e = p.excluded[i][j];
            if e == 0 {
                continue;
            }
            let why = match (e & SAME_ORG != 0, e & DECLARED != 0) {
                (true, true) => "같은 소속, 제척 목록",
                (true, false) => "같은 소속",
                _ => "제척 목록",
            };
            row(&mut w, &[t(&ap.id), t(&ap.org), t(&rv.name), t(&rv.org), t(why)], Look::default());
        }
    }
    // certificate
    let mut labels: Vec<(String, String)> = p.applicants.iter().map(|x| ("지원자".to_string(), label(x))).collect();
    labels.extend(p.reviewers.iter().map(|r| ("위원".to_string(), r.name.clone())));
    labels.push(("출발".into(), String::new()));
    labels.push(("도착".into(), String::new()));
    cert_sheet(&mut w, &a.sol, &labels, "배정");
    zip(&w.finish())
}

/// Applicants of each reviewer, in applicant order.
pub fn by_reviewer(p: &panel::Problem, sol: &Solution) -> Vec<Vec<usize>> {
    let mut by = vec![Vec::new(); p.reviewers.len()];
    for (i, a) in sol.assign.iter().enumerate() {
        for &j in a {
            by[j as usize].push(i);
        }
    }
    by
}

fn cellt(s: &str) -> Vec<Inline> {
    vec![Inline::text(s)]
}

/// One page per reviewer: the applicants to review, as a Hangul `.hwpx`.
pub fn panel_hwpx(p: &panel::Problem, a: &panel::Answer, title: &str) -> Vec<u8> {
    let has_name = p.applicants.iter().any(|x| !x.name.is_empty() && x.name != x.id);
    let mut blocks = vec![Block::heading(1, title), Block::para(INTERNAL)];
    let by = by_reviewer(p, &a.sol);
    for (j, list) in by.iter().enumerate() {
        let rv = &p.reviewers[j];
        if j > 0 {
            blocks.push(Block::PageBreak);
        }
        let org = if rv.org.is_empty() { String::new() } else { format!(" ({})", rv.org) };
        blocks.push(Block::heading(2, &format!("{} 위원{org} · {}건", rv.name, list.len())));
        if !rv.fields.is_empty() {
            blocks.push(Block::para(&format!("분야: {}", rv.fields.join(", "))));
        }
        let mut header = vec![cellt("순번"), cellt("지원자 번호")];
        if has_name {
            header.push(cellt("이름"));
        }
        header.extend([cellt("소속"), cellt("분야"), cellt("점수")]);
        let rows = list
            .iter()
            .enumerate()
            .map(|(k, &i)| {
                let ap = &p.applicants[i];
                let mut r = vec![cellt(&(k + 1).to_string()), cellt(&ap.id)];
                if has_name {
                    r.push(cellt(&ap.name));
                }
                r.extend([cellt(&ap.org), cellt(&ap.field), cellt(&p.score[i][j].to_string())]);
                r
            })
            .collect();
        blocks.push(Block::Table(Table { align: Vec::new(), header: Some(header), rows, ..Table::default() }));
    }
    let doc = Doc { title: title.to_string(), blocks };
    hwpxwrite::write_hwpx(&doc, &Options::default())
}

fn rank_words(p: &slots::Problem, r: u32) -> String {
    if p.format == slots::Format::Checkbox { "가능한 시간".into() } else { format!("{r}지망") }
}

/// The time assignment as an `.xlsx`.
pub fn slots_xlsx(p: &slots::Problem, a: &slots::Answer, title: &str, template: &str) -> Vec<u8> {
    let mut w = WorkbookWriter::new();
    let (by, none) = slots::tally(p, &a.assign);
    let (fby, fnone) = slots::tally(p, &a.first_come);
    w.start_sheet("요약", SheetOptions::default());
    row(&mut w, &[t(title)], bold());
    row(&mut w, &[], Look::default());
    row(&mut w, &[t("신청"), n(p.names.len())], Look::default());
    row(&mut w, &[t("시간"), n(p.slots.len())], Look::default());
    row(&mut w, &[t("정원 합"), n(p.caps.iter().map(|&c| c as u64).sum::<u64>())], Look::default());
    row(&mut w, &[t("배정 못 받은 사람"), n(none)], Look::default());
    if p.format != slots::Format::Checkbox {
        for (k, c) in by.iter().enumerate() {
            row(&mut w, &[t(&format!("{}지망", k + 1)), n(c)], Look::default());
        }
    }
    row(&mut w, &[t("정책"), t(if p.policy == slots::Policy::MinUnassigned { "미배정 최소 → 1지망 최대" } else { "1지망 최대 → 미배정 최소" })], Look::default());
    row(&mut w, &[t("같은 결과가 여럿이면"), t("표에서 앞에 있는 사람(먼저 신청한 사람)에게 더 앞 지망")], Look::default());
    let fc = if p.format == slots::Format::Checkbox { String::new() } else { format!(", 1지망 {}", fby.first().copied().unwrap_or(0)) };
    row(&mut w, &[t("먼저 낸 순서대로 배정했다면"), t(&format!("배정 못 받은 사람 {fnone}{fc}"))], Look::default());
    // timetable
    w.start_sheet("시간표", head());
    row(&mut w, &[t("시간"), t("정원"), t("배정"), t("이름")], bold());
    let mut who: Vec<Vec<&str>> = vec![Vec::new(); p.slots.len()];
    for (i, s) in a.assign.iter().enumerate() {
        if let Some(s) = s {
            who[*s as usize].push(&p.names[i]);
        }
    }
    for (k, s) in p.slots.iter().enumerate() {
        row(&mut w, &[t(s), n(p.caps[k]), n(who[k].len()), t(&who[k].join(", "))], Look::default());
    }
    // per person
    w.start_sheet("개인별", head());
    row(&mut w, &[t("이름"), t("배정 시간"), t("지망"), t("안내 문구")], bold());
    for (i, name) in p.names.iter().enumerate() {
        match a.assign[i] {
            Some(s) => {
                let r = p.prefs[i].iter().find(|x| x.0 == s).map_or(0, |x| x.1);
                let slot = &p.slots[s as usize];
                row(&mut w, &[t(name), t(slot), t(&rank_words(p, r)), t(&slots::notice(template, name, slot))], Look::default());
            }
            None => row(&mut w, &[t(name), C::E, t("배정 못 받음"), C::E], warn()),
        }
    }
    w.start_sheet("배정 못 받은 사람", head());
    row(&mut w, &[t("이름"), t("신청 표 줄"), t("이유")], bold());
    for (i, name) in p.names.iter().enumerate() {
        if a.assign[i].is_none() {
            row(&mut w, &[t(name), n(p.rows[i]), t(&slots::unassigned_reason(p, i))], Look::default());
        }
    }
    let mut labels: Vec<(String, String)> = p.names.iter().map(|x| ("신청".to_string(), x.clone())).collect();
    labels.extend(p.slots.iter().map(|s| ("시간".to_string(), s.clone())));
    labels.push(("출발".into(), String::new()));
    labels.push(("도착".into(), String::new()));
    cert_sheet(&mut w, &a.sol, &labels, "시간 배정");
    zip(&w.finish())
}
