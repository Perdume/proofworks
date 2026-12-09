//! The `saenggibu` command line: one text, a class file, the areas, errors.
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_saenggibu"))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/saenggibu/tests/fixtures").join(name)
}

fn run_stdin(args: &[&str], input: &str) -> (i32, String, String) {
    let mut c = bin().args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

#[test]
fn one_text() {
    let (code, out, _) = run_stdin(&["--area", "behavior"], "친구를 배려하고 성실함.");
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("행동특성 및 종합의견 (2026학년도 학교생활기록부 기재요령): 33바이트 / 한도 900바이트, 13자, 1줄"), "{out}");
    let (code, out, _) = run_stdin(&[], "TOEIC 900점을 받음.");
    assert_eq!(code, 1);
    assert!(out.contains("공인어학시험 'TOEIC'") && out.contains("2026 기재요령 p.18"), "{out}");
    let long = "성실함. ".repeat(200);
    let (code, out, _) = run_stdin(&["--area", "behavior", "--year", "2026"], &long);
    assert_eq!(code, 1);
    assert!(out.contains("한도를 1300바이트 넘었어요.") && out.contains("(문장 끝)"), "{out}");
    let (code, out, _) = run_stdin(&["--newline", "2", "--json"], "가\r\n나");
    assert_eq!(code, 0);
    assert!(out.contains("\"bytes\":8,"), "{out}");
    let (code, out, _) = run_stdin(&["--school", "가람고,가람제"], "가람제 공연을 기획함.");
    assert_eq!(code, 1, "{out}");
}

/// `--json` is one CLI.md line: input, ok, findings, then the page's result
/// (its list of findings as `details`).
#[test]
fn json_lines() {
    let long = "성실함. ".repeat(200);
    let (code, out, _) = run_stdin(&["--area", "behavior", "--json"], &(long + "TOEIC 900점."));
    assert_eq!(code, 1);
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(
        out.starts_with("{\"input\":\"-\",\"ok\":false,\"findings\":[{\"rule\":\"saenggibu/over-limit\",\"severity\":\"high\""),
        "{out}"
    );
    assert!(out.contains("{\"rule\":\"saenggibu/lang-test\",\"severity\":\"high\""), "{out}");
    assert!(out.contains("\"details\":[{\"start\":") && out.contains("\"limit\":900,"), "{out}");
    assert!(!out.contains("\"ok\":true"), "{out}");
    let (code, out, _) = run_stdin(&["--json"], "성실함.");
    assert_eq!(code, 0);
    assert!(out.starts_with("{\"input\":\"-\",\"ok\":true,\"findings\":[],\"year\":"), "{out}");
    let o = bin().args(["--batch"]).arg(fixture("class-high.xlsx")).arg("--json").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(out.lines().count(), 1);
    assert!(out.contains("\"rule\":\"saenggibu/over-limit\",\"severity\":\"high\",\"message\":\"한도 1500바이트를 77바이트 넘었어요 (지금 1577바이트)\",\"cell\":\"C5\",\"row\":5,\"student\":\"3 박서준\",\"column\":\"국어 세특\""), "{out}");
    // a broken workbook: one line with the error, exit 2
    let dir = std::env::temp_dir().join(format!("saenggibu-json-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("broken.xlsx"), b"PK\x03\x04\x14\x00broken").unwrap();
    let o = bin().args(["--batch", "broken.xlsx", "--json"]).current_dir(&dir).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.starts_with("{\"input\":\"broken.xlsx\",\"ok\":false,\"error\":"), "{out}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn class_file() {
    let dir = std::env::temp_dir().join(format!("saenggibu-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let report = dir.join("report.xlsx");
    let o = bin().args(["--batch"]).arg(fixture("class-high.xlsx")).arg("-o").arg(&report).output().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(
        out.starts_with("2026학년도 학교생활기록부 기재요령: 학생 5명, 칸 14개 — 한도 초과 1칸, 금지 의심 6칸(6건), 문제 없음 7칸"),
        "{out}"
    );
    assert!(out.contains("3 박서준 국어 세특 1577바이트/1500 초과"), "{out}");
    assert!(std::fs::read(&report).unwrap().starts_with(b"PK\x03\x04"));
    // switch every checked column off: nothing to report, exit 0
    let o = bin()
        .args(["--batch"])
        .arg(fixture("class-high.xlsx"))
        .args(["--col", "C=none", "--col", "D=none", "--col", "E=none"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stdout));
    // a CP949 CSV, 중학교
    let o = bin().args(["--batch"]).arg(fixture("class-middle.csv")).args(["--level", "middle"]).output().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("학생 3명") && out.contains("2 윤시우"), "{out}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn areas_and_errors() {
    let o = bin().args(["--areas", "--level", "middle"]).output().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("free_career") && !out.contains("(--year 2026 --level high)"), "{out}");
    assert!(out.contains("바이트: 한글 1자 3바이트"), "{out}");
    let (code, _, err) = run_stdin(&["--area", "nope"], "x");
    assert_eq!(code, 2);
    assert!(err.contains("'nope' 영역이 없어요"), "{err}");
    let (code, _, err) = run_stdin(&["--bogus"], "x");
    assert_eq!(code, 2);
    assert!(err.contains("unknown option '--bogus'") && err.contains("Try 'saenggibu --help'."), "{err}");
    let o = bin().args(["--batch", "/nonexistent/file.xlsx"]).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let o = bin().arg("--help").output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let help = String::from_utf8(o.stdout).unwrap();
    assert!(help.starts_with("saenggibu - 생기부 점검기") && help.contains("종료 코드"), "{help}");
    let o = bin().arg("-V").output().unwrap();
    assert_eq!(String::from_utf8(o.stdout).unwrap(), format!("saenggibu {}\n", env!("CARGO_PKG_VERSION")));
    // two files for one text
    let (code, _, err) = run_stdin(&["a.txt", "b.txt"], "");
    assert_eq!(code, 2, "{err}");
}
