//! The `pwko` command line: check, decode, encode, rules, exit codes, JSON
//! lines and standard input.
mod common;

use common::json_ok;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: Option<&str>) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pwko"));
    c.args(args).stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    if let Some(s) = stdin {
        use std::io::Write;
        child.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    }
    let o = child.wait_with_output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

const STRONG: &str = "검은 고양이가 2시에 우산을 샀다";

#[test]
fn help_version_and_usage_errors() {
    let (code, out, _) = run(&["--help"], None);
    assert_eq!(code, 0);
    assert!(out.starts_with("usage:") && out.contains("pwko check") && out.contains("Exit status:"));
    let (code, out, _) = run(&["-V"], None);
    assert_eq!((code, out.trim()), (0, "pwko 0.1.0"));
    for args in [
        &["--frobnicate"][..],
        &["check", "--min-score", "5", "x"],
        &["check", "--min-score"],
        &["rules", "x"],
        &["fly"],
        &[],
    ] {
        let (code, out, err) = run(args, None);
        assert_eq!(code, 2, "{args:?}");
        assert!(out.is_empty() && err.starts_with("pwko: "), "{args:?}: {err}");
    }
}

#[test]
fn check_exit_codes_follow_min_score() {
    let (code, out, _) = run(&["check", "dkssud1234"], None);
    assert_eq!(code, 1);
    assert!(out.starts_with("dkssud1234: 점수 1/4 (약함, 기준 미달)"), "{out}");
    assert!(out.contains("  0-6 'dkssud': 한글 '안녕'을 영문 자판으로 친 것이에요 [pwko/korean-keyboard]"), "{out}");
    assert!(out.contains("  맞히는 시간: "));
    assert_eq!(run(&["check", "--min-score", "1", "dkssud1234"], None).0, 0);
    assert_eq!(run(&["check", "--min-score", "2", "dkssud1234"], None).0, 1);
    let (code, out, _) = run(&["check", STRONG], None);
    assert_eq!(code, 0);
    assert!(out.contains("점수 4/4 (아주 강함, 통과)"));
    // One weak password among strong ones fails the run.
    assert_eq!(run(&["check", STRONG, "01012345678"], None).0, 1);
    // `--` ends the options: a password may start with a dash.
    assert_eq!(run(&["check", "--min-score", "0", "--", "--json"], None).0, 0);
}

#[test]
fn check_json_is_one_line_per_password() {
    let (code, out, _) = run(&["check", "--json", "dkssud950315", STRONG], None);
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    for l in &lines {
        assert!(json_ok(l), "{l}");
    }
    assert!(lines[0].starts_with(
        "{\"input\":\"dkssud950315\",\"ok\":false,\"findings\":[{\"rule\":\"pwko/weak\",\"severity\":\"high\""
    ));
    assert!(lines[0].contains("{\"rule\":\"pwko/korean-keyboard\",\"severity\":\"high\",\"message\":\"한글 '안녕'을 영문 자판으로 친 것이에요\",\"start\":0,\"end\":6,\"token\":\"dkssud\"}"));
    assert!(lines[0].contains("\"rule\":\"pwko/birthday\""));
    assert!(
        lines[0].contains(",\"score\":") && lines[0].contains("\"crack_times\":{\"online_throttled\":{\"seconds\":")
    );
    assert!(lines[0].ends_with(",\"chars\":12,\"analyzed\":12}"));
    assert!(lines[1].starts_with(&format!(
        "{{\"input\":\"{STRONG}\",\"ok\":true,\"findings\":[{{\"rule\":\"pwko/korean-word\",\"severity\":\"low\""
    )));
    // --zxcvbn: zxcvbn's patterns only.
    let (_, out, _) = run(&["check", "--json", "--zxcvbn", "dkssud950315"], None);
    assert!(!out.contains("korean-keyboard") && out.contains("\"rule\":\"pwko/date\""), "{out}");
}

#[test]
fn passwords_from_standard_input() {
    let (code, out, _) = run(&["check", "--json"], Some("dkssud\r\n\n\n9503151234567\n"));
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert!(lines[0].starts_with("{\"input\":\"dkssud\",\"ok\":false"));
    assert!(lines[1].contains("\"rule\":\"pwko/rrn\",\"severity\":\"high\""));
    let (code, out, _) = run(&["check"], Some(""));
    assert_eq!((code, out.as_str()), (0, ""));
    let (code, out, _) = run(&["check", "--min-score", "4"], Some(&format!("{STRONG}\n")));
    assert_eq!(code, 0, "{out}");
}

#[test]
fn decode_encode_and_rules() {
    let (code, out, _) = run(&["decode", "dkssud", "tkfkdgo", "rt", "Rhcl1"], None);
    assert_eq!((code, out.as_str()), (0, "안녕\n사랑해\nㄱㅅ\n꼬치1\n"));
    let (code, out, _) = run(&["encode", "안녕", "ㅂㅈㄷㄱ쇼", "a1"], None);
    assert_eq!((code, out.as_str()), (0, "dkssud\nqwerty\na1\n"));
    let (_, out, _) = run(&["decode"], Some("gksrmf\nqlalfqjsgh\n"));
    assert_eq!(out, "한글\n비밀번호\n");
    let (code, out, _) = run(&["rules"], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), pwko::RULES.len());
    assert!(out.lines().all(|l| l.split('\t').count() == 3 && l.contains("\tpwko/")));
    assert!(out.contains("pwko/korean-keyboard") && out.contains("pwko/rrn"));
    println!("cli: check (text, --json, --min-score, --zxcvbn, standard input), decode, encode, rules, exit codes");
}
