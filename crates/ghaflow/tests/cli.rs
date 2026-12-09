//! The command-line contract: help and version on stdout with exit 0,
//! usage errors as `ghaflow: <message>` + `Try 'ghaflow --help'.` with exit 2,
//! exit 1 for rejected matrices and (with `check`) warnings, one JSON object
//! per job with `--json`.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ghaflow"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

const WF: &str = "on: push
jobs:
  lint:
    runs-on: ubuntu-latest
    steps: [{run: true}]
  test:
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        os: [ubuntu-latest, windows-latest]
        python: [3.9, '3.10']
        include:
          - os: windows-latest
            python: '3.12'
        exclude:
          - os: macos-latest
  dyn:
    strategy:
      matrix: ${{ fromJSON(needs.a.outputs.m) }}
";

#[test]
fn help_version_and_usage_errors() {
    let (c, out, err) = run(&["--help"], "");
    assert_eq!(c, 0);
    assert!(out.starts_with("ghaflow - ") && err.is_empty());
    let (c, out, err) = run(&[], "");
    assert_eq!(c, 2);
    assert!(out.is_empty() && err.contains("Usage:"));
    let (c, out, _) = run(&["--version"], "");
    assert_eq!((c, out.trim()), (0, concat!("ghaflow ", env!("CARGO_PKG_VERSION"))));
    for bad in [&["frobnicate"][..], &["matrix", "--bogus"], &["matrix"], &["matrix", "--set", "x"], &["matrix", "--matrix", "{"]] {
        let (c, out, err) = run(bad, "");
        assert_eq!(c, 2, "{:?}", bad);
        assert!(out.is_empty());
        assert!(err.starts_with("ghaflow: ") && err.ends_with("Try 'ghaflow --help'.\n"), "{:?}: {}", bad, err);
    }
    let (c, _, err) = run(&["matrix", "/nonexistent/x.yml"], "");
    assert_eq!(c, 2);
    assert!(err.starts_with("ghaflow: cannot read"));
}

#[test]
fn matrix_text_and_json() {
    let (c, out, _) = run(&["matrix", "-"], WF);
    assert_eq!(c, 0, "{}", out);
    assert!(out.contains("lint (-:3): no matrix, 1 job: lint"));
    assert!(out.contains("test (-:6): 5 jobs"));
    assert!(out.contains("    5  test (windows-latest, 3.12)"));
    assert!(out.contains("--job dyn --matrix JSON"));
    let (c, out, _) = run(&["matrix", "--json", "-"], WF);
    assert_eq!(c, 0);
    let lines: Vec<_> = out.lines().collect();
    assert_eq!(lines.len(), 3);
    for l in &lines {
        ghaflow::parse_json(l).unwrap();
    }
    let test = ghaflow::parse_json(lines[1]).unwrap();
    assert_eq!(test.get("status").and_then(|s| s.as_str()), Some("ok"));
    assert_eq!(test.get("count"), Some(&ghaflow::Value::Number(5.0)));
    let dynj = ghaflow::parse_json(lines[2]).unwrap();
    assert_eq!(dynj.get("status").and_then(|s| s.as_str()), Some("needs-input"));
    // the dynamic job with its value
    let (c, out, _) = run(&["matrix", "--job", "dyn", "--matrix", r#"{"x":[1,2]}"#, "-"], WF);
    assert_eq!(c, 0);
    assert!(out.contains("dyn (-:17): 2 jobs") && out.contains("dyn (2)"), "{}", out);
    println!("cli: help, version, usage errors, text and --json output");
}

#[test]
fn check_and_rejection_exit_codes() {
    let (c, out, _) = run(&["check", "-"], WF);
    assert_eq!(c, 1, "{}", out);
    assert!(!out.contains("warning: line 11: 3.9"));
    assert!(out.contains("warning: exclude[0] {\"os\":\"macos-latest\"} removes no job"), "{}", out);
    let clean = "jobs:\n  t:\n    strategy:\n      matrix:\n        os: [a, b]\n";
    let (c, out, _) = run(&["check", "-"], clean);
    assert_eq!((c, out.as_str()), (0, ""));
    let (c, out, _) = run(&["matrix", "--matrix", r#"{"os":["a"],"exclude":[{"nope":1}]}"#], "");
    assert_eq!(c, 1);
    assert!(out.contains("GitHub rejects this matrix"));
    let (c, out, _) = run(&["matrix", "--json", "--matrix", r#"{"a":[]}"#], "");
    assert_eq!(c, 1);
    assert!(out.contains("\"status\":\"rejected\""));
    let (c, _, err) = run(&["matrix", "--job", "nope", "-"], WF);
    assert_eq!(c, 2);
    assert!(err.contains("no job 'nope'"));
}
