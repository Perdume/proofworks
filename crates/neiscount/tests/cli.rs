//! The command line tool: outputs and exit codes.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], input: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_neiscount"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn cli() {
    let (c, o, _) = run(&["count"], "가나다 abc\n");
    assert_eq!((c, o.as_str()), (0, "14 바이트, 8 글자, 2 줄\n"));
    let (c, o, _) = run(&["count", "--newline", "2", "--json"], "가\r\n나");
    assert_eq!((c, o.trim()), (0, r#"{"input":"-","ok":true,"findings":[],"bytes":8,"chars":3,"lines":2,"unspecified":0}"#));
    let (c, o, _) = run(&["count", "--area", "behavior", "--json"], &"가".repeat(301));
    assert_eq!(
        (c, o.trim()),
        (
            1,
            r#"{"input":"-","ok":false,"findings":[{"rule":"neiscount/over-limit","severity":"high","message":"한도 900 바이트를 3 바이트 넘습니다"}],"bytes":903,"chars":301,"lines":1,"unspecified":0,"limit":900,"over":3}"#
        )
    );
    let (c, o, _) = run(&["count", "--area", "behavior", "--year", "2025"], &"가".repeat(301));
    assert!(c == 0 && o.contains("597 바이트 남았습니다"), "{o}");

    let (c, o, _) = run(&["check", "--json"], "토익 점수를 받음.");
    assert_eq!(c, 1);
    assert!(
        o.starts_with(r#"{"input":"-","ok":false,"findings":[{"rule":"neiscount/lang-test","severity":"high","#)
            && o.contains(r#""details":[{"start":0,"end":6,"char_start":0,"char_end":2,"utf16_start":0,"utf16_end":2,"text":"토익","rule":"lang-test""#),
        "{o}"
    );
    let (c, o, _) = run(&["check"], "수학 개념을 탐구함.");
    assert_eq!((c, o.trim()), (0, "2026 고등학교 기재요령 기준으로 찾은 것이 없습니다"));
    let (c, _, _) = run(&["check", "--area", "award_name"], "교내 과학탐구대회 최우수상");
    assert_eq!(c, 0);
    let (c, o, _) = run(&["check", "--school", "가람제,가람고"], "가람제에서 사회를 봄.");
    assert!(c == 1 && o.starts_with("1:1\t재학 학교 정보\t\"가람제\""), "{o}");
    let (c, _, _) = run(&["check", "--level", "중"], "모의고사 성적");
    assert_eq!(c, 0, "mock exams are a high-school item");

    let text = "첫 문장임. 둘째 문장은 조금 더 김.";
    let (c, o, _) = run(&["trim", "--limit", "20"], text);
    assert_eq!((c, o.as_str()), (0, "첫 문장임.\n"));
    let (c, o, _) = run(&["trim", "--limit", "20", "--json"], text);
    assert_eq!(
        (c, o.trim()),
        (0, r#"{"input":"-","ok":true,"findings":[],"cut":14,"kept":14,"total":47,"boundary":"sentence","sentence":14,"word":14,"hard":18}"#)
    );

    let (c, o, _) = run(&["limits", "--level", "middle"], "");
    assert!(
        c == 0 && o.contains("free_career\t자유학기활동상황 진로탐색활동 특기사항\t1000자 = 3000 바이트\tp.162"),
        "{o}"
    );
    let (c, o, _) = run(&["limits", "--json", "--year", "2024"], "");
    assert!(
        c == 0
            && o.starts_with(
                r#"{"year":2024,"level":"high","title":"2024학년도 학교생활기록부 기재요령","newline_bytes":1"#
            )
    );
    let (c, o, _) = run(&["rules"], "");
    assert!(c == 0 && o.lines().count() >= 25);

    for bad in [
        &["nope"][..],
        &["check", "--year", "1999"],
        &["trim"],
        &["count", "--newline", "3"],
        &["check", "--rules", "/nonexistent"],
        &["check", "--area", "nope"],
        &["count", "--area", "volunteer_place"],
    ] {
        let (c, _, e) = run(bad, "x");
        assert_eq!(c, 2, "{bad:?}");
        assert!(!e.is_empty());
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_neiscount"))
        .arg("count")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&[0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(child.wait_with_output().unwrap().status.code(), Some(2), "non-UTF-8 input");
    println!("cli: count, check, trim, limits, rules, exit codes");
}
