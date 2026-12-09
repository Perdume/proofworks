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
            "{\"format\":\"csv\",\"format_label\":\"PC·맥 CSV\",\"encoding\":\"utf-8-bom\""
        ),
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

    // not an export: exit 3, nothing lost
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
    assert_eq!(out.status.code(), Some(3));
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

    // usage errors
    assert_eq!(bin().arg("--nope").output().unwrap().status.code(), Some(1));
    assert_eq!(
        bin()
            .args(["--format", "pager"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(1)
    );
    let out = bin().arg("formats").output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap().lines().count(), 8);
    println!("cli: table, JSON, summary, forced format, exit codes and synth behave as documented");
}
