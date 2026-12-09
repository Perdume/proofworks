//! The app's fixtures through the native engine, compared with the recorded
//! `apps/secretmask/tests/golden.json`. The Node test runs the same fixtures
//! through the WebAssembly engine embedded in `apps/secretmask/dist/secretmask.html`
//! and compares with the same file, so native, WASM and the shipped page agree.
//!
//! Fixtures are templates (`{{kind:n}}`, see `secretmask::samples`); recorded
//! texts have every look-alike value turned back into its placeholder, so the
//! repository holds nothing a secret scanner would flag.
//!
//! `SECRETMASK_RECORD=1 cargo test -p secretmask --test golden` rewrites the file.

use secretmask::json::{self, Json, push_str};
use secretmask::samples;
use std::fmt::Write as _;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn meta(o: &secretmask::Output) -> Json {
    json::parse(&o.meta).expect("meta is JSON")
}

/// Personal data is looked for in the fixtures whose name says so.
fn pii(name: &str) -> bool {
    name.starts_with("traceback")
}

/// What the page masks by default: everything but examples and edited values.
fn default_on(findings: &[Json]) -> String {
    let mut s = String::from("[");
    for f in findings {
        let a = f.as_arr().unwrap();
        if a[3].as_str() == Some("invalid") {
            continue;
        }
        if s.len() > 1 {
            s.push(',');
        }
        let _ = write!(
            s,
            "[{},{},",
            a[0].as_usize().unwrap(),
            a[1].as_usize().unwrap()
        );
        push_str(&mut s, a[2].as_str().unwrap());
        let _ = write!(s, ",{}]", a[5].as_usize().unwrap());
    }
    s.push(']');
    s
}

fn record() -> String {
    let dir = root().join("apps/secretmask/tests/fixtures");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert!(names.len() >= 5, "fixtures missing in {}", dir.display());
    let mut out = String::from("{\"fixtures\":[\n");
    for (k, name) in names.iter().enumerate() {
        let template = std::fs::read_to_string(dir.join(name)).unwrap();
        let pairs = samples::pairs(&template);
        let text = samples::expand(&template);
        let opts = format!("{{\"pii\":{},\"year\":2026}}", pii(name));
        let scanned = secretmask::run("scan", text.as_bytes(), opts.as_bytes());
        let m = meta(&scanned);
        assert!(m.get("error").is_none(), "{name}: {}", scanned.meta);
        assert_eq!(
            scanned.data,
            text.as_bytes(),
            "{name}: scan returns the text"
        );
        let findings = m.get("findings").unwrap().as_arr().unwrap().to_vec();
        let on = default_on(&findings);
        if k > 0 {
            out.push_str(",\n");
        }
        out.push_str(" {\"file\":");
        push_str(&mut out, name);
        let _ = write!(out, ",\n  \"scan\":{opts},\n  \"findings\":[");
        for (i, f) in findings.iter().enumerate() {
            let a = f.as_arr().unwrap();
            if i > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                "\n   [{},{},",
                a[0].as_usize().unwrap(),
                a[1].as_usize().unwrap()
            );
            push_str(&mut out, a[2].as_str().unwrap());
            out.push(',');
            push_str(&mut out, a[3].as_str().unwrap());
            out.push(']');
        }
        out.push_str("],\n  \"mask\":");
        out.push_str(&on);
        for mode in ["token", "partial", "full"] {
            let o = format!("{{\"mode\":\"{mode}\",\"findings\":{on}}}");
            let r = secretmask::run("mask", &scanned.data, o.as_bytes());
            let rm = meta(&r);
            assert!(rm.get("error").is_none(), "{name} {mode}: {}", r.meta);
            let masked = String::from_utf8(r.data.clone()).unwrap();
            if mode == "token" {
                let map = rm.get("map").and_then(Json::as_str).unwrap().to_string();
                let mut ro = String::from("{\"map\":");
                push_str(&mut ro, &map);
                ro.push('}');
                let back = secretmask::run("restore", masked.as_bytes(), ro.as_bytes());
                assert_eq!(
                    String::from_utf8(back.data).unwrap(),
                    text,
                    "{name}: restore(mask(x)) == x"
                );
                let _ = write!(
                    out,
                    ",\n  \"entries\":{}",
                    rm.get("entries").and_then(Json::as_usize).unwrap()
                );
            }
            let _ = write!(out, ",\n  \"{mode}\":");
            push_str(&mut out, &samples::templatize(&masked, &pairs));
        }
        out.push('}');
    }
    out.push_str("\n]}\n");
    out
}

#[test]
fn golden() {
    let path = root().join("apps/secretmask/tests/golden.json");
    let got = record();
    if std::env::var_os("SECRETMASK_RECORD").is_some() {
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want =
        std::fs::read_to_string(&path).expect("golden.json missing: run with SECRETMASK_RECORD=1");
    if got != want {
        let (g, w): (Vec<&str>, Vec<&str>) = (got.lines().collect(), want.lines().collect());
        let i = g
            .iter()
            .zip(&w)
            .position(|(a, b)| a != b)
            .unwrap_or(g.len().min(w.len()));
        panic!(
            "golden.json differs at line {}:\n  recorded: {}\n  now:      {}\nrerun with SECRETMASK_RECORD=1 if the change is intended",
            i + 1,
            w.get(i).unwrap_or(&"<end>"),
            g.get(i).unwrap_or(&"<end>")
        );
    }
}

#[test]
fn recorded_texts_hold_no_look_alike_secret() {
    let want = std::fs::read_to_string(root().join("apps/secretmask/tests/golden.json"))
        .unwrap_or_default();
    // a recorded text that still held a checksum-valid token would be found as one
    let s = secretmask::scan_text(&want, None);
    for it in &s {
        assert_ne!(
            it.verdict,
            Some(secretmask::engine::Verdict::Valid),
            "{:?} {}",
            it,
            &want[it.span.clone()]
        );
    }
}
