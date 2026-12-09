//! golden.json: what the native engine answers on the test cases, as FNV-1a 64 hashes of
//! the answer JSON and the files. apps/clubassign/tests/dist.test.js runs the WebAssembly
//! engine inside the committed pages on the same cases and must get the same hashes.
//!
//! `CLUBASSIGN_BLESS=1 cargo test -p clubassign --test golden` rewrites the file.

use std::path::PathBuf;

use clubassign::json::{self, Json};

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
    let o = clubassign::run("read", &bytes, b"{}");
    json::parse(&o.meta).unwrap().get("rows").unwrap().clone()
}

fn obj(fields: Vec<(&str, Json)>) -> String {
    let mut s = String::new();
    json::write(&mut s, &Json::Obj(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect()));
    s
}

const SEED: &str = "2026-03-05 담당 1234";

/// The cases (the Node test builds the same objects).
pub fn cases() -> Vec<(&'static str, &'static str, String)> {
    let s = |x: &str| Json::Str(x.to_string());
    let google = obj(vec![
        ("survey", table("p31-600/희망-구글.csv")),
        ("caps", table("p31-600/정원.csv")),
        ("policy", s("min-unassigned")),
        ("seed", s(SEED)),
        ("title", s("2026 동아리 배정")),
    ]);
    let cp949 = obj(vec![
        ("survey", table("p31-600/희망-cp949.csv")),
        ("caps", table("p31-600/정원.csv")),
        ("policy", s("rank-maximal")),
        ("seed", s(SEED)),
        ("title", s("2026 동아리 배정")),
    ]);
    let cond = obj(vec![
        ("survey", table("cond-120/희망.xlsx")),
        ("caps", table("cond-120/정원.xlsx")),
        ("fixed", table("cond-120/고정.csv")),
        ("forbid", table("cond-120/작년.xlsx")),
        ("priority", s("3,2,1")),
        ("policy", s("min-unassigned")),
        ("seed", s(SEED)),
        ("title", s("방과후 배정")),
    ]);
    vec![
        ("p31-google.inspect", "inspect", google.clone()),
        ("p31-google", "solve", google.clone()),
        ("p31-google.xlsx", "xlsx", google.clone()),
        ("p31-google.hwpx", "hwpx", google.clone()),
        ("p31-google.csv", "csv", google),
        ("p31-cp949", "solve", cp949.clone()),
        ("p31-cp949.xlsx", "xlsx", cp949),
        ("cond-120", "solve", cond.clone()),
        ("cond-120.xlsx", "xlsx", cond),
    ]
}

#[test]
fn golden() {
    let path = root().join("../../apps/clubassign/tests/golden.json");
    let mut got = Vec::new();
    for (name, op, input) in cases() {
        let o = clubassign::run(op, input.as_bytes(), b"{}");
        assert!(!o.meta.contains("\"error\""), "{name}: {}", o.meta);
        let h = if o.data.is_empty() { fnv(o.meta.as_bytes()) } else { fnv(&o.data) };
        got.push((name.to_string(), Json::Str(h)));
        if op == "xlsx" {
            // the workbook handed back: the verdict too
            let v = clubassign::run("verify", &o.data, b"{}");
            assert!(v.meta.contains("\"verdict\":\"best\""), "{name}: {}", v.meta);
            got.push((format!("{name}.verify"), Json::Str(fnv(v.meta.as_bytes()))));
        }
    }
    let mut text = String::new();
    json::write(&mut text, &Json::Obj(got));
    text.push('\n');
    if std::env::var("CLUBASSIGN_BLESS").is_ok() {
        std::fs::write(&path, &text).unwrap();
        println!("golden: wrote {}", path.display());
        return;
    }
    let want = std::fs::read_to_string(&path).expect("apps/clubassign/tests/golden.json (CLUBASSIGN_BLESS=1 to write)");
    assert_eq!(text, want, "the native answers changed: rebuild the app (apps/clubassign/build.py) and bless golden.json");
    println!("golden: {} answers and files match golden.json", cases().len() + 3);
}
