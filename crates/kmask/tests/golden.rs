//! The app's fixtures through the native engine, compared with the recorded
//! `apps/kmask/tests/golden.json`. The Node test runs the same fixtures through
//! the WebAssembly engine embedded in `apps/kmask/dist/kmask.html` and compares
//! with the same file, so native, WASM and the shipped page agree.
//!
//! `KMASK_RECORD=1 cargo test -p kmask --test golden` rewrites the file.

use kmask::json::{self, push_str, Json};
use std::fmt::Write as _;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn meta(o: &kmask::Output) -> Json {
    json::parse(&o.meta).expect("meta is JSON")
}

/// The scan options the page sends: low findings included (shown dashed), a
/// fixed year here so the record does not move, table mode for .csv/.tsv.
fn scan_opts(name: &str) -> String {
    let table = if name.ends_with(".csv") || name.ends_with(".tsv") { ",\"table\":true" } else { "" };
    format!("{{\"min\":\"low\",\"year\":2026{table}}}")
}

/// What the page masks by default: everything but low findings and BizNo.
fn default_on(findings: &[Json]) -> String {
    let mut s = String::from("[");
    let mut first = true;
    for f in findings {
        let a = f.as_arr().unwrap();
        let kind = a[2].as_str().unwrap();
        let conf = a[3].as_str().unwrap();
        if conf == "low" || kind == "bizno" {
            continue;
        }
        if !first {
            s.push(',');
        }
        first = false;
        let _ = write!(s, "[{},{},", a[0].as_usize().unwrap(), a[1].as_usize().unwrap());
        push_str(&mut s, kind);
        s.push(',');
        push_str(&mut s, a[5].as_str().unwrap_or(""));
        s.push(']');
    }
    s.push(']');
    s
}

fn record() -> String {
    let dir = root().join("apps/kmask/tests/fixtures");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert!(names.len() >= 3, "fixtures missing in {}", dir.display());
    let mut out = String::from("{\"fixtures\":[\n");
    for (n, name) in names.iter().enumerate() {
        let raw = std::fs::read(dir.join(name)).unwrap();
        let opts = scan_opts(name);
        let scanned = kmask::run("scan", &raw, opts.as_bytes());
        let m = meta(&scanned);
        assert!(m.get("error").is_none(), "{name}: {}", scanned.meta);
        let text = String::from_utf8(scanned.data.clone()).unwrap();
        let findings = m.get("findings").unwrap().as_arr().unwrap().to_vec();
        let on = default_on(&findings);

        let mut masked = Vec::new();
        let mut table = String::new();
        for style in ["token", "partial", "full"] {
            let o = format!("{{\"style\":\"{style}\",\"findings\":{on}}}");
            let r = kmask::run("mask", &scanned.data, o.as_bytes());
            let rm = meta(&r);
            assert!(rm.get("error").is_none(), "{name} {style}: {}", r.meta);
            if style == "token" {
                table = rm.get("table").unwrap().as_str().unwrap().to_string();
                // the token text restores to the original, byte for byte
                let mut ro = String::from("{\"table\":");
                push_str(&mut ro, &table);
                ro.push('}');
                let back = kmask::run("restore", &r.data, ro.as_bytes());
                assert_eq!(String::from_utf8_lossy(&back.data), text, "{name}: restore(mask(x)) != x");
                assert!(meta(&back).get("unknown").unwrap().as_arr().unwrap().is_empty());
            }
            masked.push((style, String::from_utf8(r.data).unwrap()));
        }

        out.push_str(" {\"file\":");
        push_str(&mut out, name);
        let _ = write!(out, ",\n  \"scan\":{opts},\n  \"encoding\":");
        push_str(&mut out, m.get("encoding").unwrap().as_str().unwrap());
        let _ = write!(
            out,
            ",\"bom\":{},\"table\":{},\n  \"text\":",
            m.get("bom").unwrap().as_bool().unwrap(),
            m.get("table").unwrap().as_bool().unwrap()
        );
        push_str(&mut out, &text);
        out.push_str(",\n  \"findings\":[");
        for (i, f) in findings.iter().enumerate() {
            let a = f.as_arr().unwrap();
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "\n   [{},{},", a[0].as_usize().unwrap(), a[1].as_usize().unwrap());
            push_str(&mut out, a[2].as_str().unwrap());
            out.push(',');
            push_str(&mut out, a[3].as_str().unwrap());
            out.push(']');
        }
        out.push_str("],\n  \"mask\":");
        out.push_str(&on);
        for (style, t) in &masked {
            let _ = write!(out, ",\n  \"{style}\":");
            push_str(&mut out, t);
        }
        out.push_str(",\n  \"tokens\":");
        push_str(&mut out, &table);
        out.push('}');
        out.push_str(if n + 1 < names.len() { ",\n" } else { "\n" });
    }
    out.push_str("]}\n");
    out
}

#[test]
fn fixtures_match_the_record() {
    let path = root().join("apps/kmask/tests/golden.json");
    let got = record();
    if std::env::var_os("KMASK_RECORD").is_some() {
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).expect("golden.json missing: run with KMASK_RECORD=1");
    if got != want {
        let line = got.lines().zip(want.lines()).position(|(a, b)| a != b).unwrap_or(0);
        panic!(
            "apps/kmask/tests/golden.json differs at line {}:\n got: {}\nwant: {}\n(KMASK_RECORD=1 rewrites it)",
            line + 1,
            got.lines().nth(line).unwrap_or(""),
            want.lines().nth(line).unwrap_or("")
        );
    }
}
