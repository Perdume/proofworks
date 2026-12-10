//! The command line tool: exit codes, text and JSON output, --exclude, --normalize,
//! --fingerprints, paths on standard input, usage errors.
mod common;

use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_simdoc"))
}

fn dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("simdoc-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn file(name: &str, text: &str) -> String {
    let p = dir().join(name);
    std::fs::write(&p, text).unwrap();
    p.to_string_lossy().into_owned()
}

fn run(args: &[&str], stdin: Option<&str>) -> (i32, String, String) {
    let mut c = bin();
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut ch = c.spawn().unwrap();
    if let Some(s) = stdin {
        ch.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    }
    let o = ch.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

const PROMPT: &str = "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오.";
const SHARED: &str = "기후 변화는 먼 미래의 일이 아니라 지금 우리 생활을 바꾸고 있는 현실이다";

#[test]
fn cli() {
    let a = file("a.txt", &format!("{PROMPT}\n나는 이렇게 생각한다. {SHARED}. 그래서 실천이 중요하다."));
    let b = file("b.txt", &format!("{PROMPT}\n첫째,\n{}\n둘째, 끝.", SHARED.replace(' ', "")));
    let c = file("c.txt", &format!("{PROMPT}\n나는 반대 의견을 가지고 있다. 이유는 다음과 같다."));
    let p = file("prompt.txt", PROMPT);

    // Two of three share a passage: exit 1, one pair, the passage shown with line numbers.
    let (code, out, err) = run(&["--exclude", &p, &a, &b, &c], None);
    assert_eq!((code, err.as_str()), (1, ""), "{out}");
    assert!(out.contains("a.txt and ") && out.contains("b.txt share 30 letters in 1 passage"), "{out}");
    assert!(out.contains("a.txt:2 ") && out.contains("b.txt:3 "), "{out}");
    assert!(out.ends_with("3 documents, 1 pair sharing passages (every shared passage of 19 or more letters is found; shorter matches with fewer than 2 fingerprints are hidden)\n"), "{out}");

    // Without --exclude, everyone shares the assignment.
    let (code, out, _) = run(&[&a, &b, &c], None);
    assert_eq!(code, 1);
    assert!(out.contains("3 pairs sharing passages"), "{out}");

    // Nothing shared: exit 0.
    let (code, out, _) = run(&["--exclude", &p, &a, &c], None);
    assert_eq!(code, 0);
    assert!(out.starts_with("2 documents, 0 pairs"), "{out}");

    // JSON: one line, the CLI.md shape, offsets that cut the passage out of the files.
    let (code, out, _) = run(&["--json", "--exclude", &p, &a, &b, &c], None);
    assert_eq!(code, 1);
    assert_eq!(out.matches('\n').count(), 1);
    assert!(common::json_ok(out.trim_end()), "{out}");
    assert!(out.starts_with(&format!("{{\"input\":[\"{a}\",\"{b}\",\"{c}\"],\"ok\":false,\"findings\":[{{\"rule\":\"simdoc/shared-passage\",\"severity\":\"medium\"")), "{out}");
    let span = out.split("\"spans\":[{").nth(1).unwrap();
    let num = |key: &str| -> Vec<usize> {
        let v = span.split(&format!("\"{key}\":[")).nth(1).unwrap().split(']').next().unwrap();
        v.split(',').map(|x| x.parse().unwrap()).collect()
    };
    let (ra, rb) = (num("a"), num("b"));
    let (ta, tb) = (std::fs::read_to_string(&a).unwrap(), std::fs::read_to_string(&b).unwrap());
    assert_eq!(&ta[ra[0]..ra[1]], SHARED);
    assert_eq!(&tb[rb[0]..rb[1]], SHARED.replace(' ', ""));
    let a16 = num("a16");
    let units: Vec<u16> = ta.encode_utf16().collect();
    assert_eq!(String::from_utf16(&units[a16[0]..a16[1]]).unwrap(), SHARED);
    let (code, out, _) = run(&["--json", "--exclude", &p, &a, &c], None);
    assert_eq!(code, 0);
    assert!(out.contains("\"ok\":true,\"findings\":[]") && out.contains("\"pairs\":[]"), "{out}");

    // --normalize and --fingerprints.
    let (code, out, _) = run(&["--normalize", &b], None);
    assert_eq!(
        (code, out.as_str()),
        (0, format!("{}첫째{}둘째끝\n", PROMPT.replace([' ', '.'], ""), SHARED.replace(' ', "")).as_str())
    );
    let (code, out, _) = run(&["--fingerprints", "--exclude", &p, &a], None);
    assert_eq!(code, 0);
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines.len() > 5 && lines.iter().all(|l| l.starts_with(&a) && l.split('\t').nth(2).unwrap().len() == 16));
    // -k and -w move the threshold; --keep-case keeps A and a apart.
    let (_, out, _) = run(&["-k", "5", "-w", "3", &a, &b], None);
    assert!(out.contains("every shared passage of 7 or more letters"), "{out}");
    let up = file("up.txt", "ABCDEFGHIJKLMNOPQRSTUVWXYZ");
    let lo = file("lo.txt", "abcdefghijklmnopqrstuvwxyz");
    assert_eq!(run(&[&up, &lo], None).0, 1);
    assert_eq!(run(&["--keep-case", &up, &lo], None).0, 0);
    let fw = file("fw.txt", "ＡＢＣＤＥＦＧＨＩＪＫＬＭＮＯＰＱＲＳＴＵＶＷＸＹＺ");
    assert_eq!(run(&[&fw, &up], None).0, 1);
    assert_eq!(run(&["--keep-width", &fw, &up], None).0, 0);

    // Paths on standard input, one per line; - for one document on standard input.
    let (code, out, _) = run(&["--exclude", &p], Some(&format!("{a}\n\n{b}\r\n{c}\n")));
    assert_eq!(code, 1);
    assert!(out.contains("3 documents, 1 pair"), "{out}");
    let (code, out, _) = run(&["--exclude", &p, &a, "-"], Some(&std::fs::read_to_string(&b).unwrap()));
    assert_eq!(code, 1);
    assert!(out.contains(" and - share 30 letters"), "{out}");

    // Usage errors and unreadable files: exit 2, a line on stderr, nothing on stdout.
    for args in [
        vec!["--no-such-option"],
        vec![a.as_str()],
        vec!["-k", "0", a.as_str(), b.as_str()],
        vec!["--min-shared", "x", a.as_str(), b.as_str()],
        vec!["--exclude"],
        vec!["--normalize"],
        vec![a.as_str(), "/no/such/file"],
        vec!["-", "-"],
    ] {
        let (code, out, err) = run(&args, None);
        assert_eq!(code, 2, "{args:?}: {out} {err}");
        assert!(out.is_empty() && err.starts_with("simdoc: "), "{args:?}: {err}");
    }
    let bad = dir().join("bad.txt");
    std::fs::write(&bad, b"\xff\xfe not utf-8").unwrap();
    let (code, _, err) = run(&[&a, bad.to_str().unwrap()], None);
    assert_eq!(code, 2);
    assert!(err.contains("not UTF-8"), "{err}");
    let (code, out, _) = run(&["--help"], None);
    assert!(code == 0 && out.contains("usage:") && out.contains("exit status:"));
    println!(
        "cli: exit codes, text and JSON (byte and UTF-16 offsets cut the passage out of the files), --exclude, --normalize, --fingerprints, -k/-w, --keep-case/--keep-width, paths on standard input, 9 usage errors"
    );
}
