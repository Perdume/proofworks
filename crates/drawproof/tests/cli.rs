//! The command line tool, end to end: secret, roster, announce, draw, verify.
use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_drawproof"))
}

fn run(args: &[&str], stdin: Option<&str>) -> (i32, String, String) {
    let mut c = bin();
    c.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut ch = c.spawn().unwrap();
    if let Some(s) = stdin {
        ch.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    } else {
        drop(ch.stdin.take());
    }
    let o = ch.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

#[test]
fn end_to_end() {
    let dir = std::env::temp_dir().join(format!("drawproof-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = |n: &str| dir.join(n).to_string_lossy().into_owned();
    std::fs::write(p("roster.txt"), "김민수\r\n 이서연 \r\n박지훈\r\n\r\n최유진\r\n정하은\r\n김민수\r\n").unwrap();

    let (code, secret, _) = run(&["secret"], None);
    assert_eq!(code, 0);
    let secret = secret.trim().to_string();
    assert_eq!(secret.len(), 32);

    let (code, out, _) = run(&["roster", &p("roster.txt")], None);
    assert_eq!(code, 0);
    assert!(out.starts_with("6 entries\nsha256 "), "{out}");
    assert!(out.contains("same name: #1 = #6 (김민수)"), "{out}");
    let (_, lines, _) = run(&["roster", &p("roster.txt"), "--print"], None);
    assert_eq!(lines, "김민수\n이서연\n박지훈\n최유진\n정하은\n김민수\n");
    let (_, sum, _) = run(&["sha256", "-"], Some(&lines));
    assert!(out.contains(sum.split(' ').next().unwrap()), "roster hash = sha256sum of the clean lines");

    let (code, ann, err) = run(
        &[
            "announce",
            "--title",
            "경품 추첨",
            "--roster",
            &p("roster.txt"),
            "--secret",
            &secret,
            "--tier",
            "1 1등",
            "--tier",
            "2 2등",
            "--beacon",
            "로또 번호 (예시)",
        ],
        None,
    );
    assert_eq!(code, 0, "{err}");
    assert!(ann.contains("kind: tiers\ntier: 1 1등\ntier: 2 2등\n"), "{ann}");
    assert!(ann.contains("beacon-format: numbers\n"), "{ann}");
    let fingerprint = err.trim().rsplit(' ').next().unwrap().to_string();
    std::fs::write(p("ann.txt"), &ann).unwrap();

    // The secret must match the commitment, the roster the announced one.
    let (code, _, err) = run(
        &["draw", &p("ann.txt"), "--roster", &p("roster.txt"), "--secret", "wrong", "--beacon-value", "1 2 3"],
        None,
    );
    assert_eq!(code, 2);
    assert!(err.contains("commitment"), "{err}");

    let (code, rec, err) = run(
        &["draw", &p("ann.txt"), "--roster", &p("roster.txt"), "--secret", &secret, "--beacon-value", "03, 11, 19 + 7"],
        None,
    );
    assert_eq!(code, 0, "{err}");
    assert!(rec.contains("beacon-value: 3 11 19 7\n"), "{rec}");
    std::fs::write(p("rec.txt"), &rec).unwrap();

    let (code, out, _) = run(&["verify", &p("rec.txt"), "--published", &fingerprint[..16]], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.ends_with("VERIFIED\n") && out.contains("ok   published"), "{out}");
    let (code, out, _) = run(&["verify", "-", "--json"], Some(&rec));
    assert_eq!(code, 0);
    assert!(out.starts_with("{\"input\":\"-\",\"ok\":true,\"findings\":["), "{out}");
    assert!(out.contains("],\"checks\":[{\"id\":"), "{out}");

    // A result line swapped: refused, exit 1.
    let lines: Vec<&str> = rec.lines().collect();
    let k = lines.iter().position(|l| l.starts_with("tier 2: ")).unwrap();
    let mut t: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
    let (a, b) = (t[k + 1].split_once(". ").unwrap().1.to_string(), t[k + 2].split_once(". ").unwrap().1.to_string());
    t[k + 1] = format!("1. {b}");
    t[k + 2] = format!("2. {a}");
    let (code, out, _) = run(&["verify", "-"], Some(&(t.join("\n") + "\n")));
    assert_eq!(code, 1);
    assert!(out.contains("FAIL result") && out.ends_with("NOT VERIFIED\n"), "{out}");

    // Errors are exit 2 with a message.
    let (code, _, err) =
        run(&["announce", "--title", "x", "--roster", &p("roster.txt"), "--secret", "s3cret!", "--pick", "9"], None);
    assert_eq!(code, 2);
    assert!(err.contains("count: 9 is not in 1..=6"), "{err}");
    let (code, _, _) = run(&["nonsense"], None);
    assert_eq!(code, 2);
    std::fs::remove_dir_all(&dir).ok();
    println!("cli: secret, roster, announce, draw, verify (--published, --json), refusals");
}
