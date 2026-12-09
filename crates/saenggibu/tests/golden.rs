//! The fixtures in apps/saenggibu/tests/fixtures through `check` and `batch`,
//! against apps/saenggibu/tests/golden.json. The Node test
//! (apps/saenggibu/tests/dist.test.js) runs the WebAssembly engine of the
//! committed pages on the same inputs and expects the same JSON and the same
//! report bytes.
//!
//! Regenerate after a deliberate change: `SAENGGIBU_BLESS=1 cargo test -p saenggibu --test golden`.
use std::fmt::Write as _;
use std::path::PathBuf;

use saenggibu::json::{self, Json, push_str};
use saenggibu::{report, run};

fn app() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/saenggibu/tests")
}

/// FNV-1a 64, hex: the report bytes in golden.json (Node computes the same).
fn fnv(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Batch runs: (fixture file, options).
const BATCHES: &[(&str, &str)] = &[
    ("class-high.xlsx", r#"{"level":"high","year":2026}"#),
    ("class-high.xlsx", r#"{"level":"high","year":2024,"newline":2}"#),
    ("class-high.xlsx", r#"{"level":"high","year":2026,"columns":[{"col":4,"area":null}],"school":"한빛고"}"#),
    ("class-middle.csv", r#"{"level":"middle","year":2026}"#),
];

fn opts_for(case: &Json) -> String {
    let mut o = String::from("{");
    for (i, k) in ["level", "area"].iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(o, "\"{k}\":");
        push_str(&mut o, case.get(k).and_then(Json::as_str).unwrap_or(""));
    }
    if let Some(y) = case.get("year").and_then(Json::as_usize) {
        let _ = write!(o, ",\"year\":{y}");
    }
    if let Some(n) = case.get("newline").and_then(Json::as_usize) {
        let _ = write!(o, ",\"newline\":{n}");
    }
    o.push('}');
    o
}

fn build() -> String {
    let texts = std::fs::read_to_string(app().join("fixtures/texts.json")).unwrap();
    let cases = json::parse(&texts).unwrap();
    let mut g = String::from("{\n\"texts\": [\n");
    for (i, c) in cases.as_arr().unwrap().iter().enumerate() {
        let opts = opts_for(c);
        let text = c.get("text").and_then(Json::as_str).unwrap();
        let out = run("check", text.as_bytes(), opts.as_bytes());
        assert!(out.meta.starts_with("{\"ok\":true"), "{}: {}", c.get("name").and_then(Json::as_str).unwrap_or(""), out.meta);
        if i > 0 {
            g.push_str(",\n");
        }
        g.push_str("{\"name\":");
        push_str(&mut g, c.get("name").and_then(Json::as_str).unwrap());
        g.push_str(",\"opts\":");
        push_str(&mut g, &opts);
        let _ = write!(g, ",\"meta\":{}}}", out.meta);
    }
    g.push_str("\n],\n\"batches\": [\n");
    for (i, (file, opts)) in BATCHES.iter().enumerate() {
        let input = std::fs::read(app().join("fixtures").join(file)).unwrap();
        let out = run("batch", &input, opts.as_bytes());
        assert!(out.meta.starts_with("{\"ok\":true"), "{file}: {}", out.meta);
        if i > 0 {
            g.push_str(",\n");
        }
        g.push_str("{\"file\":");
        push_str(&mut g, file);
        g.push_str(",\"opts\":");
        push_str(&mut g, opts);
        let _ = write!(g, ",\"report_fnv\":\"{}\",\"meta\":{}}}", fnv(&out.data), out.meta);
    }
    g.push_str("\n]\n}\n");
    g
}

#[test]
fn golden() {
    let path = app().join("golden.json");
    let got = build();
    if std::env::var_os("SAENGGIBU_BLESS").is_some() {
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).expect("golden.json missing: run with SAENGGIBU_BLESS=1");
    if got != want {
        let (g, w) = (json::parse(&got).unwrap(), json::parse(&want).unwrap());
        for k in ["texts", "batches"] {
            let (ga, wa) = (g.get(k).unwrap().as_arr().unwrap(), w.get(k).unwrap().as_arr().unwrap());
            for (a, b) in ga.iter().zip(wa) {
                assert_eq!(a, b, "golden {k} entry differs");
            }
            assert_eq!(ga.len(), wa.len(), "golden {k} count");
        }
        panic!("golden.json differs in formatting: rerun with SAENGGIBU_BLESS=1 and review the diff");
    }
}

fn batch(file: &str, opts: &str) -> (Json, Vec<u8>) {
    let input = std::fs::read(app().join("fixtures").join(file)).unwrap();
    let out = run("batch", &input, opts.as_bytes());
    (json::parse(&out.meta).unwrap(), out.data)
}

fn n(j: &Json, k: &str) -> usize {
    j.get(k).and_then(Json::as_usize).unwrap_or(usize::MAX)
}

#[test]
fn high_class_layout_and_findings() {
    let (m, _) = batch("class-high.xlsx", r#"{"year":2026}"#);
    // the title row is skipped, the header is row 2, the hidden sheet is not chosen
    assert_eq!(n(&m, "header"), 2);
    assert_eq!(n(&m, "sheet"), 0);
    let cols = m.get("columns").unwrap().as_arr().unwrap();
    let areas: Vec<Option<&str>> = cols.iter().map(|c| c.get("area").and_then(Json::as_str)).collect();
    assert_eq!(areas, [None, None, Some("subject_note"), Some("behavior"), Some("career")]);
    assert!(cols[0].get("label").unwrap().as_bool().unwrap() && cols[1].get("label").unwrap().as_bool().unwrap());
    let sm = m.get("summary").unwrap();
    assert_eq!((n(sm, "students"), n(sm, "cells"), n(sm, "over")), (5, 14, 1));
    let rows = m.get("rows").unwrap().as_arr().unwrap();
    assert_eq!(rows[1].get("label").unwrap().as_str(), Some("2 이도윤"));
    let cats: Vec<&str> = rows[1]
        .get("cells")
        .unwrap()
        .as_arr()
        .unwrap()
        .iter()
        .flat_map(|c| c.get("findings").unwrap().as_arr().unwrap())
        .map(|f| f.get("category").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(cats, ["lang-test", "parent", "university"]);
    // 박서준's 세특 is over 1500 bytes and gets a sentence cut
    let c = &rows[2].get("cells").unwrap().as_arr().unwrap()[0];
    assert!(c.get("over").unwrap().as_bool().unwrap());
    assert_eq!(c.get("trim").unwrap().get("boundary").unwrap().as_str(), Some("sentence"));
}

#[test]
fn chosen_columns_and_school_names() {
    // 진로활동 (E) not checked; 한빛고 registered as the school's own name
    let (m, _) = batch("class-high.xlsx", r#"{"year":2026,"columns":[{"col":4,"area":null}],"school":"한빛고"}"#);
    let cols = m.get("columns").unwrap().as_arr().unwrap();
    assert!(matches!(cols[4].get("area"), Some(Json::Null)));
    assert_eq!(n(m.get("summary").unwrap(), "cells"), 10);
}

#[test]
fn report_reads_back() {
    let (m, xlsx) = batch("class-high.xlsx", r#"{"year":2026}"#);
    assert_eq!(n(&m, "report_bytes"), xlsx.len());
    let ar = zipkit::read::Archive::open(xlsx.as_slice()).unwrap();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    for e in &ar.entries {
        parts.push((String::from_utf8_lossy(&e.name).into_owned(), ar.extract(xlsx.as_slice(), e, 64 << 20).unwrap()));
    }
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(a, b)| (a.as_str(), b.as_slice())).collect();
    let sheets = ooxml::reader::read(&refs).unwrap();
    assert_eq!(sheets[0].name, report::SHEET);
    assert_eq!(sheets[1].name, report::ABOUT);
    let s = &sheets[0];
    let text = |r: usize, c: usize| match s.rows.get(r).and_then(|x| x.get(c)) {
        Some(ooxml::reader::Cell::Text(t)) => t.clone(),
        Some(ooxml::reader::Cell::Number(t)) => t.clone(),
        _ => String::new(),
    };
    // title row, header with the added columns, 번호 stays a number
    assert!(text(0, 0).starts_with("2024학년도"));
    assert_eq!(text(1, 3), "국어 세특 바이트 (한도 1,500)");
    assert_eq!(text(1, 4), "국어 세특 점검 내용");
    assert!(matches!(s.rows[2][0], ooxml::reader::Cell::Number(_)));
    assert_eq!(text(2, 4), "문제 없음");
    assert!(text(4, 4).starts_with("77바이트 초과 (한도 1,500바이트, 지금 1,577바이트) · 자를 곳:"), "{}", text(4, 4));
    // the problem cells are coloured and carry a note
    let notes = report::read_notes(&xlsx);
    let refs: Vec<&str> = notes.iter().map(|(r, _)| r.as_str()).collect();
    assert_eq!(refs, ["C4", "F4", "I4", "C5", "F5", "C6", "I7"]);
    assert!(notes[0].1.contains("공인어학시험: 'TOEIC'"));
    let red = s.styles.get(&(4, 2)).copied().unwrap();
    let yellow = s.styles.get(&(3, 2)).copied().unwrap();
    let plain = s.styles.get(&(2, 2)).copied().unwrap_or(0);
    assert!(red != yellow && red != plain && yellow != plain);
}

#[test]
fn bad_files() {
    for (input, code) in [
        (&b""[..], "empty"),
        (&b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1rest"[..], "xls"),
        (&b"PK\x03\x04broken"[..], "zip"),
    ] {
        let m = json::parse(&run("batch", input, b"{}").meta).unwrap();
        assert_eq!(m.get("error").and_then(Json::as_str), Some(code));
    }
}
