//! surveyreport gate: the three export shapes read alike, question kinds and
//! checkbox options against the generator's truth, counts recounted here
//! independently, the cross tables, the operations the page calls, the
//! reports checked by the writers' package rules and read back by `doctext`
//! (a reader that shares no code with them), phone numbers masked
//! everywhere, and the problems a user can hit.
use surveyreport::json::{Json, parse};
use surveyreport::surveystat::{self, Kind};
use surveyreport::{Format, Settings, analyze, data_of, prepare, read_book, report, run};

const CSV: &[u8] = include_bytes!("data/survey_utf8.csv");
const CP949: &[u8] = include_bytes!("data/survey_cp949.csv");
const XLSX: &[u8] = include_bytes!("data/survey.xlsx");
const TITLED: &[u8] = include_bytes!("data/survey_title_row.xlsx");

/// research/surveyreport/gen.py survey1: the phone numbers written into free answers.
const PHONES: [&str; 10] = [
    "010-2453-1240",
    "010-7030-4348",
    "010-9093-3621",
    "010-3405-1402",
    "010-5420-5962",
    "010-9598-4487",
    "010-2502-5868",
    "010-6511-3132",
    "010-2148-9243",
    "010-2303-6404",
];
const KINDS: [Kind; 15] = [
    Kind::Timestamp,
    Kind::Text,
    Kind::Text,
    Kind::Single,
    Kind::Single,
    Kind::Check,
    Kind::Check,
    Kind::Likert,
    Kind::Scale,
    Kind::Grid,
    Kind::Grid,
    Kind::Grid,
    Kind::Number,
    Kind::Single,
    Kind::Text,
];
const ACT: [&str; 5] = ["독서", "운동", "코딩", "음악", "기타(학원, 과외 등)"];
const SUP: [&str; 4] = ["급식", "방과후", "상담, 진로 지도", "동아리"];

fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let ar = zipkit::read::Archive::open(bytes).expect("zip");
    ar.entries
        .iter()
        .filter(|e| !e.is_dir())
        .map(|e| (String::from_utf8_lossy(&e.name).into_owned(), ar.extract(bytes, e, 1 << 26).expect("entry")))
        .collect()
}

fn meta(op: &str, input: &[u8], opts: &str) -> (Json, Vec<u8>) {
    let o = run(op, input, opts.as_bytes());
    (parse(&o.meta).expect("meta is JSON"), o.data)
}

fn group(by: usize) -> Settings {
    Settings {
        group: Some(by), title: "2026 학교 교육활동 만족도 조사".into(), org: "가람초등학교".into(), ..Settings::default()
    }
}

#[test]
fn reads_the_three_shapes_alike() {
    let a = read_book(CSV).unwrap();
    let b = read_book(CP949).unwrap();
    let c = read_book(XLSX).unwrap();
    assert_eq!(a.encoding, Some("utf-8"));
    assert_eq!(b.encoding, Some("cp949"));
    let (da, db, dc) = (data_of(&a, None, None).unwrap(), data_of(&b, None, None).unwrap(), data_of(&c, None, None).unwrap());
    assert_eq!(da.table.header, db.table.header);
    assert_eq!(da.table.header, dc.table.header);
    assert_eq!(da.table.rows.len(), 300);
    assert_eq!(da.table.rows, db.table.rows, "UTF-8 and CP949 CSV cell by cell");
    // the .xlsx has date cells for the timestamps and number cells for hours
    for r in 0..300 {
        for col in 1..15 {
            assert_eq!(da.table.cell(r, col), dc.table.cell(r, col), "row {r} column {col}");
        }
    }
    let t = read_book(TITLED).unwrap();
    assert_eq!(data_of(&t, None, None).unwrap().header, 1, "the title row above the header is skipped");
    // the analysis is the same whatever the shape
    let s = Settings { group: Some(3), ..Settings::default() };
    let j: Vec<String> = [CSV, CP949, XLSX]
        .iter()
        .map(|f| {
            let p = prepare(f, &s).unwrap();
            surveyreport::analysis_json(&p, &analyze(&p))
        })
        .collect();
    assert_eq!(j[0], j[1]);
    assert_eq!(j[0], j[2]);
    let p = prepare(XLSX, &s).unwrap();
    assert_eq!(p.period(), "2026-04-02 ~ 2026-04-16", "period from date cells");
    println!("surveyreport read: UTF-8 BOM CSV = CP949 CSV = .xlsx (300 respondents, 15 columns, same analysis), title row skipped");
}

