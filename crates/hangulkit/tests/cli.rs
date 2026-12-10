//! The command line tool: arguments and stdin, one example per command, errors on stderr.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: Option<&str>) -> (bool, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_hangulkit"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run hangulkit");
    {
        let mut i = c.stdin.take().unwrap();
        if let Some(s) = stdin {
            i.write_all(s.as_bytes()).unwrap();
        }
    }
    let o = c.wait_with_output().unwrap();
    (o.status.success(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

#[test]
fn every_command() {
    let cases: &[(&[&str], &str)] = &[
        (&["disassemble", "값"], "ㄱㅏㅂㅅ\n"),
        (&["assemble", "ㄱㅏㅂㅅ"], "값\n"),
        (&["choseong", "띄어 쓰기"], "ㄸㅇ ㅆㄱ\n"),
        (&["jungseong", "사과"], "ㅏㅘ\n"),
        (&["jongseong", "값싼 옷"], "ㅄㄴ ㅅ\n"),
        (&["remove-last", "값"], "갑\n"),
        (&["josa", "이/가", "사과"], "사과가\n"),
        (&["josa", "으로/로", "URL"], "URL로\n"),
        (&["number", "--spacing", "12345"], "일만 이천삼백사십오\n"),
        (&["mixed", "12345678"], "1,234만5,678\n"),
        (&["amount", "113560"], "일십일만삼천오백육십\n"),
        (&["gongmun", "113,560"], "금113,560원(금일십일만삼천오백육십원)\n"),
        (&["gongmun", "--words", "1100"], "일천일백\n"),
        (&["to-number", "일억이천만"], "120000000\n"),
        (&["days", "10"], "열흘\n"),
        (&["susa", "--classifier", "21"], "스물한\n"),
        (&["seosusa", "2"], "둘째\n"),
        (&["pronounce", "굳이"], "구지\n"),
        (&["romanize", "신라"], "silla\n"),
        (&["qwerty", "dkssud"], "안녕\n"),
        (&["to-qwerty", "안녕"], "dkssud\n"),
    ];
    for (args, want) in cases {
        let (ok, out, err) = run(args, None);
        assert!(ok, "{args:?}: {err}");
        assert_eq!(&out, want, "{args:?}");
    }
    println!("cli: {} commands give their documented answers", cases.len());
}

#[test]
fn stdin_lines_and_search() {
    let (ok, out, _) = run(&["search", "ㄱㅅ"], Some("검색\n사과\n고생\n"));
    assert!(ok);
    assert_eq!(out, "검색\n고생\n");
    let (ok, out, _) = run(&["romanize"], Some("백마\n종로\n"));
    assert!(ok);
    assert_eq!(out, "baengma\njongno\n");
}

#[test]
fn conventions() {
    let (ok, help, err) = run(&["--help"], None);
    assert!(ok && help.contains("usage: hangulkit") && help.contains("exit status") && err.is_empty());
    assert_eq!(run(&["romanize", "--help"], None).1, help);
    let v = format!("hangulkit {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(run(&["--version"], None).1, v);
    assert_eq!(run(&["-V"], None).1, v);
    let (ok, out, err) = run(&["romanize", "--no-such-option"], None);
    assert!(
        !ok && out.is_empty()
            && err.contains("unknown option '--no-such-option'")
            && err.contains("Try 'hangulkit --help'.")
    );
    // `--` makes the rest values; each argument is one input.
    assert_eq!(run(&["disassemble", "--", "--값"], None).1, "--ㄱㅏㅂㅅ\n");
    assert_eq!(run(&["romanize", "백마", "신라"], None).1, "baengma\nsilla\n");
    let (ok, out, _) = run(&["search", "ㄱㅅ"], Some("사과\n"));
    assert!(!ok && out.is_empty(), "search with no match exits 1");
}

#[test]
fn errors() {
    for args in
        [&["days", "31"][..], &["josa", "이/를", "사과"], &["gongmun", "1.5"], &["gongmun", "-5"], &["nope", "x"]]
    {
        let (ok, out, err) = run(args, None);
        assert!(!ok && out.is_empty() && !err.is_empty(), "{args:?} should fail on stderr");
    }
}
