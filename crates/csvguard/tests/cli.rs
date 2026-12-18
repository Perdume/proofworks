//! The `csvguard` binary: commands, output and exit codes.
use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], input: &[u8]) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_csvguard"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn check_reports_rules_with_positions() {
    let (code, out, _) = run(&["check"], b"id,note\r\n1,\"a\r\nb\"\r\n2,x\"y\r\n");
    assert_eq!(code, 1);
    assert_eq!(
        out,
        "<stdin>:4:4: R01 quote inside an unquoted field (go, csv-parse, ruby)\n<stdin>:2:5: C01 carriage return outside a CRLF line break (go, ruby, php)\n"
    );
    assert_eq!(run(&["check"], b"a,b\nc,d\n").0, 0);
    assert_eq!(run(&["check", "--strict"], b"a,b\nc,d\n").0, 1);
    assert_eq!(run(&["check", "--strict"], b"a,b\nc,d").0, 0);
}

#[test]
fn lint_names_each_reader() {
    let (code, out, _) = run(&["lint"], b"a,b\n\nc,d\n");
    assert_eq!(code, 1);
    assert!(out.contains("K01 blank line"), "{out}");
    assert!(out.contains("csv-parse  fails: CSV_RECORD_INCONSISTENT_FIELDS_LENGTH"), "{out}");
    assert!(out.contains("pandas     row 2 field 1: \"c\" instead of \"\""), "{out}");
    let (code, out, _) = run(&["lint"], b"a,b\nc,d\n");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("<stdin>: portable"));
}

#[test]
fn fmt_rewrites_or_refuses() {
    let (code, out, _) = run(&["fmt"], b"\xef\xbb\xbfa,b\r\n\"c\",\"\"\r\n");
    assert_eq!((code, out.as_str()), (0, "a,b\nc,\n"));
    let (code, out, _) = run(&["fmt", "--strict", "--crlf"], b"a,b\nc,\n");
    assert_eq!((code, out.as_str()), (0, "a,b\r\nc,\"\""));
    let (code, _, err) = run(&["fmt"], b"a,\"x\r\ny\"\n");
    assert_eq!(code, 1);
    assert!(err.contains("C01"), "{err}");
    let (code, out, _) = run(&["fmt", "--lf-values"], b"a,\"x\r\ny\"\n");
    assert_eq!((code, out.as_str()), (0, "a,\"x\ny\"\n"));
    let (code, _, err) = run(&["fmt"], b"a,b\"c\n");
    assert_eq!(code, 1);
    assert!(err.contains("--force"), "{err}");
    let (code, out, _) = run(&["fmt", "--force"], b"a,b\"c\n");
    assert_eq!((code, out.as_str()), (0, "a,\"b\"\"c\"\n"));
    let (code, out, _) = run(&["fmt", "--pad"], b"a,b\nc\n");
    assert_eq!((code, out.as_str()), (0, "a,b\nc,\n"));
}

#[test]
fn read_prints_json_lines() {
    let (code, out, _) = run(&["read"], b"a,\"b\"\"\nc\"\n");
    assert_eq!((code, out.as_str()), (0, "[\"a\",\"b\\\"\\nc\"]\n"));
    let (code, out, _) = run(&["read", "--reader", "ruby"], b"a,,c\n");
    assert_eq!((code, out.as_str()), (0, "[\"a\",null,\"c\"]\n"));
    let (code, _, err) = run(&["read", "--reader", "go"], b"a,b\"c\n");
    assert_eq!(code, 1);
    assert!(err.contains("go: error: bare-quote"));
}

#[test]
fn explain_and_readers() {
    let (code, out, _) = run(&["explain"], b"");
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 18);
    let (code, out, _) = run(&["explain", "x01"], b"");
    assert_eq!(code, 0);
    assert!(out.starts_with("X01 backslash before a quote inside a quoted field\n"));
    assert_eq!(run(&["explain", "Q99"], b"").0, 2);
    // N01 (a NUL) was retired with pandas 3.1, which keeps NULs; its code is not reused.
    assert_eq!(run(&["explain", "N01"], b"").0, 2);
    let (code, out, _) = run(&["readers"], b"");
    assert_eq!((code, out.lines().count()), (0, 8));
    assert_eq!(run(&["bogus"], b"").0, 2);
    assert_eq!(run(&["check", "--nope"], b"").0, 2);
    assert_eq!(run(&["check", "/nonexistent/file.csv"], b"").0, 2);
}
