//! Files to take away: the Excel workbook (summary with the four methods, every student,
//! every club, the certificate, one sheet per club), the Hangul roster (one page per club) and
//! a CSV of the results. Same input, same bytes: nothing in them depends on the clock.

use hwpxwrite::{Block, Doc, Inline, Options, Table};
use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter, sheet_name};

use crate::assign::{self, Answer, policy_words, priority_words, rank, rank_words};
use crate::survey::Problem;

/// Sheet names the result workbook always has (the checker looks for them).
pub const SUMMARY: &str = "요약";
/// Every student.
pub const STUDENTS: &str = "학생별 결과";
/// Every club.
pub const CLUBS: &str = "동아리별 인원";
/// The certificate.
pub const CERT: &str = "증명서";
/// Characters of certificate JSON per cell (Excel holds 32,767).
pub const CHUNK: usize = 30_000;

/// The note on strategy, in the summary and on the page.
pub const STRATEGY: &str = "안내: 학생이 진짜 바라는 순서 대신 '붙을 만한 곳'을 1지망에 쓰면 결과가 달라질 수 있어요. 최적 정책과 '1지망 추첨 후 남은 자리' 방식 모두 그래요. 거짓 지망으로 이득을 볼 수 없는 방식은 '추첨 순서대로 고르기'예요.";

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

fn red() -> Look {
    Look { fill: Fill::Removed, ..Look::default() }
}

fn red_bold() -> Look {
    Look { fill: Fill::Removed, bold: true, ..Look::default() }
}

fn head(text_columns: Vec<usize>) -> SheetOptions {
    SheetOptions { header_rows: 1, autofilter: true, text_columns }
}

fn zip(pkg: &ooxml::Package) -> Vec<u8> {
    let mut z = zipkit::write::Writer::new();
    let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(6), ..Default::default() };
    for part in &pkg.parts {
        z.add_file(part.name.as_bytes(), &part.data, &fo).expect("workbook parts have short names");
    }
    z.finish(b"")
}

