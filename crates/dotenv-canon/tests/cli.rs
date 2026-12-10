//! The command-line tool: output and exit status of each command.
use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dotenv-canon"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

#[test]
fn check_reports_violations_with_positions() {
    assert_eq!(run(&["check"], "A=1\nB='x'\n").0, 0);
    let (code, out, _) = run(&["check", "-"], "A=1\nB=a b\nC=${A}\n");
    assert_eq!(code, 1);
    assert!(out.contains("-:2:4: V01 unquoted-whitespace"), "{out}");
    assert!(out.contains("-:3:3: V03 dollar"), "{out}");
}

#[test]
fn lint_shows_each_reading() {
    let (code, out, _) = run(&["lint"], "A=x # c\nB=a#b\n");
    assert_eq!(code, 1);
    assert!(out.contains("B is read 2 ways"), "{out}");
    assert!(out.contains("\"a\"") && out.contains("npm, node"), "{out}");
    // restricted to loaders that agree: clean
    assert_eq!(run(&["lint", "--only", "python,godotenv,compose,dotenvy"], "B=a#b\n").0, 0);
}

#[test]
fn fmt_rewrites_or_refuses() {
    let (code, out, _) = run(&["fmt"], "  export A = 'hello'\nB=\"x y\"   # note\n");
    assert_eq!(code, 0);
    assert_eq!(out, "A=hello\nB='x y' # note\n");
    let (code, _, err) = run(&["fmt"], "B=a#b\n");
    assert_eq!(code, 1);
    assert!(err.contains("--from"), "{err}");
    let (code, out, _) = run(&["fmt", "--from", "node"], "B=a#b\n");
    assert_eq!((code, out.as_str()), (0, "B=a\n"));
    assert_eq!(run(&["fmt", "--check"], "A=1\n").0, 0);
    assert_eq!(run(&["fmt", "--check"], "A='1'\n").0, 1);
}

#[test]
fn read_and_explain() {
    let (code, out, _) = run(&["read", "--dialect", "godotenv"], "A=x # a # b\n");
    assert_eq!((code, out.as_str()), (0, "A=\"x # a\"\n"));
    let (code, out, _) = run(&["explain", "C02"], "");
    assert_eq!(code, 0);
    assert!(out.contains("godotenv 1.5.1") && out.contains("A=\"x # a\""), "{out}");
    assert_eq!(run(&["explain", "nope"], "").0, 2);
    assert_eq!(run(&["frobnicate"], "").0, 2);
}

#[test]
fn a_file_beyond_the_models_is_said_to_be_that() {
    // ten bytes, then eight lines of ten references each: a gigabyte for a loader that expands
    let mut text = String::from("V0=aaaaaaaaaa\n");
    for i in 1..=8 {
        text += &format!("V{i}={}\n", format!("${{V{}}}", i - 1).repeat(10));
    }
    let (code, out, _) = run(&["lint"], &text);
    assert_eq!(code, 1);
    for loader in ["python", "godotenv", "compose", "dotenvy"] {
        assert!(
            out.contains(&format!("-: {loader} is not modelled on this file: expansion too large to model")),
            "{out}"
        );
        assert!(!out.contains(&format!("{loader} fails")), "{out}");
    }
    // npm and node, which expand nothing, agree with each other; of the four that were
    // not followed nothing is said, least of all that they set nothing
    assert!(!out.contains("is read") && !out.contains("(not set)"), "{out}");
    assert_eq!(out.lines().count(), 4, "{out}");
    // with a key that npm and node do read differently, they are the two that are compared
    let (code, out, _) = run(&["lint"], &format!("{text}B=\"x\" y\n"));
    assert_eq!(code, 1);
    assert!(out.contains("B is read 2 ways") && !out.contains("(not set)"), "{out}");
    assert!(out.ends_with("    \"\\\"x\\\" y\"                npm\n    \"x\"                      node\n"), "{out}");
    assert_eq!(out.lines().count(), 7, "{out}");
    let (code, out, err) = run(&["read", "--dialect", "compose"], &text);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("compose is not modelled on this file"), "{err}");
    let (code, _, err) = run(&["fmt", "--from", "python"], &text);
    assert_eq!(code, 1);
    assert!(err.contains("python is not modelled on this file"), "{err}");
    // the two loaders that expand nothing read it as it is written
    let (code, out, _) = run(&["read", "--dialect", "node"], &text);
    assert_eq!(code, 0);
    assert!(out.starts_with("V0=\"aaaaaaaaaa\"\nV1="), "{out}");
    // the strict grammar has no `$` outside single quotes, whatever it would expand to
    let (code, out, _) = run(&["check"], &text);
    assert_eq!(code, 1);
    assert!(out.contains("V03 dollar"), "{out}");
}
