//! The `ipresolve` command line.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: Option<&str>) -> (i32, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ipresolve")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    if let Some(s) = stdin {
        c.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    }
    drop(c.stdin.take());
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap() + &String::from_utf8(o.stderr).unwrap())
}

#[test]
fn table_and_exit_codes() {
    let (code, out) = run(&["0177.0.0.1"], None);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("glibc getaddrinfo           127.0.0.1"), "{out}");
    assert!(out.contains("inet_pton / strict parsers  invalid"), "{out}");
    assert!(out.contains("BLOCK not public: 127.0.0.1 is Loopback"), "{out}");
    let (code, out) = run(&["8.8.8.8", "example.com"], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("ALLOW 8.8.8.8") && out.contains("RESOLVE"), "{out}");
    let (code, out) = run(&["--bogus"], None);
    assert_eq!(code, 2, "{out}");
    let (code, _) = run(&[], None);
    assert_eq!(code, 2);
}

#[test]
fn json_escapes_and_stdin() {
    let (code, out) = run(&["--json", "--escapes", "127.0.0.1\\x20evil.com", "::ffff:7f00:1"], None);
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert!(lines[0].contains("\"glibc_inet_aton\":\"127.0.0.1\"") && lines[0].contains("\"reason\":\"InetAtonPrefix\""), "{out}");
    assert!(lines[1].contains("\"dials\":\"127.0.0.1\"") && lines[1].contains("\"kind\":\"Loopback\""), "{out}");
    let (code, out) = run(&["--json", "-"], Some("8.8.8.8\n2130706433\r\n"));
    assert_eq!(code, 1, "{out}");
    assert_eq!(out.lines().count(), 2);
    assert!(out.contains("\"verdict\":\"allow\"") && out.contains("\"verdict\":\"block\""), "{out}");
    let (code, out) = run(&["--allow-legacy", "010.010.010.010"], None);
    assert_eq!(code, 0, "{out}");
    let (code, out) = run(&["--escapes", "bad\\q"], None);
    assert_eq!(code, 2, "{out}");
}
