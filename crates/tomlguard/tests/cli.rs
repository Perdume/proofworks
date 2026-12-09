//! The command-line tool, end to end.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: &str) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomlguard")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

const DOC11: &str = "[tool.x]\nopts = {\n  a = 1, # first\n  b = \"\\e[0m\",\n}\nat = 07:30\n";

#[test]
fn check_pins_the_version() {
    assert_eq!(run(&["check", "--toml", "1.1"], DOC11).0, 0);
    let (code, out, _) = run(&["check", "--toml", "1.0"], DOC11);
    assert_eq!(code, 1);
    assert_eq!(out, "-:2:9: a newline inside an inline table requires TOML 1.1.0\n");
    let (code, out, _) = run(&["check"], "x = 9223372036854775808\n");
    assert_eq!(code, 1);
    assert!(out.contains("1:5: integer does not fit in 64 bits"), "{out}");
}

#[test]
fn version_lists_every_construct() {
    let (code, out, _) = run(&["version"], DOC11);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "-: TOML 1.1.0\n\
         -:2:9: a newline inside an inline table (inline-table-newline, TOML 1.1.0)\n\
         -:3:10: a comment inside an inline table (inline-table-comment, TOML 1.1.0)\n\
         -:3:17: a newline inside an inline table (inline-table-newline, TOML 1.1.0)\n\
         -:4:8: the \\e escape (escape-e, TOML 1.1.0)\n\
         -:4:14: a trailing comma in an inline table (inline-table-trailing-comma, TOML 1.1.0)\n\
         -:4:15: a newline inside an inline table (inline-table-newline, TOML 1.1.0)\n\
         -:6:11: a time without seconds (time-without-seconds, TOML 1.1.0)\n"
    );
    assert_eq!(run(&["version"], "a = 1\n").1, "-: TOML 1.0.0\n");
}

#[test]
fn downgrade_writes_toml_1_0() {
    let (code, out, err) = run(&["downgrade"], DOC11);
    assert_eq!(code, 0);
    assert_eq!(out, "[tool.x]\nopts = {   a = 1,    b = \"\\u001B[0m\" }\nat = 07:30:00\n");
    assert!(err.contains("rewrote 7 TOML 1.1 construct(s)"), "{err}");
    assert!(err.contains("dropped comment inside an inline table: # first"), "{err}");
    assert_eq!(run(&["check", "--toml", "1.0"], &out).0, 0);
}

#[test]
fn lint_and_allow() {
    let doc = "id = 9007199254740993\nmix = [1, \"a\"]\n";
    let (code, out, _) = run(&["lint"], doc);
    assert_eq!(code, 1);
    assert!(out.starts_with("-:1:6: big-integer: "), "{out}");
    assert!(out.contains("-:2:7: mixed-array: "), "{out}");
    assert_eq!(run(&["lint", "--allow", "big-integer", "--allow", "mixed-array"], doc).0, 0);
    assert_eq!(run(&["lint"], "a = 1\n").0, 0);
}

#[test]
fn decode_is_toml_test_json() {
    let (code, out, _) = run(&["decode"], "a = 1979-05-27T07:32:00-07:00\nb = [1.5, nan]\n");
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "{\"a\":{\"type\":\"datetime\",\"value\":\"1979-05-27T07:32:00-07:00\"},\"b\":[{\"type\":\"float\",\"value\":\"1.5\"},{\"type\":\"float\",\"value\":\"nan\"}]}\n"
    );
    assert_eq!(run(&["decode"], "a = \n").0, 1);
}
