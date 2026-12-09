//! pseudocheck gate: reading, role suggestions, the operations the page
//! calls, the processed workbook read back by `xlsxread`, the reports checked
//! by the writers' package rules and read back by `doctext` (a reader that
//! shares no code with them).
use pseudocheck::json::{Json, parse};
use pseudocheck::kanon::{self, Suppress};
use pseudocheck::{H, Plan, RoleSpec, data_of, peek_cell, prepare, read_book, report, run, suggest};

const XLSX: &[u8] = include_bytes!("data/records.xlsx");
const CSV: &[u8] = include_bytes!("data/records_cp949.csv");

fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let ar = zipkit::read::Archive::open(bytes).expect("zip");
    ar.entries
        .iter()
        .filter(|e| !e.is_dir())
        .map(|e| (String::from_utf8_lossy(&e.name).into_owned(), ar.extract(bytes, e, 1 << 26).expect("entry")))
        .collect()
}

fn plan(k: usize, l: Option<usize>) -> Plan {
    Plan { ref_date: Some((2026, 12, 1)), k, l, ..Plan::default() }
}

fn meta(op: &str, input: &[u8], opts: &str) -> (Json, Vec<u8>) {
    let o = run(op, input, opts.as_bytes());
    (parse(&o.meta).expect("meta is JSON"), o.data)
}

#[test]
fn reads_both_files_alike() {
    let a = read_book(XLSX).unwrap();
    let b = read_book(CSV).unwrap();
    assert_eq!(b.encoding, Some("cp949"));
    let da = data_of(&a, None, None).unwrap();
    let db = data_of(&b, None, None).unwrap();
    assert_eq!(da.header, 1, "the title row above the header is skipped");
    assert_eq!(db.header, 0);
    assert_eq!(da.names, ["이름", "주민등록번호", "휴대전화", "생년월일", "성별", "주소", "진료일", "진단명"]);
    assert_eq!(da.names, db.names);
    assert_eq!(da.rows, 300);
    assert_eq!(db.rows, 300);
    // the same people: names, sex, address and diagnosis cells are equal
    for c in [0, 4, 5, 7] {
        assert_eq!(da.cols[c], db.cols[c], "column {c}");
    }
    // dates are spelled differently but read the same
    for c in [3, 6] {
        for (x, y) in da.cols[c].iter().zip(&db.cols[c]) {
            assert_eq!(kanon::parse_date(x), kanon::parse_date(y), "{x} / {y}");
            assert!(kanon::parse_date(x).is_some(), "{x}");
        }
    }
    println!("pseudocheck read: .xlsx (title row, date cells and text dates) = CP949 CSV, 300 people, 8 columns");
}

#[test]
fn suggests_roles() {
    let d = data_of(&read_book(XLSX).unwrap(), None, None).unwrap();
    let roles: Vec<RoleSpec> = (0..d.names.len()).map(|c| suggest(&d.names[c], &d.cols[c]).role).collect();
    assert_eq!(
        roles,
        [
            RoleSpec::Identifier,
            RoleSpec::Identifier,
            RoleSpec::Identifier,
            RoleSpec::Quasi(H::Birth),
            RoleSpec::Quasi(H::Keep),
            RoleSpec::Quasi(H::Region),
            RoleSpec::Quasi(H::Date),
            RoleSpec::Sensitive
        ]
    );
    // by values alone, under headers that say nothing
    let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(suggest("A", &v(&["홍길동님", "김철수님"])).role, RoleSpec::Identifier);
    assert_eq!(suggest("연락", &v(&["010-1234-5678", "010-2345-6789", "02-123-4567"])).role, RoleSpec::Identifier);
    assert_eq!(suggest("B", &v(&["2025-01-02", "2025.3.4"])).role, RoleSpec::Quasi(H::Date));
    assert_eq!(suggest("거주지", &v(&["서울 종로구"])).role, RoleSpec::Quasi(H::Region));
    assert_eq!(suggest("진단명", &v(&["J20"])).role, RoleSpec::Sensitive);
    assert_eq!(suggest("비고", &v(&["메모"])).role, RoleSpec::Other);
    assert_eq!(peek_cell("홍길동"), "홍**");
    assert_eq!(peek_cell("010-1234-5678"), "010-*********");
    assert_eq!(peek_cell("남"), "남");
    println!("pseudocheck roles: identifiers, birth date, sex, address, visit date, diagnosis suggested from headers and kpii shapes");
}

