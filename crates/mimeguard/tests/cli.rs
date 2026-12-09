//! The `mimeguard` binary: commands, exit codes, escapes, stdin, JSON.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: Option<&[u8]>) -> (i32, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_mimeguard"));
    c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    {
        let mut i = child.stdin.take().unwrap();
        if let Some(b) = stdin {
            i.write_all(b).unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    let mut s = String::from_utf8(out.stdout).unwrap();
    s.push_str(&String::from_utf8(out.stderr).unwrap());
    (out.status.code().unwrap(), s)
}

#[test]
fn check_flags_and_passes() {
    let (code, out) = run(&["check", "text/html;test;charset=gbk"], None);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("browser: text/html;charset=gbk  (decodes as GBK)"), "{out}");
    assert!(out.contains("go:charset-hidden"), "{out}");
    let (code, out) = run(&["check", "text/html; charset=utf-8"], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("OK      all parsers agree"), "{out}");
    let (code, out) = run(&["check", "--json", "bogus"], None);
    assert_eq!(code, 1);
    assert!(out.contains("\"browser\":null") && out.contains("\"consistent\":false") && out.contains("go:accepts-what-browser-rejects"), "{out}");
    let (code, out) = run(&["check", "--escaped", "text/plain;charset*=a%00b''x"], None);
    assert_eq!(code, 1);
    assert!(out.contains("get_content_charset() raises ValueError") && out.contains("python:raises"), "{out}");
}

#[test]
fn canon_repair_parse_headers() {
    let (code, out) = run(&["canon", "Text/HTML; Charset=\"utf-8\""], None);
    assert_eq!((code, out.as_str()), (0, "text/html;charset=utf-8\n"));
    let (code, out) = run(&["canon", "text/html;charset =gbk"], None);
    assert_eq!(code, 1);
    assert!(out.starts_with("REFUSED expected-equals at byte 17"), "{out}");
    let (code, out) = run(&["repair", "text/plain;charset=gbk", "text/html"], None);
    assert_eq!((code, out.as_str()), (0, "text/html\n"));
    let (code, out) = run(&["repair", "text/html;charset*=utf-8''x;charset=\"a\\\\b\""], None);
    assert_eq!(code, 0);
    assert!(out.starts_with("text/html\n") && out.contains("dropped charset*=utf-8''x") && out.contains("dropped charset=a\\x5cb"), "{out}");
    let (code, out) = run(&["repair", "nonsense"], None);
    assert_eq!(code, 1);
    assert!(out.contains("nosniff"));
    let (code, out) = run(&["parse", "--escaped", "TEXT/HTML;CHARSET=GBK\\xe9;x=\\x0b"], None);
    assert_eq!((code, out.as_str()), (0, "text/html;charset=\"GBK\\xe9\"\tessence=text/html\tcharset=GBK\\xe9\tdecoder=-\n"));
    let (code, out) = run(&["parse", "TEXT/HTML;CHARSET=\" GBK\""], None);
    assert_eq!((code, out.as_str()), (0, "text/html;charset=\" GBK\"\tessence=text/html\tcharset= GBK\tdecoder=GBK\n"));
    let (code, out) = run(&["headers", "text/html;charset=gbk", "text/plain"], None);
    assert_eq!(code, 1);
    assert!(out.contains("browser: text/plain") && out.contains("browser:browser-list"), "{out}");
}

#[test]
fn stdin_lines_and_errors() {
    let (code, out) = run(&["canon"], Some(b"a/b\r\nA/B ; x=\"y\"\nbad\n"));
    assert_eq!(code, 1);
    assert_eq!(out, "a/b\na/b;x=y\nREFUSED no-slash at byte 3: bad\n");
    let (code, out) = run(&["check"], Some(b"text/plain\n"));
    assert_eq!(code, 0, "{out}");
    let (code, out) = run(&["frobnicate"], None);
    assert_eq!(code, 2);
    assert!(out.contains("unknown command"));
    let (code, out) = run(&["check", "--escaped", "\\q"], None);
    assert_eq!(code, 2);
    assert!(out.contains("bad escape"));
    let (code, out) = run(&[], None);
    assert_eq!(code, 2);
    assert!(out.contains("missing command") && out.contains("Try 'mimeguard --help'."), "{out}");
}
