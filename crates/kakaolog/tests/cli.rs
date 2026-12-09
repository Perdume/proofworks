//! The command line: table, JSON, summary, forced format, synth, exit codes.

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_kakaolog"))
}

fn data(name: &str) -> String {
    format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn cli() {
    // default table = reviewed fixture table
    let out = bin().arg(data("android-ko-pasted.txt")).output().unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        std::fs::read_to_string(data("android-ko-pasted.expected.tsv")).unwrap()
    );

    // JSON from standard input
    let mut child = bin()
        .arg("--json")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&std::fs::read(data("csv.csv")).unwrap())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(common::json_ok(json.trim_end()), "{json}");
    assert!(
        json.starts_with(
            "{\"input\":\"-\",\"ok\":true,\"findings\":[],\"format\":\"csv\",\"format_label\":\"PC·맥 CSV\",\"encoding\":\"utf-8-bom\""
        ) && json.ends_with("}\n")
            && json.matches('\n').count() == 1,
        "{json}"
    );

    // summary counts doubt reasons
    let out = bin()
        .args(["--summary", &data("pc-ko-pasted.txt")])
        .output()
        .unwrap();
    let s = String::from_utf8(out.stdout).unwrap();
    assert!(
        s.contains("format\tpc-ko\t")
            && s.contains("doubtful\t4\n")
            && s.contains("doubt.day\t3\t"),
        "{s}"
    );

    // forced format: a PC file read as Android has no messages, all lines kept
    let out = bin()
        .args(["--format", "android-ko", &data("pc-ko.txt")])
        .output()
        .unwrap();
    let s = String::from_utf8(out.stdout).unwrap();
    assert!(
        s.lines().filter(|l| !l.starts_with('#')).count() == 1,
        "{s}"
    );
    assert!(s.contains("# unparsed: 4 5 6"), "{s}");

    // JSON findings: one per possibly pasted message, with its reasons
    let path = data("android-ko-pasted.txt");
    let out = bin().args(["--json", &path]).output().unwrap();
    assert!(out.status.success());
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(common::json_ok(json.trim_end()), "{json}");
    assert!(
        json.contains(
            "{\"rule\":\"kakaolog/possibly-pasted\",\"severity\":\"low\",\"message\":\"line 7 may be chat text pasted inside the previous message (order, date, name)\",\"line\":7,\"reasons\":[\"order\",\"date\",\"name\"]}"
        ),
        "{json}"
    );

    // not an export: exit 1, nothing lost
    let mut child = bin()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"hello\nworld\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("# unparsed: 1 2")
    );

    // synth -> read
    for f in ["pc-en", "ios-en", "csv"] {
        let out = bin()
            .args(["synth", "--format", f, "--messages", "50", "--seed", "4"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let chat = kakaolog::parse(&out.stdout);
        assert_eq!((chat.format.id(), chat.messages.len()), (f, 50));
    }

    // the same with --json: ok false, a high finding, exit 1
    let mut child = bin()
        .arg("--json")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"hello\x7f\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(common::json_ok(json.trim_end()), "{json}");
    assert!(
        json.starts_with(
            "{\"input\":\"-\",\"ok\":false,\"findings\":[{\"rule\":\"kakaolog/unknown-format\",\"severity\":\"high\""
        ),
        "{json}"
    );

    // usage and I/O errors: exit 2
    let out = bin().arg("--nope").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        String::from_utf8(out.stderr).unwrap(),
        "kakaolog: unknown option '--nope'\nTry 'kakaolog --help'.\n"
    );
    assert_eq!(
        bin()
            .arg("/nonexistent/chat.txt")
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        bin()
            .args(["synth", "--rate"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
    let out = bin().args(["synth", "--help"]).output().unwrap();
    assert!(out.status.success() && String::from_utf8(out.stdout).unwrap().starts_with("usage:"));
    let out = bin().arg("-V").output().unwrap();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("kakaolog {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        bin()
            .args(["--format", "pager"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
    let out = bin().arg("formats").output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap().lines().count(), 8);
    println!("cli: table, JSON, summary, forced format, exit codes and synth behave as documented");
}