fn units(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

fn cut_units(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut u = 0;
    for c in s.chars() {
        if u + c.len_utf16() > max {
            break;
        }
        u += c.len_utf16();
        out.push(c);
    }
    out
}

/// The sheet name of each club, as the workbook writer will name it: Excel's rules, then
/// ` (2)`, ` (3)` for a name already taken (case-insensitively, the four fixed sheets first).
pub fn club_sheets(p: &Problem) -> Vec<String> {
    let mut taken: Vec<String> = [SUMMARY, STUDENTS, CLUBS, CERT].iter().map(|s| s.to_lowercase()).collect();
    let mut out = Vec::new();
    for pl in &p.places {
        let clean = sheet_name(&pl.name);
        let mut name = clean.clone();
        let mut k = 2;
        while taken.contains(&name.to_lowercase()) {
            let suffix = format!(" ({k})");
            name = format!("{}{suffix}", cut_units(&clean, 31 - units(&suffix)));
            k += 1;
        }
        taken.push(name.to_lowercase());
        out.push(name);
    }
    out
}

fn student_cells(p: &Problem, i: usize) -> Vec<C> {
    let s = &p.survey.students[i];
    let mut r = vec![n(i + 1)];
    if has_id(p) {
        r.push(t(&s.id));
    }
    r.push(t(&s.name));
    if has_grade(p) {
        r.push(s.grade.map_or(C::E, n));
    }
    r
}

fn has_id(p: &Problem) -> bool {
    p.survey.students.iter().any(|s| !s.id.is_empty())
}

fn has_grade(p: &Problem) -> bool {
    p.survey.students.iter().any(|s| s.grade.is_some())
}

fn student_head(p: &Problem) -> Vec<C> {
    let mut h = vec![t("순번")];
    if has_id(p) {
        h.push(t("학번"));
    }
    h.push(t("이름"));
    if has_grade(p) {
        h.push(t("학년"));
    }
    h
}

/// The result workbook.
pub fn xlsx(p: &Problem, a: &Answer) -> Vec<u8> {
    let mut w = WorkbookWriter::new();
    let k = p.survey.k.max(1);
    let (pname, pwords) = policy_words(p.inst.policy);
    let load = assign::loads(p, &a.out.assign);
    // summary
    w.start_sheet(SUMMARY, SheetOptions::default());
    row(&mut w, &[t(&p.title)], bold());
    row(&mut w, &[t(&format!("정책 '{pname}': {pwords}. 이 정책에서 가장 좋은 배정이에요 (증명서 시트로 누구나 확인할 수 있어요)."))], Look::default());
    row(&mut w, &[], Look::default());
    let seats: u64 = p.places.iter().map(|x| u64::from(x.cap)).sum();
    let lines: Vec<(&str, C)> = vec![
        ("학생", n(p.survey.students.len())),
        ("동아리", n(p.places.len())),
        ("정원 합", n(seats)),
        ("정책", t(pname)),
        ("공개 시드", t(&p.seed)),
        ("시드 SHA-256", t(&assign::hex(&p.seed_sha256))),
        ("고정 배정", n(p.fixed)),
        ("작년 동아리 제외", n(p.forbid)),
        ("학년 우선", if p.priority.is_empty() { t("없음") } else { t(&priority_words(&p.priority)) }),
    ];
    for (key, v) in lines {
        row(&mut w, &[t(key), v], Look::default());
    }
    row(&mut w, &[], Look::default());
    let mut h = vec![t("방식")];
    for r in 1..=k {
        h.push(t(&format!("{r}지망")));
    }
    h.extend([t("고정"), t("미배정")]);
    row(&mut w, &h, bold());
    for m in &a.methods {
        let chosen = m.id == p.inst.policy.name();
        let mut r = vec![t(&if chosen { format!("{} (이 결과)", m.label) } else { m.label.to_string() })];
        for x in 0..k {
            r.push(n(m.summary.by_rank.get(x).copied().unwrap_or(0)));
        }
        r.extend([n(m.summary.fixed), n(m.summary.unassigned)]);
        row(&mut w, &r, if chosen { bold() } else { Look::default() });
    }
    row(&mut w, &[], Look::default());
    let none: Vec<usize> = (0..p.survey.students.len()).filter(|&i| a.out.assign[i].is_empty()).collect();
    if !none.is_empty() {
        row(&mut w, &[t(&format!("배정되지 않은 학생 {}명", none.len()))], red_bold());
        row(&mut w, &[t("순번"), t("학생"), t("지망"), t("이유"), t("남은 자리")], red_bold());
        for &i in &none {
            let s = &p.survey.students[i];
            let open = assign::open_for(p, i, &load)
                .iter()
                .map(|(j, l)| format!("{} {l}자리", p.places[*j].name))
                .collect::<Vec<_>>()
                .join(", ");
            row(&mut w, &[n(i + 1), t(&s.label()), t(&s.choices.join(", ")), t(&assign::why_unassigned(p, i)), t(if open.is_empty() { "없음" } else { &open })], red());
        }
        row(&mut w, &[], Look::default());
    }
    row(&mut w, &[t(STRATEGY)], Look::default());
    for note in &p.notes {
        row(&mut w, &[t(&format!("참고: {note}"))], Look::default());
    }
    // every student
    let mut h = student_head(p);
    let first_choice = h.len();
    for r in 1..=k {
        h.push(t(&format!("{r}지망")));
    }
    h.extend([t("배정"), t("지망"), t("추첨 순번")]);
    let text_cols: Vec<usize> = if has_id(p) { vec![1] } else { Vec::new() };
    w.start_sheet(STUDENTS, head(text_cols.clone()));
    row(&mut w, &h, bold());
    let mut pos = vec![0usize; p.draw.len()];
    for (r, &i) in p.draw.iter().enumerate() {
        pos[i as usize] = r + 1;
    }
    for (i, s) in p.survey.students.iter().enumerate() {
        let mut r = student_cells(p, i);
        debug_assert_eq!(r.len(), first_choice);
        for x in 0..k {
            r.push(s.choices.get(x).map_or(C::E, |c| t(c)));
        }
        let club = a.out.assign[i].first().map(|&j| p.places[j as usize].name.clone());
        r.push(club.as_deref().map_or(C::E, t));
        r.push(t(&rank_words(rank(p, i, &a.out.assign))));
        r.push(n(pos[i]));
        row(&mut w, &r, if club.is_none() { red() } else { Look::default() });
    }
    // every club
    let sheets = club_sheets(p);
    w.start_sheet(CLUBS, head(Vec::new()));
    row(&mut w, &[t("동아리"), t("정원"), t("배정"), t("남은 자리"), t("1지망"), t("전체 지망"), t("시트")], bold());
    for (j, pl) in p.places.iter().enumerate() {
        row(&mut w, &[t(&pl.name), n(pl.cap), n(load[j]), n(pl.cap.saturating_sub(load[j])), n(pl.first), n(pl.total), t(&sheets[j])], Look::default());
    }
    // the certificate
    w.start_sheet(CERT, SheetOptions::default());
    row(&mut w, &[t("최적 증명서 (choicealloc/1)")], bold());
    row(&mut w, &[t("이 배정이 같은 조건(정원, 지망, 고정, 작년 동아리, 학년 우선, 추첨)에서 정책에 맞는 가장 좋은 배정이라는 증명이에요.")], Look::default());
    row(&mut w, &[t("확인하는 법: 동아리 배정 프로그램의 '이 배정이 최선인지 확인'에 이 파일을 넣거나, 명령줄 clubassign verify. 배정기 없이 아래 수(포텐셜)로 남은 길마다 '비용 + 출발 포텐셜 − 도착 포텐셜 ≥ 0'인지 봐요.")], Look::default());
    row(&mut w, &[t("학생 줄을 옮기거나 지우면 '바뀐 결과'로 나와요. 정렬·필터는 괜찮아요 (순번으로 맞춰요).")], Look::default());
    row(&mut w, &[], Look::default());
    row(&mut w, &[t("형식"), t("clubassign/1")], Look::default());
    row(&mut w, &[t("정책"), t(p.inst.policy.name())], Look::default());
    row(&mut w, &[t("공개 시드"), t(&p.seed)], Look::default());
    row(&mut w, &[t("시드 SHA-256"), t(&assign::hex(&p.seed_sha256))], Look::default());
    row(&mut w, &[t("비용"), t(&a.out.cost.to_string())], Look::default());
    row(&mut w, &[], Look::default());
    row(&mut w, &[t("조각"), t("증명서 JSON")], bold());
    for (x, chunk) in a.cert.as_bytes().chunks(CHUNK).enumerate() {
        row(&mut w, &[t(&format!("조각 {}", x + 1)), t(std::str::from_utf8(chunk).unwrap_or(""))], Look::default());
    }
    // one sheet per club
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); p.places.len()];
    for (i, a) in a.out.assign.iter().enumerate() {
        if let Some(&j) = a.first() {
            members[j as usize].push(i);
        }
    }
    for (j, list) in members.iter().enumerate() {
        let mut h = student_head(p);
        h.push(t("지망"));
        w.start_sheet(&sheets[j], head(if has_id(p) { vec![1] } else { Vec::new() }));
        row(&mut w, &h, bold());
        for &i in list {
            let mut r = student_cells(p, i);
            r.push(t(&rank_words(rank(p, i, &a.out.assign))));
            row(&mut w, &r, Look::default());
        }
    }
    zip(&w.finish())
}

