//! The built binary, end to end: process exit status, the split between
//! standard output and standard error, and piping.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn proofkit(args: &[&str], stdin: Option<&[u8]>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_proofkit"));
    command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).env_remove("NO_COLOR");
    command.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = command.spawn().expect("the binary starts");
    if let Some(data) = stdin {
        child.stdin.take().expect("piped").write_all(data).expect("the binary reads its input");
    }
    child.wait_with_output().expect("the binary exits")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("UTF-8 output")
}

#[test]
fn exit_status_is_0_1_2() {
    assert_eq!(proofkit(&["check", "url", "https://example.com/"], None).status.code(), Some(0));
    assert_eq!(proofkit(&["check", "url", "http://127.0.0.1:80\\@example.com/"], None).status.code(), Some(1));
    assert_eq!(proofkit(&["check", "url", "::::"], None).status.code(), Some(1));
    assert_eq!(proofkit(&["check", "nope", "x"], None).status.code(), Some(2));
    assert_eq!(proofkit(&[], None).status.code(), Some(2));
}

#[test]
fn help_and_version_need_no_input_and_exit_0() {
    // Standard input is closed: nothing may wait for it.
    for args in [&["--help"][..], &["-h"], &["check", "--help"], &["help", "decode"], &["--version"], &["-V"], &["list"], &["list", "rules"]] {
        let out = proofkit(args, None);
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        assert!(!out.stdout.is_empty() && out.stderr.is_empty(), "{args:?}");
    }
    assert_eq!(text(&proofkit(&["--version"], None).stdout), format!("proofkit {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn errors_go_to_standard_error_in_the_shared_format() {
    let out = proofkit(&["frobnicate"], None);
    assert!(out.stdout.is_empty());
    assert_eq!(text(&out.stderr), "proofkit: unknown command 'frobnicate'\nTry 'proofkit --help'.\n");
    let out = proofkit(&["decode", "hex", "xyz"], None);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr).starts_with("proofkit: hex: cannot decode"));
}

#[test]
fn values_arrive_on_standard_input() {
    let out = proofkit(&["check", "json"], Some(b"{\"id\": 9007199254740993}\n"));
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stdout).contains("json/unsafe-integer"));

    let out = proofkit(&["check", "url", "--lines", "--json"], Some(b"https://a.example/\nhttp://127.0.0.1:80\\@example.com/\n"));
    let lines: Vec<String> = text(&out.stdout).lines().map(str::to_string).collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("\"ok\":true") && lines[1].contains("\"ok\":false"), "{lines:?}");
}

#[test]
fn decode_writes_the_bytes_untouched() {
    let all: Vec<u8> = (0..=255).collect();
    let encoded = proofkit(&["encode", "base64"], Some(&all));
    assert_eq!(encoded.status.code(), Some(0));
    let decoded = proofkit(&["decode", "base64"], Some(&encoded.stdout));
    assert_eq!(decoded.stdout, all);
}

#[test]
fn hostile_input_never_reaches_the_terminal_raw() {
    let out = proofkit(&["check", "url", "http://a/\u{1b}[31m\u{202e}"], None);
    let shown = text(&out.stdout);
    assert!(!shown.contains('\u{1b}') && !shown.contains('\u{202e}'), "{shown:?}");
}

#[test]
fn a_reader_that_stops_early_is_not_an_error() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_proofkit")).args(["list", "rules"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("the binary starts");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("the binary exits");
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
}
