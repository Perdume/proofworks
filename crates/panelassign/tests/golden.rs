//! golden.json: what the native engine answers on the test cases, as FNV-1a 64 hashes of
//! the answer JSON and the files. apps/panelassign/tests/dist.test.js runs the WebAssembly
//! engine inside the committed pages on the same cases and must get the same hashes.
//!
//! `PANELASSIGN_BLESS=1 cargo test -p panelassign --test golden` rewrites the file.

use std::path::PathBuf;

use panelassign::json::{self, Json};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fnv(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// A table as JSON, read the way the page reads it (the `read` operation).
fn table(p: &str) -> Json {
    let bytes = std::fs::read(root().join("tests/data").join(p)).unwrap();
    let o = panelassign::run("read", &bytes, b"{}");
    json::parse(&o.meta).unwrap().get("rows").unwrap().clone()
}

fn obj(fields: Vec<(&str, Json)>) -> String {
    let mut s = String::new();
    json::write(&mut s, &Json::Obj(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect()));
    s
}

/// The cases (the Node test builds the same objects).
pub fn cases() -> Vec<(&'static str, &'static str, String)> {
    let s = |x: &str| Json::Str(x.to_string());
    let n = |x: f64| Json::Num(x);
    let panel400 = obj(vec![
        ("applicants", table("p35-400/지원자.xlsx")),
        ("reviewers", table("p35-400/위원.xlsx")),
        ("conflicts", table("p35-400/제척.xlsx")),
        ("neighbors", table("p35-400/이웃분야.xlsx")),
        ("per", n(3.0)),
        ("same_org", Json::Bool(true)),
        ("policy", s("fit-first")),
        ("title", s("위원 배정 결과")),
    ]);
    let unsolvable = obj(vec![
        ("applicants", table("unsolvable/지원자.csv")),
        ("reviewers", table("unsolvable/위원.csv")),
        ("conflicts", table("unsolvable/제척.csv")),
        ("neighbors", Json::Arr(vec![])),
        ("per", n(3.0)),
        ("same_org", Json::Bool(true)),
        ("policy", s("fit-first")),
        ("title", s("위원 배정 결과")),
    ]);
    let checkbox = obj(vec![
        ("requests", table("slots-checkbox/신청.csv")),
        ("slots", table("slots-checkbox/시간.xlsx")),
        ("default_cap", n(1.0)),
        ("format", s("auto")),
        ("policy", s("min-unassigned")),
        ("title", s("시간 배정 결과")),
        ("notice", s("{이름} 학부모님, 상담 시간은 {시간}입니다.")),
    ]);
    let ranked = obj(vec![
        ("requests", table("slots-ranked/신청.xlsx")),
        ("slots", table("slots-ranked/시간.csv")),
        ("default_cap", n(1.0)),
        ("format", s("auto")),
        ("policy", s("rank-maximal")),
        ("title", s("시간 배정 결과")),
        ("notice", s("{이름}님, 면접 시간은 {시간}입니다.")),
    ]);
    vec![
        ("p35-400", "panel", panel400.clone()),
        ("p35-400.xlsx", "panel_xlsx", panel400.clone()),
        ("p35-400.hwpx", "panel_hwpx", panel400),
        ("unsolvable", "panel", unsolvable),
        ("slots-checkbox", "slots", checkbox.clone()),
        ("slots-checkbox.xlsx", "slots_xlsx", checkbox),
        ("slots-ranked", "slots", ranked),
    ]
}

#[test]
fn golden() {
    let path = root().join("../../apps/panelassign/tests/golden.json");
    let mut got = Vec::new();
    for (name, op, input) in cases() {
        let o = panelassign::run(op, input.as_bytes(), b"{}");
        assert!(!o.meta.contains("\"error\""), "{name}: {}", o.meta);
        let h = if o.data.is_empty() { fnv(o.meta.as_bytes()) } else { fnv(&o.data) };
        got.push((name.to_string(), Json::Str(h)));
    }
    let mut text = String::new();
    json::write(&mut text, &Json::Obj(got));
    text.push('\n');
    if std::env::var("PANELASSIGN_BLESS").is_ok() {
        std::fs::write(&path, &text).unwrap();
        println!("golden: wrote {}", path.display());
        return;
    }
    let want = std::fs::read_to_string(&path).expect("apps/panelassign/tests/golden.json (PANELASSIGN_BLESS=1 to write)");
    assert_eq!(text, want, "the native answers changed: rebuild the app (apps/panelassign/build.py) and bless golden.json");
    println!("golden: {} answers and files match golden.json", cases().len());
}
