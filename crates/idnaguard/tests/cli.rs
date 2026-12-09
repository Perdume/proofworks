//! The command line tool.
use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_idnaguard"))
}

#[test]
fn check_exit_codes() {
    let o = bin().args(["check", "faß.de"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(
        s.contains("DIVERGENT") && s.contains("xn--fa-hia.de") && s.contains("fass.de"),
        "{s}"
    );
    let o = bin().args(["check", "example.com"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn scan_reports_divergent_lines() {
    let mut c = bin()
        .arg("scan")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin
        .take()
        .unwrap()
        .write_all("# allowlist\nexample.com\nfaß.de\nβόλος.com\n☕.example\n".as_bytes())
        .unwrap();
    let o = c.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let s = String::from_utf8(o.stdout).unwrap();
    assert!(s.contains("-:3: faß.de [DIVERGENT]"), "{s}");
    assert!(s.contains("-:4: βόλος.com [DIVERGENT]"), "{s}");
    assert!(!s.contains("example.com [DIVERGENT]"), "{s}");
    assert!(s.contains("scan: 4 domains, 2 DIVERGENT (2 where a non-browser standard resolves a different domain than the browser), 1 partly rejected"), "{s}");
}

#[test]
fn to_ascii_profiles_and_conformance() {
    let o = bin()
        .args(["to-ascii", "--profile", "idna2003", "faß.de"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(o.stdout).unwrap().trim(), "fass.de");
    let o = bin().args(["to-ascii", "faß.de"]).output().unwrap();
    assert_eq!(String::from_utf8(o.stdout).unwrap().trim(), "xn--fa-hia.de");
    let o = bin()
        .args(["to-unicode", "xn--fa-hia.de"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(o.stdout).unwrap().trim(), "faß.de");
    let o = bin()
        .args([
            "conformance",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/IdnaTestV2.txt"),
        ])
        .output()
        .unwrap();
    let s = String::from_utf8(o.stdout).unwrap();
    assert_eq!(o.status.code(), Some(0), "{s}");
    assert!(
        s.contains("19182 checks, 0 failures, exact status codes 19182/19182"),
        "{s}"
    );
}