#[test]
fn kinds_options_and_people() {
    let p = prepare(CSV, &Settings::default()).unwrap();
    let kinds: Vec<Kind> = p.questions.iter().map(|q| q.kind).collect();
    assert_eq!(kinds, KINDS);
    assert_eq!(p.include, [false, false, false, true, true, true, true, true, true, true, true, true, true, true, true]);
    assert!(p.personal[1].is_some() && p.personal[2].is_some(), "name and phone columns found");
    assert_eq!(p.questions[5].choices, ACT, "options with a bracketed comma, in form order");
    assert_eq!(p.questions[6].choices, SUP, "'상담, 진로 지도' joined by the follow rule");
    assert_eq!(p.questions[6].unsure, ["상담, 진로 지도"], "and marked to check");
    assert!(p.questions[5].unsure.is_empty());
    assert_eq!(p.questions[13].kind, Kind::Single, "a single choice with a comma in an option is not a checkbox");
    assert!(p.questions[13].choices.contains(&"앱(하이클래스, 클래스팅)".to_string()));
    assert_eq!(p.questions[7].choices[0], "매우 그렇다");
    assert_eq!(p.questions[7].scores[0], Some(5.0));
    assert_eq!(p.questions[8].choices, ["1", "2", "3", "4", "5"]);
    let grids: Vec<&str> = p.questions[9..12].iter().map(|q| q.grid.as_ref().unwrap().1.as_str()).collect();
    assert_eq!(grids, ["수업", "급식", "시설"]);
    println!(
        "surveyreport kinds: 15/15 columns, checkbox options learned with commas (bracket and follow rule, the latter marked), people columns left out"
    );
}

#[test]
fn counts_equal_an_independent_recount() {
    let s = group(3);
    let p = prepare(CSV, &s).unwrap();
    let a = analyze(&p);
    let t = &p.data.table;
    // checkboxes: an option is chosen when it stands between ", " separators (the truth list)
    for (col, opts) in [(5usize, &ACT[..]), (6, &SUP[..])] {
        let r = a.results.iter().find(|r| r.q == col).unwrap();
        let f = r.freq.as_ref().unwrap();
        for (k, o) in opts.iter().enumerate() {
            let want = (0..300)
                .filter(|&i| {
                    let v = format!(", {}, ", t.cell(i, col));
                    v.contains(&format!(", {o}, "))
                })
                .count();
            assert_eq!(f.counts[k], want, "{o}");
        }
        let naive_wrong = (0..300)
            .filter(|&i| !t.cell(i, col).is_empty())
            .filter(|&i| {
                let v = t.cell(i, col);
                let naive: Vec<&str> = v.split(", ").collect();
                let truth: Vec<&str> = opts.iter().copied().filter(|o| format!(", {v}, ").contains(&format!(", {o}, "))).collect();
                naive != truth
            })
            .count();
        if col == 6 {
            assert!(naive_wrong > 50, "splitting at every comma is wrong often ({naive_wrong})");
        }
    }
    let r = a.results.iter().find(|r| r.q == 5).unwrap();
    let other: Vec<&str> = r.other.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(other, ["수영 강습", "피아노 학원"], "typed 기타 answers");
    // single choices and scales: counts add up, the mean is the mean of the scores
    for col in [3usize, 4, 7, 8, 9, 13] {
        let q = &p.questions[col];
        let r = a.results.iter().find(|r| r.q == col).unwrap();
        let f = r.freq.as_ref().unwrap();
        let answered = (0..300).filter(|&i| !t.cell(i, col).is_empty()).count();
        assert_eq!(f.counts.iter().sum::<usize>(), answered, "{}", q.title);
        for (k, c) in q.choices.iter().enumerate() {
            assert_eq!(f.counts[k], (0..300).filter(|&i| t.cell(i, col) == c).count());
        }
        if let Some(st) = r.stats {
            let xs: Vec<f64> = (0..300).filter_map(|i| q.score(t.cell(i, col))).collect();
            assert!((st.mean - xs.iter().sum::<f64>() / xs.len() as f64).abs() < 1e-12);
        }
    }
    // cross tables: every group row adds up to the group's answers
    let (g, tables) = a.cross.as_ref().unwrap();
    assert_eq!(*g, 3);
    assert_eq!(tables.len(), 10, "every counted or number question but the group itself");
    for ct in tables {
        let q = &p.questions[ct.q];
        for (k, label) in ct.cross.groups.iter().enumerate() {
            let rows: Vec<usize> = (0..300).filter(|&i| t.cell(i, 3) == label && !t.cell(i, ct.q).is_empty()).collect();
            assert_eq!(ct.cross.base[k], rows.len(), "{} / {label}", q.title);
            if q.kind != Kind::Check && q.kind != Kind::Number {
                assert_eq!(
                    ct.cross.counts[k].iter().sum::<usize>(),
                    rows.len() - rows.iter().filter(|&&i| q.choice_of(t.cell(i, ct.q)).is_none()).count()
                );
            }
        }
    }
    println!(
        "surveyreport counts: checkbox options = substring recount (naive comma split wrong on many rows), typed 기타 answers, singles/scales/means, 10 cross tables add up"
    );
}

