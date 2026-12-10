//! The command line tool (GAPS.md G5 conventions).
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(args: &[&str], stdin: Option<&str>) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_emailguard"));
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = c.spawn().unwrap();
    if let Some(input) = stdin {
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    }
    child.wait_with_output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

#[test]
fn cli() {
    let mut n = 0;
    // help and version: stdout, exit 0
    for h in ["--help", "-h"] {
        let o = run(&[h], None);
        assert_eq!(o.status.code(), Some(0));
        assert!(out(&o).contains("emailguard check"));
        assert!(o.stderr.is_empty());
        n += 1;
    }
    let o = run(&["--version"], None);
    assert_eq!(out(&o).trim(), format!("emailguard {}", env!("CARGO_PKG_VERSION")));
    // usage errors: exit 2, "emailguard: ..." and the hint on stderr
    for args in [&["bogus"][..], &["--bogus", "check"], &["desync", "--smtputf8", "a@b"], &["models", "x"], &[]] {
        let o = run(args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        let e = String::from_utf8(o.stderr.clone()).unwrap();
        assert!(e.starts_with("emailguard: ") && e.ends_with("Try 'emailguard --help'.\n"), "{args:?}: {e:?}");
        n += 1;
    }
    // check: exit 0 for a plain mailbox, 1 for an invalid one or a hazard
    let o = run(&["check", "user@example.com"], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).contains("rfc5321: valid, user@example.com"));
    assert!(out(&o).contains("hazards: none"));
    assert_eq!(run(&["check", "Name <user@example.com>"], None).status.code(), Some(1));
    assert_eq!(run(&["check", "a%b@example.com"], None).status.code(), Some(1));
    let o = run(&["check", "--smtputf8", "é@bücher.de"], None);
    assert!(out(&o).contains("rfc5321 (smtputf8): valid"), "{}", out(&o));
    // --json: one object per input, from standard input, with -x escapes
    // (CLI.md: "input", "ok", "findings"; blank lines skipped; CRLF allowed)
    let o = run(&["check", "--json", "-x"], Some("a@b.com\r\n\n  \na\\r\\n@b\n"));
    let lines: Vec<String> = out(&o).lines().map(String::from).collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("{\"input\":\"a@b.com\",\"ok\":true,\"findings\":[],\"rfc5321\":{\"valid\":true"));
    assert!(lines[1].contains("\"input\":\"a\\r\\n@b\",\"ok\":false"));
    assert!(lines[1].contains("{\"rule\":\"emailguard/invalid-mailbox\",\"severity\":\"high\""));
    assert!(lines[1].contains("{\"rule\":\"emailguard/line-break\",\"severity\":\"high\",\"message\":"));
    assert!(lines[1].contains("{\"kind\":\"line-break\",\"at\":1}"));
    assert_eq!(o.status.code(), Some(1));
    // JSON strings escape U+2028 and U+2029 so a line is always one object
    let o = run(&["check", "--json", "a\u{2028}b\u{2029}@example.com"], None);
    assert!(out(&o).starts_with("{\"input\":\"a\\u2028b\\u2029@example.com\",\"ok\":false"));
    assert_eq!(out(&o).lines().count(), 1);
    // desync
    let o = run(&["desync", "user@example.com"], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).starts_with("user@example.com: agree\n  local \"user\" domain \"example.com\"  python "));
    let o = run(&["desync", "INFO@localhost.COM"], None);
    assert_eq!(o.status.code(), Some(1), "email-validator lowercases the role name");
    assert!(out(&o).starts_with("INFO@localhost.COM: local-split\n"));
    assert!(out(&o).contains("local \"info\" domain \"localhost.com\"  email-validator"));
    let o = run(&["desync", "--json", "a@b.com"], None);
    assert!(out(&o).starts_with(
        "{\"input\":\"a@b.com\",\"ok\":true,\"findings\":[],\"verdict\":\"agree\",\"models\":[{\"model\":\"python\""
    ));
    assert_eq!(out(&o).matches("\"model\":").count(), 12);
    let o = run(&["desync", "--json", "INFO@localhost.COM"], None);
    assert_eq!(o.status.code(), Some(1));
    assert!(out(&o).starts_with(
        "{\"input\":\"INFO@localhost.COM\",\"ok\":false,\"findings\":[{\"rule\":\"emailguard/local-split\""
    ));
    assert_eq!(run(&["desync", "-x", "\\q"], None).status.code(), Some(2));
    // models
    let o = run(&["models"], None);
    assert_eq!(out(&o).lines().count(), 12);
    assert_eq!(out(&run(&["models", "--json"], None)).lines().count(), 12);
    println!("cli: help, version, {n} usage errors, check, desync, models, --json, -x, standard input");
}

