//! The `gongmun` command line.
use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], input: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_gongmun"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn cli() {
    let (code, out, _) = run(&["check", "--fragment"], "일시: 2026.12.9(목) 오후 3시");
    assert_eq!(code, 1);
    assert!(
        out.contains("1:5\tdate\terror\t\"2026.12.9\"\t\"2026. 12. 9.\""),
        "{out}"
    );
    assert!(out.contains("date-weekday") && out.contains("time"));
    let (code, out, _) = run(&["check", "--fragment"], "일시: 2026. 12. 9.(수) 15:00");
    assert_eq!((code, out.as_str()), (0, ""));
    let (code, out, _) = run(&["fix"], "회의는 2026.12.9 오후 3시에 합니다.");
    assert_eq!(code, 0);
    assert_eq!(out, "회의는 2026. 12. 9. 15:00에 합니다.  끝.");
    let (_, out, _) = run(
        &["fix", "--rules", "date", "--fragment"],
        "2026.12.9 오후 3시",
    );
    assert_eq!(out, "2026. 12. 9. 오후 3시");
    let (_, out, _) = run(&["fix", "--fragment"], "교장선생님");
    assert_eq!(out, "교장");
    let (_, out, _) = run(&["fix", "--fragment", "--petition"], "교장선생님");
    assert_eq!(out, "교장선생님");
    let (_, out, _) = run(&["fix", "--fragment", "--colon-both"], "장소 : 본관");
    assert_eq!(out, "장소 : 본관");
    let (code, out, _) = run(&["amount", "113560", "1,100"], "");
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "금113,560원(금일십일만삼천오백육십원)\t일십일만삼천오백육십\n금1,100원(금일천일백원)\t일천일백\n"
    );
    let (code, out, _) = run(&["check", "--json", "--fragment"], "장소:본관");
    assert_eq!(code, 1);
    assert!(
        out.starts_with("{\"input\":\"-\",\"ok\":false,\"findings\":[{\"rule\":\"gongmun/colon\",\"severity\":"),
        "{out}"
    );
    assert!(
        out.contains("\"details\":[{\"start\":6,\"end\":7,\"u16_start\":2,\"u16_end\":3,\"rule\":\"colon\""),
        "{out}"
    );
    let (code, out, _) = run(&["rules", "--json"], "");
    assert_eq!(code, 0);
    assert!(out.contains("\"id\":\"amount\"") && out.contains("49쪽"));
    let (code, _, err) = run(&["fix", "--rules", "nope"], "");
    assert_eq!(code, 2);
    assert!(err.contains("unknown rule nope"));
    // BOM and CRLF survive
    let (_, out, _) = run(
        &["fix", "--fragment"],
        "\u{feff}장소:본관\r\n일시: 2026.1.5\r\n",
    );
    assert_eq!(out, "장소: 본관\r\n일시: 2026. 1. 5.\r\n");
    println!(
        "cli: check (text, json, exit codes), fix (rules, options), amount, rules, BOM and CRLF"
    );
}
