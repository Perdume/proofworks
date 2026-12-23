//! The command line: help and version, the exit codes of each command, --json lines, files
//! written by make, standard input.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use mailmerge::json::{self, Json};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_mailmerge"))
}

fn data(scenario: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("data").join(scenario).join("in");
    std::fs::read_dir(dir).unwrap().next().unwrap().unwrap().path()
}

fn run(args: &[&str], stdin: Option<&[u8]>) -> Output {
    let mut c = bin();
    c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(stdin.unwrap_or(b"")).unwrap();
    drop(input);
    child.wait_with_output().unwrap()
}

/// Runs the command with the reader of its output gone before it can write.
fn run_unread(args: &[&str], stdin: &str) -> (Option<i32>, String) {
    let mut c = bin();
    c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    drop(child.stdout.take());
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = child.wait_with_output().unwrap();
    (o.status.code(), text(&o.stderr))
}

fn text(b: &[u8]) -> String {
    String::from_utf8(b.to_vec()).unwrap()
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mailmerge-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

#[test]
fn help_and_version() {
    let h = run(&["--help"], None);
    assert_eq!(h.status.code(), Some(0));
    let help = text(&h.stdout);
    assert!(help.contains("사용법:") && help.contains("종료 코드:") && help.contains("mailmerge check"));
    assert_eq!(run(&["-h"], None).stdout, h.stdout);
    assert_eq!(run(&["check", "--help"], None).stdout, h.stdout);
    assert_eq!(text(&run(&["--version"], None).stdout), "mailmerge 0.1.0\n");
}

#[test]
fn usage_errors_exit_2() {
    for args in [&["frob"][..], &["check", "명단.csv"], &["check", "-t"], &["make", "--no-such-option"], &["--fail-on"]]
    {
        let o = run(args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(o.stdout.is_empty() && !o.stderr.is_empty(), "{args:?}");
    }
    let o = run(&["check", "-t", "{이름}", "/no/such/list.csv"], None);
    assert_eq!(o.status.code(), Some(2));
    let o = run(&["check", "-t", "{a}", "--fail-on", "often", "x.csv"], None);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn check_exit_codes_follow_fail_on() {
    let school = data("school");
    let s = school.to_str().unwrap();
    let t = "{보호자}님, {학생}이/가 가요";
    // no-recipient and bad-phone are high
    assert_eq!(run(&["check", "-t", t, s], None).status.code(), Some(1));
    assert_eq!(run(&["check", "-t", t, "--fail-on", "never", s], None).status.code(), Some(0));
    // the course list by e-mail has only medium findings without its empty and bad rows
    let pasted = "이름\t메일\n김민지\tminji@naver.com\n이도윤\tdoyun@gmail.con\n";
    let o = run(&["check", "--email", "-t", "{이름}님", "-"], Some(pasted.as_bytes()));
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stdout));
    assert!(text(&o.stdout).contains("gmail.com"));
    let o = run(&["check", "--email", "-t", "{이름}님", "--fail-on", "medium", "-"], Some(pasted.as_bytes()));
    assert_eq!(o.status.code(), Some(1));
    // an unreadable list
    let bad = tmp("bad.xlsx");
    std::fs::write(&bad, b"not a workbook").unwrap();
    let o = run(&["check", "-t", "{a}", bad.to_str().unwrap()], None);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stderr).contains("엑셀"));
}

