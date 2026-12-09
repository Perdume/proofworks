//! The command line: scan, mask with a table, restore.
use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], input: &str) -> (String, String, bool) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_kpii")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap(), o.status.success())
}

#[test]
fn cli() {
    let doc = "고객 홍길동님 010-1234-5678, 주민번호 900101-1234568\n";
    let (out, _, ok) = run(&["scan"], doc);
    assert!(ok);
    assert_eq!(out.lines().count(), 3, "{out}");
    assert!(out.contains("\trrn\thigh\trrn-checksum\t900101-1234568"));
    let (out, _, ok) = run(&["mask"], doc);
    assert!(ok && out == "고객 홍*동님 010-****-5678, 주민번호 900101-1******\n", "{out}");
    let dir = std::env::temp_dir().join(format!("kpii-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tab = dir.join("t.tsv");
    let tab = tab.to_str().unwrap();
    let (masked, _, ok) = run(&["mask", "--style", "token", "--table", tab], doc);
    assert!(ok && masked.contains("[이름_1]님 [전화번호_1]"), "{masked}");
    let reply = masked.replace("[이름_1]", "［이름 1］");
    let (back, _, ok) = run(&["restore", "--table", tab], &reply);
    assert!(ok && back == doc, "{back}");
    let (_, err, ok) = run(&["mask", "--style", "token"], doc);
    assert!(!ok && err.contains("--table"));
    let (out, _, _) = run(&["scan", "--csv"], "이름,연락처\n김철수,1098765432\n");
    assert!(out.contains("name\thigh\theader\t김철수") && out.contains("phone\tmedium\texcel-zero"), "{out}");
    std::fs::remove_dir_all(&dir).ok();
    println!("cli: scan, mask, token table, restore of assistant-style tokens, csv");
}