fn cellt(s: &str) -> Vec<Inline> {
    vec![Inline::text(s)]
}

/// One page per club: the members, as a Hangul `.hwpx`.
pub fn hwpx(p: &Problem, a: &Answer) -> Vec<u8> {
    let (pname, _) = policy_words(p.inst.policy);
    let mut blocks = vec![
        Block::heading(1, &p.title),
        Block::para(&format!("정책: {pname} · 공개 시드: {} · 학생 {}명, 동아리 {}곳", if p.seed.is_empty() { "(없음)" } else { &p.seed }, p.survey.students.len(), p.places.len())),
    ];
    let load = assign::loads(p, &a.out.assign);
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); p.places.len()];
    for (i, x) in a.out.assign.iter().enumerate() {
        if let Some(&j) = x.first() {
            members[j as usize].push(i);
        }
    }
    let header = || {
        let mut h = vec![cellt("순")];
        if has_id(p) {
            h.push(cellt("학번"));
        }
        h.push(cellt("이름"));
        if has_grade(p) {
            h.push(cellt("학년"));
        }
        h.push(cellt("지망"));
        h
    };
    for (j, list) in members.iter().enumerate() {
        blocks.push(Block::PageBreak);
        let pl = &p.places[j];
        blocks.push(Block::heading(2, &format!("{} · {}명 (정원 {}명)", pl.name, load[j], pl.cap)));
        if list.is_empty() {
            blocks.push(Block::para("배정된 학생이 없어요."));
            continue;
        }
        let rows = list
            .iter()
            .enumerate()
            .map(|(x, &i)| {
                let s = &p.survey.students[i];
                let mut r = vec![cellt(&(x + 1).to_string())];
                if has_id(p) {
                    r.push(cellt(&s.id));
                }
                r.push(cellt(&s.name));
                if has_grade(p) {
                    r.push(cellt(&s.grade.map_or(String::new(), |g| g.to_string())));
                }
                r.push(cellt(&rank_words(rank(p, i, &a.out.assign))));
                r
            })
            .collect();
        blocks.push(Block::Table(Table { align: Vec::new(), header: Some(header()), rows, ..Table::default() }));
    }
    let none: Vec<usize> = (0..p.survey.students.len()).filter(|&i| a.out.assign[i].is_empty()).collect();
    if !none.is_empty() {
        blocks.push(Block::PageBreak);
        blocks.push(Block::heading(2, &format!("배정되지 않은 학생 · {}명", none.len())));
        let rows = none
            .iter()
            .map(|&i| {
                let s = &p.survey.students[i];
                vec![cellt(&s.label()), cellt(&s.choices.join(", ")), cellt(&assign::why_unassigned(p, i))]
            })
            .collect();
        blocks.push(Block::Table(Table {
            align: Vec::new(),
            header: Some(vec![cellt("학생"), cellt("지망"), cellt("이유")]),
            rows,
            ..Table::default()
        }));
    }
    let doc = Doc { title: p.title.clone(), blocks };
    hwpxwrite::write_hwpx(&doc, &Options::default())
}