#[test]
fn small_groups_and_hiding() {
    let s = Settings { group: Some(4), ..Settings::default() };
    let (m, _) = meta("analyze", CSV, r#"{"group":4}"#);
    let tables = m.get("cross").unwrap().get("tables").unwrap().as_arr().unwrap();
    let rows = tables[0].get("rows").unwrap().as_arr().unwrap();
    let small: Vec<&str> = rows
        .iter()
        .filter(|r| r.get("small").unwrap().as_bool() == Some(true))
        .map(|r| r.get("group").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(small, ["지역 주민"], "3 respondents: 응답 적음");
    let p = prepare(CSV, &Settings { hide_small: true, ..s.clone() }).unwrap();
    let a = analyze(&p);
    let (g, tables) = a.cross.as_ref().unwrap();
    let grid = report::cross_grid(&p, *g, &tables[0], true);
    let row = grid.rows.iter().find(|r| r[0] == "지역 주민").unwrap();
    assert!(row[1..row.len() - 1].iter().all(|c| c == "-" || c.contains("응답 적음")), "{row:?}");
    let shown = prepare(CSV, &s).unwrap();
    let a2 = analyze(&shown);
    let (g2, t2) = a2.cross.as_ref().unwrap();
    let row = report::cross_grid(&shown, *g2, &t2[0], true).rows.into_iter().find(|r| r[0] == "지역 주민").unwrap();
    assert!(row.iter().any(|c| c.contains('%')) && row.iter().any(|c| c.contains("응답 적음")));
    println!("surveyreport small groups: 지역 주민 (3) marked 응답 적음; numbers hidden on request");
}

#[test]
fn pasted_options_and_forced_kinds() {
    // the user pastes the form's list for question 4 (without 동아리): 동아리 goes to 기타 응답
    let o =
        r#"{"columns":[{},{},{},{},{},{},{"choices":["급식","방과후","상담, 진로 지도"]},{"reverse":true},{},{},{},{},{"kind":"text"}]}"#;
    let (m, _) = meta("analyze", CSV, o);
    let qs = m.get("questions").unwrap().as_arr().unwrap();
    let q4 = qs.iter().find(|q| q.get("column").unwrap().as_usize() == Some(6)).unwrap();
    let labels: Vec<&str> = q4.get("rows").unwrap().as_arr().unwrap().iter().map(|r| r.get("label").unwrap().as_str().unwrap()).collect();
    assert_eq!(labels, ["급식", "방과후", "상담, 진로 지도"]);
    let other = q4.get("other").unwrap().as_arr().unwrap();
    assert_eq!(other[0].get("label").unwrap().as_str(), Some("동아리"));
    let q5 = qs.iter().find(|q| q.get("column").unwrap().as_usize() == Some(7)).unwrap();
    let first = &q5.get("rows").unwrap().as_arr().unwrap()[0];
    assert_eq!(first.get("score").unwrap().as_f64(), Some(1.0), "reversed scale: 매우 그렇다 = 1");
    let q8 = qs.iter().find(|q| q.get("column").unwrap().as_usize() == Some(12)).unwrap();
    assert_eq!(q8.get("kind").unwrap().as_str(), Some("text"));
    let (m, _) = meta("inspect", CSV, o);
    let cols = m.get("questions").unwrap().as_arr().unwrap();
    assert_eq!(cols[6].get("given").unwrap().as_bool(), Some(true));
    assert_eq!(cols[12].get("forced").unwrap().as_bool(), Some(true));
    println!("surveyreport options: pasted list wins (missing option -> 기타 응답), reversed scale, forced kind");
}

#[test]
fn reports_mask_phones_and_read_back() {
    let s = group(3);
    let p = prepare(CSV, &s).unwrap();
    let a = analyze(&p);
    assert!(a.masked >= 10, "masked {}", a.masked);
    let j = report::doc_json(&p, &a);
    let hd = hwpxwrite::json::doc_from_json(j.as_bytes()).unwrap();
    assert_eq!(hwpxwrite::check::check(&hwpxwrite::write(&hd, &hwpxwrite::Options::report())), Vec::<String>::new());
    let dd = docxwrite::json::doc_from_json(j.as_bytes()).unwrap();
    assert_eq!(docxwrite::check::check(&docxwrite::write(&dd, &docxwrite::Options::report())), Vec::<String>::new());
    let opts = r#"{"group":3,"title":"2026 학교 교육활동 만족도 조사","org":"가람초등학교","texts":"all"}"#;
    for f in [Format::Hwpx, Format::Docx, Format::Xlsx] {
        let (m, bytes) = meta("report", CSV, &opts.replace('}', &format!(r#","format":"{}"}}"#, f.ext())));
        assert!(m.get("error").is_none(), "{m:?}");
        let raw: String = unzip(&bytes).iter().map(|(_, d)| String::from_utf8_lossy(d).into_owned()).collect();
        for ph in PHONES {
            let tail = &ph[9..];
            assert!(!raw.contains(ph), "{ph} in the {} report", f.ext());
            assert!(raw.contains(&format!("010-****-{tail}")), "{ph} masked in the {} report (all answers)", f.ext());
        }
        if f == Format::Xlsx {
            continue;
        }
        let mut parts = doctext::Parts::new();
        let entries = unzip(&bytes);
        for (name, data) in &entries {
            parts.insert(name, data);
        }
        let kind = doctext::detect(&parts).expect("known format");
        let text = doctext::plain(&doctext::extract(&parts, kind).expect("readable"));
        for want in [
            "2026 학교 교육활동 만족도 조사",
            "가람초등학교",
            "관심 있는 활동을 모두 고르세요",
            "기타(학원, 과외 등)",
            "상담, 진로 지도",
            "교차 분석",
            "152",
            "53.0",
            "■■■■■",
        ] {
            assert!(text.contains(want), "{want} missing from the {} report", f.ext());
        }
    }
    // the page's bytes are the CLI's: run() and report::write agree
    let w = report::write(&p, &a, Format::Docx).unwrap();
    let (_, same) = meta("report", CSV, r#"{"group":3,"title":"2026 학교 교육활동 만족도 조사","org":"가람초등학교","format":"docx"}"#);
    assert_eq!(w, same);
    println!(
        "surveyreport reports: .hwpx/.docx pass the writers' package checks and read back by doctext, .xlsx; 10/10 phone numbers masked in all three ({} items)",
        a.masked
    );
}

#[test]
fn workbook_reads_back() {
    let p = prepare(XLSX, &group(3)).unwrap();
    let a = analyze(&p);
    let bytes = report::write(&p, &a, Format::Xlsx).unwrap();
    let book = read_book(&bytes).unwrap();
    let names: Vec<&str> = book.sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names.first(), Some(&"요약"));
    assert!(names.contains(&"교차표") && names.last() == Some(&"원자료"));
    assert_eq!(names.len(), 1 + 10 + 2, "a sheet per item (the grid is one)");
    let q1 = &book.sheets[1].grid;
    assert_eq!(q1[0][0], "1. 학년");
    let i = q1.iter().position(|r| r.first().map(String::as_str) == Some("보기")).unwrap();
    assert_eq!(q1[i + 1][..3], ["1학년", "152", "53"], "{:?}", q1[i + 1]);
    let raw = &book.sheets.last().unwrap().grid;
    assert_eq!(raw.len(), 301);
    assert!(!raw[0].iter().any(|h| h == "이름" || h == "연락처"), "people columns left out");
    println!("surveyreport workbook: 요약, 10 question sheets, 교차표, 원자료 (300 rows, no name or phone column) read back by xlsxread");
}

#[test]
fn rounding_is_fixed() {
    assert_eq!(surveystat::pct(1, 8), "12.5");
    assert_eq!(surveystat::pct(5, 8), "62.5");
    assert_eq!(surveystat::pct(1, 16), "6.3", "6.25 goes up, not to even");
    assert_eq!(surveystat::round_half_up(3.845, 2), "3.85");
    assert_eq!(surveystat::round_half_up(2.675, 2), "2.68", "2.675 is 2.67499… in binary and still goes up");
    assert_eq!(report::bar("53.0"), "■■■■■");
    assert_eq!(report::bar("55.0"), "■■■■■■");
    assert_eq!(report::bar("4.9"), "");
    assert_eq!(report::bare_title("3. 만족도"), "만족도");
    assert_eq!(report::bare_title("2026 학교"), "2026 학교");
    println!("surveyreport rounding: half up on the shortest decimal (6.25 -> 6.3, 2.675 -> 2.68), bars per 10%");
}

#[test]
fn problems_are_reported() {
    let (m, _) = meta("inspect", b"", "{}");
    assert_eq!(m.get("error").unwrap().as_str(), Some("empty"));
    let mut xls = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    xls.resize(512, 0);
    let (m, _) = meta("inspect", &xls, "{}");
    assert_eq!(m.get("error").unwrap().as_str(), Some("xls"));
    assert!(m.get("message").unwrap().as_str().unwrap().contains(".xlsx"));
    let (m, _) = meta("analyze", CSV, r#"{"group":99}"#);
    assert_eq!(m.get("error").unwrap().as_str(), Some("input"));
    let (m, _) = meta("analyze", CSV, r#"{"columns":[{"kind":"nope"}]}"#);
    assert_eq!(m.get("error").unwrap().as_str(), Some("input"));
    let (m, _) = meta("nope", CSV, "{}");
    assert!(m.get("error").is_some());
    let (m, _) = meta("analyze", CSV, "{bad json");
    assert!(m.get("error").is_some());
    let mut broken = XLSX.to_vec();
    broken.truncate(2000);
    let (m, _) = meta("inspect", &broken, "{}");
    assert!(m.get("error").is_some());
    let (m, _) = meta("inspect", "제목만,있음\n".as_bytes(), "{}");
    assert_eq!(m.get("error").unwrap().as_str(), Some("no_rows"));
    // a checkbox group cannot group: no cross table, no error
    let (m, _) = meta("analyze", CSV, r#"{"group":5}"#);
    assert!(m.get("cross").is_some_and(|c| *c == Json::Null));
    println!(
        "surveyreport problems: empty file, old .xls (save as .xlsx), bad group, bad kind, bad options, broken zip, header only, checkbox group ignored"
    );
}