#[test]
fn operations_agree_and_outputs_read_back() {
    let opts = r#"{"ref_date":"2026-12-01","k":5,"l":2,"suppress":0.05}"#;
    let (ins, _) = meta("inspect", XLSX, "{}");
    assert_eq!(ins.get("file").unwrap().get("rows").unwrap().as_usize(), Some(300));
    let cols = ins.get("columns").unwrap().as_arr().unwrap();
    assert_eq!(cols[3].get("hier").unwrap().as_str(), Some("birth"));
    // header choices show header-like rows only
    let top = ins.get("file").unwrap().get("top").unwrap().as_arr().unwrap();
    assert!(top[1].as_arr().is_some() && top[2] == Json::Null);
    // samples are mostly hidden
    assert!(cols[0].get("sample").unwrap().as_arr().unwrap().iter().all(|s| s.as_str().unwrap().contains('*')));

    let (risk, _) = meta("risk", XLSX, opts);
    let r = risk.get("risk").unwrap();
    assert_eq!(r.get("rows").unwrap().as_usize(), Some(300));
    assert!(r.get("unique").unwrap().as_usize().unwrap() > 250);
    // every spelling of the official 시군구 (old 시도 names, 일반구, "종로구(서울)") is read
    assert_eq!(risk.get("unknown").unwrap().as_arr().unwrap().len(), 0);
    let top = risk.get("risky").unwrap().get("top").unwrap().as_arr().unwrap();
    assert!(!top.is_empty() && top.len() <= 10);
    // the riskiest groups are shown one level up: no exact age, no 시군구
    for g in top {
        let key = g.get("key").unwrap().as_arr().unwrap();
        assert!(key[0].as_str().unwrap().contains('-') || key[0].as_str().unwrap().contains("이상"), "{key:?}");
        assert!(!key[2].as_str().unwrap().contains(' '), "{key:?}");
    }

    let (s, _) = meta("search", XLSX, opts);
    let (s2, _) = meta("search", CSV, opts);
    assert_eq!(s, s2, ".xlsx and CP949 CSV give the same candidates");
    let cands = s.get("candidates").unwrap().as_arr().unwrap();
    assert!(!cands.is_empty());
    // CLI path = page path: the engine's own search
    let p = prepare(XLSX, &plan(5, Some(2)).with_suppress(0.05)).unwrap();
    let direct = kanon::search(&p.cols, &p.search_options());
    assert_eq!(direct.len(), cands.len());
    for (c, j) in direct.iter().zip(cands) {
        let n: Vec<u8> = j.get("node").unwrap().as_arr().unwrap().iter().map(|v| v.as_usize().unwrap() as u8).collect();
        assert_eq!(c.node, n);
        assert_eq!(Some(c.suppressed), j.get("suppressed").unwrap().as_usize());
    }

    let node = format!("{:?}", direct[0].node).replace(' ', "");
    let chosen = format!(r#"{{"ref_date":"2026-12-01","k":5,"l":2,"suppress":0.05,"node":{node}}}"#);
    let (pv, _) = meta("preview", XLSX, &chosen);
    assert_eq!(pv.get("rows").unwrap().as_arr().unwrap().len(), 5);
    let bands: usize = pv.get("bands").unwrap().as_arr().unwrap().iter().map(|b| b.get("people").unwrap().as_usize().unwrap()).sum();
    let removed = pv.get("removed").unwrap().as_usize().unwrap();
    assert_eq!(bands + removed, 300);

    // processed workbook, read back with xlsxread
    let (xm, xlsx) = meta("xlsx", XLSX, &chosen);
    let rows_written = xm.get("rows").unwrap().as_usize().unwrap();
    assert_eq!(rows_written + removed, 300);
    let book = read_book(&xlsx).unwrap();
    assert_eq!(book.sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["자료", "처리 내역"]);
    let data = &book.sheets[0].grid;
    assert_eq!(data.len(), rows_written + 1);
    assert!(!data[0].iter().any(|h| h == "이름" || h == "주민등록번호" || h == "휴대전화"));
    let mut classes = std::collections::HashMap::<Vec<String>, (usize, std::collections::HashSet<String>)>::new();
    for r in &data[1..] {
        let e = classes.entry(r[0..4].to_vec()).or_default();
        e.0 += 1;
        e.1.insert(r[4].clone());
    }
    assert!(classes.values().all(|(n, d)| *n >= 5 && d.len() >= 2), "every class >= k and >= l");
    let items: std::collections::HashMap<&str, &str> =
        book.sheets[1].grid.iter().filter(|r| r.len() >= 2).map(|r| (r[0].as_str(), r[1].as_str())).collect();
    assert_eq!(items["원본 행 수"], "300");
    assert_eq!(items["지운 행 수"], removed.to_string());
    assert_eq!(items["남은 행 수"], rows_written.to_string());
    assert_eq!(items["기준일 (생년월일→나이)"], "2026-12-01");

    // reports: package rules of the writers, then read back by doctext
    let mut p = prepare(XLSX, &plan(5, Some(2)).with_suppress(0.05)).unwrap();
    p.plan.node = Some(direct[0].node.clone());
    let j = report::review_json(&p).unwrap();
    let hd = hwpxwrite::json::doc_from_json(j.as_bytes()).unwrap();
    assert!(hwpxwrite::check::check(&hwpxwrite::write(&hd, &hwpxwrite::Options::report())).is_empty());
    let dd = docxwrite::json::doc_from_json(j.as_bytes()).unwrap();
    assert!(docxwrite::check::check(&docxwrite::write(&dd, &docxwrite::Options::report())).is_empty());
    for docx in [false, true] {
        let bytes = report::review(&p, docx).unwrap();
        let (m, same) = meta("report", XLSX, &chosen.replace('}', if docx { r#","format":"docx"}"# } else { "}" }));
        assert_eq!(same, bytes, "the page's report = the CLI's");
        assert!(m.get("bytes").is_some());
        let mut parts = doctext::Parts::new();
        let entries = unzip(&bytes);
        for (name, data) in &entries {
            parts.insert(name, data);
        }
        let kind = doctext::detect(&parts).expect("known format");
        let text = doctext::plain(&doctext::extract(&parts, kind).expect("readable"));
        for want in ["가명처리 검토 자료", "처리 목적", "지운 행 수", "다른 자료와 결합", "혼자인 사람", &rows_written.to_string()]
        {
            assert!(text.contains(want), "{want} missing from the {} report", if docx { "docx" } else { "hwpx" });
        }
        assert!(!text.contains("적정하") && !text.contains("부적정"), "no verdict");
    }
    println!(
        "pseudocheck ops: inspect, risk, search (.xlsx = CSV = engine), preview, xlsx ({} rows read back: every class >= 5 and l >= 2, 처리 내역 counts), hwpx and docx reports (package checks, doctext read-back, no verdict)",
        rows_written
    );
}

#[test]
fn star_mode_keeps_rows() {
    let mut p = prepare(XLSX, &plan(5, None).with_suppress(0.05)).unwrap();
    let c = kanon::search(&p.cols, &p.search_options());
    let n = c.iter().find(|c| c.suppressed > 0).expect("a node that suppresses").node.clone();
    p.plan.node = Some(n.clone());
    p.plan.mode = Suppress::Star;
    let s = report::summary(&p).unwrap();
    assert_eq!(s.table.rows.len(), 300);
    let starred = s.table.rows.iter().filter(|r| r[0..4].iter().all(|v| v == "*")).count();
    assert!(starred >= s.table.removed.len());
    println!("pseudocheck star: {} rows of small classes kept with every quasi value *", s.table.removed.len());
}

#[test]
fn problems_are_reported() {
    let (m, _) = meta("risk", b"", "{}");
    assert_eq!(m.get("error").unwrap().as_str(), Some("empty"));
    let mut xls = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    xls.resize(512, 0);
    let (m, _) = meta("inspect", &xls, "{}");
    assert_eq!(m.get("error").unwrap().as_str(), Some("xls"));
    let (m, _) = meta("risk", XLSX, r#"{"columns":[{},{},{},{"role":"qi","hier":"birth"}]}"#);
    assert_eq!(m.get("error").unwrap().as_str(), Some("input"), "a birth column needs a reference date");
    let (m, _) = meta("preview", XLSX, r#"{"ref_date":"2026-12-01","node":[9,9,9,9]}"#);
    assert_eq!(m.get("error").unwrap().as_str(), Some("input"));
    let (m, _) = meta("nope", XLSX, "{}");
    assert!(m.get("error").is_some());
    let (m, _) = meta("risk", XLSX, "{bad json");
    assert!(m.get("error").is_some());
    // a broken zip
    let mut broken = XLSX.to_vec();
    broken.truncate(2000);
    let (m, _) = meta("inspect", &broken, "{}");
    assert!(m.get("error").is_some());
    // unread values are reported, not hidden ("중구" is in several 시도)
    let csv = "나이,성별,주소,진단\n34,남,서울 종로구,A\n35,여,해외,B\n36,남,중구,A\n".as_bytes();
    let (m, _) = meta("risk", csv, "{}");
    let un = m.get("unknown").unwrap().as_arr().unwrap();
    assert_eq!(un.len(), 1);
    assert_eq!(un[0].get("what").unwrap().as_str(), Some("지역"));
    assert_eq!(un[0].get("count").unwrap().as_usize(), Some(2));
    // a lattice too large to search is said so, not "no candidate"
    let mut wide = (1..=10).map(|i| format!("방문일{i}")).collect::<Vec<_>>().join(",") + "\n";
    for d in 1..=6 {
        wide += &(0..10).map(|i| format!("2025-0{}-0{d}", 1 + i % 9)).collect::<Vec<_>>().join(",");
        wide.push('\n');
    }
    let (m, _) = meta("search", wide.as_bytes(), "{}");
    assert!(m.get("refused").unwrap().as_str().unwrap().contains("너무 많아요"), "{m:?}");
    assert_eq!(m.get("candidates").unwrap().as_arr().unwrap().len(), 0);
    let limited = format!("{{\"columns\":[{}]}}", vec![r#"{"max":1}"#; 10].join(","));
    let (m, _) = meta("search", wide.as_bytes(), &limited);
    assert!(m.get("refused").unwrap().as_str().is_none());
    println!(
        "pseudocheck problems: empty file, old .xls, missing reference date, bad node, bad options, broken zip, unread regions reported, \
         a lattice too large refused with its reason"
    );
}