fn csv_cell(out: &mut String, s: &str) {
    if s.contains([',', '"', '\n', '\r']) || s.starts_with([' ', '=', '+', '-', '@']) {
        out.push('"');
        out.push_str(&s.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(s);
    }
}

/// The results as CSV (UTF-8 with a byte order mark, CR LF, for Excel): 순번, 학번, 이름,
/// 학년, 배정, 지망.
pub fn csv(p: &Problem, a: &Answer) -> Vec<u8> {
    let mut o = String::from("\u{feff}순번");
    if has_id(p) {
        o.push_str(",학번");
    }
    o.push_str(",이름");
    if has_grade(p) {
        o.push_str(",학년");
    }
    o.push_str(",배정,지망\r\n");
    for (i, s) in p.survey.students.iter().enumerate() {
        o.push_str(&(i + 1).to_string());
        if has_id(p) {
            o.push(',');
            csv_cell(&mut o, &s.id);
        }
        o.push(',');
        csv_cell(&mut o, &s.name);
        if has_grade(p) {
            o.push(',');
            o.push_str(&s.grade.map_or(String::new(), |g| g.to_string()));
        }
        o.push(',');
        if let Some(&j) = a.out.assign[i].first() {
            csv_cell(&mut o, &p.places[j as usize].name);
        }
        o.push(',');
        o.push_str(&rank_words(rank(p, i, &a.out.assign)));
        o.push_str("\r\n");
    }
    o.into_bytes()
}
