//! The `treeflat` command line: flat, inspect, checks, exit codes, JSON lines.
mod common;

use common::data;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: Option<&[u8]>) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_treeflat"));
    c.args(args).stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    if let Some(b) = stdin {
        use std::io::Write;
        child.stdin.take().unwrap().write_all(b).unwrap();
    }
    let o = child.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into(),
        String::from_utf8_lossy(&o.stderr).into(),
    )
}

fn p(rel: &str) -> String {
    data(rel).to_string_lossy().into_owned()
}

fn json(line: &str) -> jsonguard::Value {
    jsonguard::parse(line.as_bytes()).unwrap_or_else(|e| panic!("not JSON ({e:?}): {line}"))
}

#[test]
fn flat_writes_one_table() {
    let (code, out, err) = run(&["flat", &p("answers/weather-vilagefcst.xml")], None);
    assert_eq!(code, 0, "{err}");
    let mut lines = out.lines();
    assert_eq!(lines.next(), Some("baseDate\tbaseTime\tcategory\tfcstDate\tfcstTime\tfcstValue\tnx\tny"));
    assert_eq!(lines.next(), Some("20250115\t0500\tTMP\t20250115\t0600\t-3\t60\t127"));
    assert_eq!(out.lines().count(), 13);
    assert!(err.contains("medium") && err.contains("[treeflat/partial-page]") && err.contains("1062"), "{err}");

    let (code, out, _) = run(&["flat", "--csv", &p("answers/apt-trade.xml")], None);
    assert_eq!(code, 0);
    assert!(out.starts_with('\u{FEFF}') && out.contains("\r\n"));
    assert!(out.contains(",\"    82,500\","), "{out}");

    // Pages: one table, no partial page; columns joined by name.
    let (code, out, err) = run(&["flat", &p("pages/page1.json"), &p("pages/page2.xml")], None);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out.lines().count(), 13);
}

#[test]
fn flat_arrays_and_paths() {
    let f = p("answers/stores-nested.json");
    let (_, out, _) = run(&["flat", "--explode", &f], None);
    assert_eq!(out.lines().count(), 6, "{out}");
    let (_, out, _) = run(&["flat", "--join", ";", &f], None);
    assert!(out.contains("분식;포장\t김밥;라면\t3500;4500"), "{out}");
    let (_, out, _) = run(&["flat", &f], None);
    assert!(out.lines().next().unwrap().contains("tags[0]\ttags[1]\tmenus[0].name"), "{out}");
    let (code, out, _) = run(&["flat", "--path", "stores[0].menus", &f], None);
    assert_eq!(code, 0);
    assert_eq!(out, "name\tprice\n김밥\t3500\n라면\t4500\n");
    let (code, _, err) = run(&["flat", "--path=nowhere", &f], None);
    assert_eq!(code, 1);
    assert!(err.contains("path-not-found") && err.contains("stores (2개)"), "{err}");
}

#[test]
fn flat_json_is_one_line_for_the_run() {
    let (code, out, _) = run(&["flat", "--json", &p("pages/page1.json"), &p("pages/page2.json")], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 1);
    let line = out.trim_end();
    json(line);
    assert!(line.starts_with("{\"input\":[") && line.contains("\"ok\":true,\"findings\":[]"), "{line}");
    assert!(line.contains("\"records\":12") && line.contains("\"kinds\":[") && line.contains("\"why\":["), "{line}");
    let (code, out, _) = run(&["flat", "--json", &p("answers/service-key-error.xml"), &p("pages/page1.json")], None);
    assert_eq!(code, 1);
    json(out.trim_end());
    assert!(out.contains("\"ok\":false") && out.contains("treeflat/api-error") && out.contains("\"file\":"), "{out}");
}

