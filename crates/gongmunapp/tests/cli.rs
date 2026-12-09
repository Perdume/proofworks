//! The `gongmunapp` command line: report and exit codes, fix to a file,
//! the converters, diff, raw operations and errors.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_gongmunapp"))
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/gongmun/tests/fixtures")
        .join(name)
}

fn run(args: &[&str], stdin: &str) -> (i32, String, String) {
    let mut c = bin()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

#[test]
fn check_reports_in_korean_and_sets_the_exit_code() {
    let f = fixture("01-meeting.txt");
    let (code, out, _) = run(&["check", f.to_str().unwrap()], "");
    assert_eq!(code, 1);
    assert!(
        out.contains("01-meeting.txt: 9건 (바로 고칠 수 있는 것 9건)"),
        "{out}"
    );
    assert!(
        out.contains("6번째 줄 · 요일 · ‘목’ → ‘수’")
            && out.contains("2027년 1월 13일은 수요일입니다"),
        "{out}"
    );
    // 민원 문서 모드 / 쌍점 양쪽 띄움 clear the two setting fixtures
    let p = fixture("05-petition.txt");
    let (code, out, _) = run(&["check", "--petition", p.to_str().unwrap()], "");
    assert_eq!(
        (code, out.trim_end()),
        (0, format!("{}: 고칠 곳이 없어요.", p.display()).as_str())
    );
    let c = fixture("10-colon-both.txt");
    assert_eq!(
        run(&["check", "--colon-both", c.to_str().unwrap()], "").0,
        0
    );
    // advice only: exit 0
    let (code, out, _) = run(&["check", "--fragment"], "금번 행사");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("-: 1건"), "{out}");
    // standard input, a fragment
    let (code, out, _) = run(&["check", "--fragment"], "2026. 12. 9.(수) 15:00");
    assert_eq!((code, out.as_str()), (0, "-: 고칠 곳이 없어요.\n"));
}

#[test]
fn fix_writes_the_text_and_says_what_is_left() {
    let dir = std::env::temp_dir().join(format!("gongmunapp-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("fixed.txt");
    let f = fixture("08-period.txt");
    let (code, stdout, stderr) = run(
        &["fix", f.to_str().unwrap(), "-o", out.to_str().unwrap()],
        "",
    );
    assert_eq!((code, stdout.as_str()), (0, ""));
    assert!(stderr.contains("직접 판단할 것 1건"), "{stderr}");
    let fixed = std::fs::read_to_string(&out).unwrap();
    assert!(fixed.contains("  나. 운영 시간: 09:00~13:30\n"), "{fixed}");
    // CRLF and BOM kept
    let (_, crlf, _) = run(&["fix", "--fragment"], "\u{feff}일시 : 2026.12.9\r\n");
    assert_eq!(crlf, "\u{feff}일시: 2026. 12. 9.\r\n");
    // only some rules
    let (_, only, _) = run(
        &["fix", "--rules", "date", "--fragment"],
        "일시 : 2026.12.9",
    );
    assert_eq!(only, "일시 : 2026. 12. 9.");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn converters_and_diff() {
    let (code, out, _) = run(&["amount", "113560", "일억일만", "21,345천원"], "");
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "금113,560원(금일십일만삼천오백육십원)\n금100,010,000원(금일억일만원)\n금21,345,000원(금이천일백삼십사만오천원)\n"
    );
    let (code, _, err) = run(&["amount", "열 냥"], "");
    assert_eq!(code, 2);
    assert!(err.contains("금액으로 읽을 수 없어요"), "{err}");
    let (_, out, err) = run(
        &["datetime", "--weekday", "2026-12-09", "오후 3시,", "3시"],
        "",
    );
    assert_eq!(out, "2026. 12. 9.(수) 15:00, 3시\n");
    assert!(err.contains("‘3시’"), "{err}");
    let dir = std::env::temp_dir().join(format!("gongmunapp-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a"), "일시: 2026.12.9\n").unwrap();
    std::fs::write(dir.join("b"), "일시: 2026. 12. 9.\n").unwrap();
    let (_, out, _) = run(
        &[
            "diff",
            dir.join("a").to_str().unwrap(),
            dir.join("b").to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(out, "일시: 2026.{+ +}12.{+ +}9{+.+}\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn raw_operations_and_errors() {
    let (code, out, _) = run(
        &["op", "fix", "--opts", r#"{"require_end":false}"#],
        "2026.12.9",
    );
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "{\"changed\":true,\"left\":0,\"left_fixable\":0}\n2026. 12. 9."
    );
    let (code, out, _) = run(&["op", "rules"], "");
    assert_eq!(code, 0);
    assert!(out.starts_with("{\"rules\":[{\"id\":\"date\""), "{out}");
    let (code, out, _) = run(&["op", "nope"], "");
    assert_eq!(code, 1);
    assert!(out.starts_with("{\"error\":\"op\""));
    for args in [
        &["frobnicate"][..],
        &["check", "--nope"],
        &["fix", "--rules", "nope"],
        &["fix", "a", "b"],
        &["amount"],
        &["diff", "x"],
        &["check", "/nonexistent/file.txt"],
    ] {
        let (code, _, err) = run(args, "");
        assert_eq!(code, 2, "{args:?}");
        assert!(err.starts_with("gongmunapp: "), "{args:?}: {err}");
    }
    let (code, out, _) = run(&["--help"], "");
    assert_eq!(code, 0);
    assert!(out.contains("gongmunapp check"));
}