/// A line nested a million deep is answered like any other: nothing of the
/// input is kept on the call stack.
#[test]
fn a_line_nested_a_million_deep_is_answered() {
    const DEEP: usize = 1_000_000;
    let (open, close) = ("(".repeat(DEEP), ")".repeat(DEEP));
    let lines = format!("{open}a@b.c\n{}a@b.c;\npete{open}{close}@silly.test\n", "a:".repeat(DEEP));
    let o = run(&["check", "--json"], Some(&lines));
    assert_eq!(o.status.code(), Some(1));
    let answers: Vec<String> = out(&o).lines().map(String::from).collect();
    assert_eq!(answers.len(), 3);
    let unterminated =
        "\"rfc5322\":{\"valid\":false,\"error\":\"unterminated comment (at byte 999999)\",\"at\":999999}";
    assert!(answers[0].contains(unterminated));
    assert!(answers[1].contains("{\"kind\":\"source-route\",\"at\":1}"));
    assert!(answers[2].contains("\"rfc5322\":{\"valid\":true,\"form\":\"addr-spec\"}"));
    assert!(answers[2].contains("{\"kind\":\"comment\",\"at\":4}"));

    // desync: the models of Python's parser stop at 100 levels and say so; an
    // address they did not read does not pass.
    let o = run(&["desync", "--json"], Some(&lines));
    assert_eq!(o.status.code(), Some(1));
    let answers: Vec<String> = out(&o).lines().map(String::from).collect();
    assert_eq!(answers.len(), 3);
    // Parentheses that do not pair up: Python 3.13 refuses them unparsed.
    let finding = "{\"rule\":\"emailguard/parser-not-modeled\",\"severity\":\"medium\",\"message\":\"not read by ";
    assert!(answers[0].contains(&format!("{finding}python-legacy: ")));
    assert!(answers[0].contains("{\"model\":\"python\",\"reading\":\"reject\""));
    for answer in &answers[1..] {
        let scope = "python python-legacy: the model covers only comments and groups nested at most 100 deep";
        assert!(answer.contains(&format!("{finding}{scope}")), "{}", &answer[answer.len() - 900..]);
        let left_out = "{\"model\":\"python\",\"reading\":\"unmodeled\",\"address\":null,\"local\":null,\"domain\":null,\"stable\":null}";
        assert!(answer.contains(left_out));
    }
    assert!(answers[2].contains("\"verdict\":\"agree\""));
    let o = run(&["desync"], Some(&lines));
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(out(&o).matches("\n  not modeled  python python-legacy").count(), 2);
    assert_eq!(out(&o).matches("\n  not modeled  python-legacy").count(), 1);

    // At 100 levels the models read it, and there is nothing to report.
    let (open, close) = ("(".repeat(100), ")".repeat(100));
    let o = run(&["desync", "--json", &format!("{open}{close}a@b.c")], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).contains("\"ok\":true,\"findings\":[]"));
    // A validator's model that does not cover the address is reported and no more.
    let o = run(&["desync", "é@example.com"], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).ends_with("\n  not modeled  email-validator\n"));
    println!("cli: lines nested {DEEP} deep are answered by check and desync");
}
