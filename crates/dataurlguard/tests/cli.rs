//! The command line: exit codes, text and JSON reports, --canon, --decode.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: &str) -> (i32, String, String) {
    let mut c =
        Command::new(env!("CARGO_BIN_EXE_dataurlguard")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

#[test]
fn clean_url_passes() {
    let (code, out, _) = run(&["data:image/png;base64,iVBORw0KGgo="], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("browser: image/png"));
}

#[test]
fn confused_url_fails_with_findings() {
    let (code, out, _) = run(&["data:text/html; BASE64,PGI+"], "");
    assert_eq!(code, 1);
    assert!(out.contains("[high] python-urllib decodes different body bytes: \"PGI+\""), "{out}");
    assert!(out.contains("canonical: data:text/html,%3Cb%3E"), "{out}");
}

#[test]
fn chromium_quirk_is_reported() {
    let (code, out, _) = run(&["data://text/html,<b>"], "");
    assert_eq!(code, 1);
    assert!(out.contains("browser: text/plain;charset=US-ASCII"), "{out}");
    assert!(out.contains("[high] chromium reads the type of a data:/ or data:// URL differently"), "{out}");
}

#[test]
fn fail_on_threshold() {
    // Only low findings (PHP and axios report no type for data:,x).
    let (code, _, _) = run(&["--fail-on", "medium", "data:,x"], "");
    assert_eq!(code, 0);
    let (code, _, _) = run(&["--fail-on", "low", "data:,x"], "");
    assert_eq!(code, 1);
}

#[test]
fn stdin_and_json() {
    let (code, out, _) = run(&["--json"], "data:,a+b\ndata:text/plain,ok\n");
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("{\"input\":\"data:,a+b\""));
    assert!(lines[0].contains("\"ok\":false"), "{}", lines[0]);
    assert!(lines[0].contains("{\"rule\":\"dataurlguard/body\",\"severity\":\"high\",\"message\":\"decodes different body bytes\",\"backend\":\"php-data-wrapper\",\"kind\":\"body\""), "{}", lines[0]);
    assert!(lines[1].contains("\"ok\":true"), "{}", lines[1]);
    assert!(lines[1].contains("\"chromium_quirks\":[]"));
}

#[test]
fn canon_and_decode() {
    let (code, out, _) = run(&["--canon", "data:text/html;charset=utf-8; base64,PGI+", "data:image/png;base64,iVBORw0KGgo="], "");
    assert_eq!(code, 0);
    assert_eq!(out, "data:text/html;charset=utf-8,%3Cb%3E\ndata:image/png;base64,iVBORw0KGgo=\n");
    let (code, out, _) = run(&["--base64", "data:,hi"], "");
    assert_eq!((code, out.as_str()), (0, "data:text/plain;charset=US-ASCII;base64,aGk=\n"));
    let (code, _, err) = run(&["--canon", "data:text/html"], "");
    assert_eq!(code, 1);
    assert!(err.contains("no ','"), "{err}");
    let (code, out, _) = run(&["--decode", "data:;base64,PGI+#frag"], "");
    assert_eq!((code, out.as_str()), (0, "<b>"));
}

#[test]
fn usage_error() {
    let (code, _, err) = run(&["--bogus"], "");
    assert_eq!(code, 2);
    assert!(err.contains("unknown option '--bogus'") && err.contains("Try 'dataurlguard --help'."), "{err}");
}
