//! The robotsguard binary: usage conventions (GAPS.md G5), exit status, output.

use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_robotsguard"))
}

fn run(args: &[&str], stdin: &[u8]) -> (i32, String, String) {
    let mut c = bin().args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(stdin).unwrap();
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

fn robots(name: &str, body: &[u8]) -> String {
    let dir = std::env::temp_dir().join(format!("robotsguard-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap();
    p.to_string_lossy().into_owned()
}

#[test]
fn help_and_version() {
    for a in ["--help", "-h", "help"] {
        let (code, out, err) = run(&[a], b"");
        assert_eq!(code, 0);
        assert!(out.contains("usage:") && err.is_empty());
    }
    let (code, out, err) = run(&[], b"");
    assert_eq!(code, 2);
    assert!(out.is_empty() && err.contains("usage:"));
    let (code, out, _) = run(&["--version"], b"");
    assert_eq!((code, out.trim()), (0, concat!("robotsguard ", env!("CARGO_PKG_VERSION"))));
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &["frobnicate"][..],
        &["check"],
        &["check", "x"],
        &["check", "-d", "perl", "x", "/"],
        &["lint"],
        &["check", "--bogus", "x", "/"],
    ] {
        let (code, out, err) = run(args, b"");
        assert_eq!(code, 2, "{args:?}");
        assert!(out.is_empty());
        assert!(err.starts_with("robotsguard: ") && err.contains("Try 'robotsguard --help'."), "{err}");
    }
    let (code, _, err) = run(&["check", "/nonexistent/robots.txt", "/"], b"");
    assert_eq!(code, 2);
    assert!(err.contains("cannot read"));
}

#[test]
fn check_text_and_exit_status() {
    let p = robots("a.txt", b"User-agent: *\nDisallow: /private/\nAllow: /*.html\n");
    let (code, out, _) = run(&["check", &p, "https://example.com/private/a.html"], b"");
    assert_eq!(code, 1);
    assert!(out.contains("google         disallowed  line 2  Disallow: /private/"), "{out}");
    assert!(out.contains("python3.13.15  allowed     line 3  Allow: /*.html"), "{out}");
    assert!(out.contains("readers disagree"));
    let (code, out, _) = run(&["check", "-d", "google,python", &p, "/public"], b"");
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 3, "{out}");
    // ROBOTS from standard input, URLs from arguments.
    let (code, out, _) =
        run(&["check", "-d", "google", "-a", "GPTBot", "-", "/x"], b"User-agent: GPTBot\nDisallow: /\n");
    assert_eq!(code, 1);
    assert!(out.contains("disallowed  line 2  Disallow: /"));
    // URLs from standard input.
    let (code, out, _) = run(&["check", "-d", "google", &p, "-"], b"/a\n/private/x\n\n");
    assert_eq!(code, 1);
    assert_eq!(out.matches("(user-agent: Googlebot)").count(), 2);
}

#[test]
fn check_json() {
    let p = robots("b.txt", b"User-agent: *\nDisallow: /x\nCrawl-delay: 5\n");
    let (code, out, _) = run(&["check", "--json", &p, "/x?a=\"1\"", "/y"], b"");
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("{\"input\":\"/x?a=\\\"1\\\"\",\"ok\":false,\"findings\":[{\"rule\":\"robotsguard/disallowed\""));
    assert!(lines[0].contains(
        "\"url\":\"/x?a=\\\"1\\\"\",\"agent\":\"Googlebot\",\"agree\":true,\"answers\":[{\"dialect\":\"google\""
    ));
    assert!(lines[1].starts_with("{\"input\":\"/y\",\"ok\":true,\"findings\":[],"));
    assert!(lines[0].contains("\"why\":\"rule\",\"line\":2,\"rule\":\"Disallow: /x\",\"rule_allows\":false"));
    assert!(lines[1].contains("\"crawl_delay\":5"));
    assert!(lines[1].contains("\"why\":\"no_matching_rule\""));
}

#[test]
fn lint_output() {
    let p = robots("c.txt", b"User-agent: *\nDissallow: /a\nCrawl-delay: 3\n");
    let (code, out, _) = run(&["lint", &p], b"");
    assert_eq!(code, 1);
    assert!(out.contains(":2: warning [typo-key]"));
    assert!(out.contains(":3: note [unknown-key]"));
    assert!(out.ends_with("1 warning(s), 1 note(s)\n"));
    let (code, out, _) = run(&["lint", "--json", "-"], b"User-agent: *\nCrawl-delay: 3\n");
    assert_eq!(code, 0);
    assert!(
        out.starts_with("{\"input\":\"-\",\"ok\":true,\"findings\":[{\"rule\":\"robotsguard/unknown-key\",\"severity\":\"low\",")
            && out.ends_with(",\"line\":2}]}\n"),
        "{out}"
    );
    let (code, out, _) = run(&["dialects"], b"");
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 6);
}