#[test]
fn api_errors_and_unreadable_files_exit_1() {
    for f in [
        "answers/service-key-error.xml",
        "answers/service-key-error.json",
        "answers/euc-kr.xml",
        "answers/html-page.html",
        "answers/broken.json",
        "answers/plain-error.txt",
    ] {
        let (code, out, err) = run(&["flat", &p(f)], None);
        assert_eq!(code, 1, "{f}: {err}");
        assert!(err.contains(": high: "), "{f}: {err}");
        assert!(out.is_empty(), "{f}: no table, not an empty line: {out:?}");
    }
    let (_, _, err) = run(&["flat", &p("answers/service-key-error.xml")], None);
    assert!(err.contains("등록되지 않은 인증키예요"), "{err}");
    let (code, out, err) = run(&["flat", &p("answers/empty-items.json")], None);
    assert_eq!(code, 0);
    assert!(err.contains("low: 결과가 0건이에요"), "{err}");
    assert!(out.is_empty(), "{out:?}");
}

#[test]
fn inspect_reports_what_it_found() {
    let (code, out, _) = run(&["inspect", &p("answers/apt-trade.xml")], None);
    assert_eq!(code, 0);
    assert!(out.contains("records: response.body.items.item: 2 records, 2 rows"), "{out}");
    assert!(out.contains("dealAmount\tnumber") && out.contains("bonbun\ttext (leading-zero"), "{out}");
    let files = [p("answers/one-item.xml"), p("answers/service-key-error.xml"), p("answers/namespaces.xml")];
    let (code, out, _) = run(&["inspect", "--json", &files[0], &files[1], &files[2]], None);
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3);
    for l in &lines {
        json(l);
    }
    assert!(lines[0].contains("\"ok\":true") && lines[0].contains("treeflat/single-record-object"), "{}", lines[0]);
    assert!(lines[1].contains("\"ok\":false") && lines[1].contains("\"api_error\":{\"code\":\"30\""), "{}", lines[1]);
    assert!(lines[2].contains("\"namespaces\":[{\"prefix\":\"ns2\""), "{}", lines[2]);
    let (code, out, _) = run(&["inspect", "--json", "no-such-file.json"], None);
    assert_eq!(code, 2);
    assert!(out.contains("\"ok\":false,\"error\":"), "{out}");
}

#[test]
fn standard_input_and_usage() {
    let doc = br#"{"response":{"body":{"items":{"item":[{"a":"00123"},{"a":"7"}]}}}}"#;
    for args in [&["flat", "-"][..], &["flat"][..]] {
        let (code, out, _) = run(args, Some(doc));
        assert_eq!((code, out.as_str()), (0, "a\n00123\n7\n"));
    }
    let (code, out, _) = run(&["checks"], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), treeflat::Check::ALL.len());
    assert!(out.contains("high\ttreeflat/api-error\t"));
    for bad in [
        &["flat", "--explode", "--join", ";", "x"][..],
        &["flat", "--csv", "--json", "x"],
        &["flat", "--path"],
        &["flat", "--no-such-option"],
        &["inspect", "--csv", "x"],
        &["frobnicate"],
        &["flat", "-", "-"],
    ] {
        let (code, _, err) = run(bad, None);
        assert_eq!(code, 2, "{bad:?}");
        assert!(err.contains("Try 'treeflat --help'."), "{bad:?}: {err}");
    }
    let (code, out, _) = run(&["--help"], None);
    assert_eq!(code, 0);
    assert!(out.starts_with("usage:") && out.contains("Exit status:"));
    let (_, out, _) = run(&["-V"], None);
    assert_eq!(out, format!("treeflat {}\n", env!("CARGO_PKG_VERSION")));
    let (code, _, err) = run(&["flat", "no-such-file.json"], None);
    assert_eq!(code, 2);
    assert!(err.starts_with("treeflat: no-such-file.json: "), "{err}");
    println!(
        "cli: flat (TSV, CSV, JSON, pages, --explode, --join, --path), inspect, checks, standard input, exit codes"
    );
}
