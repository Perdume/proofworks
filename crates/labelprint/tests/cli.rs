//! The command line: commands, exit statuses, JSON lines, the printout file.

use std::io::Write;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_labelprint");
const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/labelprint/tests/fixtures/");

fn run(args: &[&str]) -> (i32, String, String) {
    let o = Command::new(BIN).args(args).output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

#[test]
fn check_exit_and_json() {
    let f = format!("{FIX}주소록.xlsx");
    let (rc, out, _) = run(&["check", &f]);
    assert_eq!(rc, 1, "medium notes fail by default");
    assert!(out.contains("주소 18곳") && out.contains("13행"));
    let (rc, _, _) = run(&["check", "--fail-on", "high", &f]);
    assert_eq!(rc, 0);
    let (rc, out, _) = run(&["check", "--json", "--fail-on", "never", &f, &format!("{FIX}거래처-2003.xls")]);
    assert_eq!(rc, 0);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    for l in &lines {
        let v = labelprint::jv::parse(l.as_bytes()).unwrap();
        assert_eq!(labelprint::jv::bool_of(&v, "ok", false), true);
        assert!(labelprint::jv::get(&v, "input").is_some());
    }
    let (rc, out, _) = run(&["check", "--json", "/no/such/file"]);
    assert_eq!((rc, out.as_str()), (2, ""));
    let (rc, _, err) = run(&["check", "--fail-on", "sometimes", &f]);
    assert_eq!(rc, 2);
    assert!(err.contains("--fail-on"));
}

#[test]
fn print_writes_the_page() {
    let dir = std::env::temp_dir().join(format!("labelprint-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("labels.html");
    let (rc, _, err) = run(&["print", "--template", "a4-24", "--start", "3", "-o", out.to_str().unwrap(), &format!("{FIX}주소록.xlsx")]);
    assert_eq!(rc, 0, "{err}");
    assert!(err.contains("라벨 18개"));
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.starts_with("<!DOCTYPE html>") && html.contains("@page{size:210mm 297mm;margin:0}"));
    let (rc, stdout, _) = run(&["print", "--grid", "2,3,90,80,10,10,100,90", &format!("{FIX}거래처-2003.xls")]);
    assert_eq!(rc, 0);
    assert!(stdout.contains("data-template=\"custom\""));
    let (rc, _, err) = run(&["print", "--grid", "2,3,90", &format!("{FIX}거래처-2003.xls")]);
    assert_eq!(rc, 2);
    assert!(err.contains("8 numbers"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layout_json_and_overflow() {
    let (rc, out, _) = run(&["layout", "--json", "--template", "a4-65", "--map", "name=2,address=3", &format!("{FIX}거래처-2003.xls")]);
    assert_eq!(rc, 0);
    let v = labelprint::jv::parse(out.trim_end().as_bytes()).unwrap();
    assert_eq!(labelprint::jv::arr_of(&v, "boxes").len(), 6);
    // a cell too small for a long address: exit 1 and an overflow note
    let dir = std::env::temp_dir().join(format!("labelprint-cli2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("long.csv");
    let long = "경상남도 창원시 의창구 중앙대로 300 경상남도청 본관 별관 사이 연결통로 지나 세 번째 문 행정지원과 사무실 옆 민원 안내실 앞 접수대 (사림동) ".repeat(3);
    std::fs::write(&f, format!("이름,주소\n김민준,{long}\n")).unwrap();
    let (rc, out, _) = run(&["layout", "--json", "--template", "a4-65", "--max-pt", "6", f.to_str().unwrap()]);
    assert_eq!(rc, 1);
    assert!(out.contains("\"ok\":false") && out.contains("labelprint/overflow"));
    let (rc, _, _) = run(&["layout", f.to_str().unwrap()]);
    assert_eq!(rc, 2, "layout needs --json");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn listings() {
    let (rc, out, _) = run(&["templates"]);
    assert_eq!(rc, 0);
    assert!(out.lines().count() == 10 && out.contains("a4-14"));
    let (rc, out, _) = run(&["templates", "--json"]);
    assert_eq!(rc, 0);
    assert!(out.contains("\"default\":\"a4-14\""));
    let (rc, out, _) = run(&["checks"]);
    assert_eq!(rc, 0);
    assert_eq!(out.lines().count(), labelprint::check::CHECKS.len());
    let (rc, _, err) = run(&["frobnicate"]);
    assert_eq!(rc, 2);
    assert!(err.contains("unknown command"));
}

#[test]
fn a_closed_pipe_is_no_error() {
    // the reader of the output is gone before the command can write
    let run = |args: &[&str], stdin: &str| {
        let mut c = Command::new(BIN);
        c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        drop(child.stdout.take());
        // the listings read no input
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        let o = child.wait_with_output().unwrap();
        (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let list = "이름,우편번호,주소\n김민준,06234,서울특별시 강남구 테헤란로 123\n";
    for args in [
        &["check", "-"][..],
        &["check", "--json", "-"],
        &["layout", "--json", "-"],
        &["print", "-"],
        &["templates"],
        &["templates", "--json"],
        &["checks"],
    ] {
        assert_eq!(run(args, list), (0, String::new()), "{args:?}");
    }
    // the exit status still tells what the check found
    assert_eq!(run(&["check", "-"], "이름,우편번호,주소\n김민준,135-080,서울특별시 강남구 테헤란로 123\n").0, 1);
}