#[test]
fn check_json_is_one_line_per_list() {
    let (a, b) = (data("points"), data("grades"));
    let o = run(
        &[
            "check",
            "--json",
            "-t",
            "{이름}님 {포인트}(으)로",
            "--to",
            "연락처",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
        ],
        None,
    );
    let out = text(&o.stdout);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    let first = json::parse(lines[0]).unwrap();
    assert_eq!(first.get("input").and_then(Json::as_str), a.to_str());
    assert_eq!(first.get("ok").and_then(Json::as_bool), Some(true));
    let msgs = first.get("messages").and_then(Json::as_array).unwrap();
    assert_eq!(msgs[0].get("text").and_then(Json::as_str), Some("홍길동님 1,500으로"));
    // the grades list has no 연락처 column and no 이름 column: high findings
    let second = json::parse(lines[1]).unwrap();
    assert_eq!(second.get("ok").and_then(Json::as_bool), Some(false));
    let rules: Vec<&str> = second
        .get("findings")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .map(|f| f.get("rule").and_then(Json::as_str).unwrap())
        .collect();
    assert!(rules.contains(&"mailmerge/missing-to-column") && rules.contains(&"mailmerge/missing-column"), "{rules:?}");
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn make_writes_files_and_stdout() {
    let src = data("grades");
    let out = tmp("성적 문구.xlsx");
    let o =
        run(&["make", "--fix-josa", "-t", "{성명}과 {과목}", "-o", out.to_str().unwrap(), src.to_str().unwrap()], None);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(&bytes[..2], b"PK");
    let book = mailmerge::read::read("x.xlsx", &bytes).unwrap();
    assert_eq!(book.sheets[0].name, "문구");
    assert_eq!(book.sheets[0].grid[0][..3], ["받는 사람", "문구", "바이트"]);
    assert_eq!(book.sheets[0].grid[1][1], "김하늘과 수학");
    // CSV to standard output, UTF-8 with BOM and CRLF
    let o = run(&["make", "-t", "{성명}과/와 {과목}", "-o", "-", src.to_str().unwrap()], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(o.stdout.starts_with(b"\xEF\xBB\xBF"));
    let stdout_csv = o.stdout.clone();
    let csv = text(&o.stdout[3..]);
    assert!(csv.contains("\r\n") && csv.contains("이준과 영어") && csv.contains("Kim과(와) 과학"), "{csv}");
    // --format wins over the extension
    let out2 = tmp("plain.xlsx");
    let o =
        run(&["make", "-t", "{성명}", "--format", "csv", "-o", out2.to_str().unwrap(), src.to_str().unwrap()], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(std::fs::read(&out2).unwrap().starts_with(b"\xEF\xBB\xBF"));
    // the same options through --opts give the same bytes
    let opts = r#"{"template":"{성명}과/와 {과목}","target":"csv"}"#;
    let o2 = run(&["make", "--opts", opts, "-o", "-", src.to_str().unwrap()], None);
    assert_eq!(o2.stdout, stdout_csv);
}

#[test]
fn count_measures_one_message() {
    let o = run(&["count", &"가".repeat(45)], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(text(&o.stdout).starts_with("90바이트 · 단문(SMS)"));
    let o = run(&["count", "--json", &"가".repeat(46)], None);
    let j = json::parse(text(&o.stdout).trim_end()).unwrap();
    assert_eq!(j.get("bytes").and_then(Json::as_usize), Some(92));
    assert_eq!(j.get("kind").and_then(Json::as_str), Some("lms"));
    assert_eq!(j.get("ok").and_then(Json::as_bool), Some(true));
    // standard input is one message, line breaks included
    let o = run(&["count"], Some("안녕\n하세요 🎉".as_bytes()));
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o.stdout).contains("이모지"));
    let o = run(&["count", &"가".repeat(1001)], None);
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn columns_lists_the_header() {
    let s = data("school");
    let o = run(&["columns", s.to_str().unwrap()], None);
    assert_eq!(o.status.code(), Some(0));
    let out = text(&o.stdout);
    assert!(out.contains("{학생}") && out.contains("3행") && out.contains("휴대폰"), "{out}");
    let o = run(&["columns", "--json", s.to_str().unwrap()], None);
    let j = json::parse(text(&o.stdout).trim_end()).unwrap();
    assert_eq!(j.get("phone_column").and_then(Json::as_str), Some("휴대폰"));
    assert_eq!(j.get("list").and_then(|l| l.get("header_row")).and_then(Json::as_usize), Some(3));
}

#[test]
fn make_says_that_it_guarded_cells() {
    let list = Some("이름,휴대폰,메모\n김민수,010-1111-2222,=1+1\n".as_bytes());
    let o = run(&["make", "-t", "{이름}님", "-o", "-", "-"], list);
    assert_eq!(o.status.code(), Some(0));
    assert!(text(&o.stdout).ends_with(",'=1+1\r\n"), "{}", text(&o.stdout));
    assert!(text(&o.stderr).contains("1칸"), "{}", text(&o.stderr));
    let xlsx = tmp("메모.xlsx");
    let o = run(&["make", "-t", "{이름}님", "-o", xlsx.to_str().unwrap(), "-"], list);
    assert_eq!((o.status.code(), text(&o.stderr)), (Some(0), String::new()));
}

#[test]
fn a_closed_pipe_is_no_error() {
    let list = "이름,휴대폰\n김민수,010-1111-2222\n";
    for args in [
        &["check", "-t", "{이름}님", "-"][..],
        &["check", "--json", "-t", "{이름}님", "-"],
        &["make", "-t", "{이름}님", "-o", "-", "-"],
        &["columns", "-"],
        &["columns", "--json", "-"],
        &["count"],
    ] {
        assert_eq!(run_unread(args, list), (Some(0), String::new()), "{args:?}");
    }
    // the exit code still tells what the check found
    let (code, _) = run_unread(&["check", "-t", "{이름}님", "-"], "이름,휴대폰\n김민수,\n");
    assert_eq!(code, Some(1));
}
