//! The `pathguard` binary: workspace CLI conventions (help on stdout with
//! exit 0, `pathguard: <message>` + `Try 'pathguard --help'.` with exit 2,
//! exit 1 when an input escapes) and its outputs.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(args: &[&str], stdin: &str) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pathguard"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    c.wait_with_output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

#[test]
fn conventions() {
    for a in [&["--help"][..], &["-h"], &["help"], &["check", "x", "--help"]] {
        let o = run(a, "");
        assert_eq!(o.status.code(), Some(0));
        assert!(out(&o).starts_with("pathguard: "), "{a:?}");
    }
    // Without arguments the usage is a usage error (CLI.md).
    let o = run(&[], "");
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty() && o.stderr.starts_with(b"pathguard: "));
    let o = run(&["--version"], "");
    assert_eq!(out(&o), format!("pathguard {}\n", env!("CARGO_PKG_VERSION")));
    for a in [
        &["frob"][..],
        &["check"],
        &["check", "--os", "dos", "x"],
        &["check", "--bogus", "x"],
        &["find", "no.such"],
        &["check", "--base", "rel", "x"],
    ] {
        let o = run(a, "");
        assert_eq!(o.status.code(), Some(2), "{a:?}");
        let err = String::from_utf8(o.stderr).unwrap();
        assert!(
            err.starts_with("pathguard: ") && err.ends_with("Try 'pathguard --help'.\n") || a[0] == "find",
            "{a:?}: {err}"
        );
    }
}

#[test]
fn check_exit_and_output() {
    let o = run(&["check", "--os", "posix", "docs/readme.txt"], "");
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).contains("no check lets it out (23 checks)"));
    let o = run(&["check", "../app2/secret"], "");
    assert_eq!(o.status.code(), Some(1));
    let text = out(&o);
    assert!(
        text.contains("ESCAPES  py.abspath-startswith                opens /srv/app2/secret  [sibling-prefix]"),
        "{text}"
    );
    assert!(text.contains("9 of 34 checks let it out"));
    // Inputs from standard input, one JSON line each.
    let o = run(&["check", "--json", "-"], "x\n..\\x\r\nD:x\n");
    assert_eq!(o.status.code(), Some(1));
    let lines: Vec<String> = out(&o).lines().map(String::from).collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("{\"input\":\"x\",\"ok\":true,\"findings\":[],\"escapes\":0,"));
    assert!(lines[1].starts_with("{\"input\":\"..\\\\x\",\"ok\":false,\"findings\":[{\"rule\":\"pathguard/"));
    assert!(lines[2].contains("{\"rule\":\"pathguard/other-drive\",\"severity\":\"high\",\"message\":\"py.win.posix-style-check opens D:x  (lands D:\\\\x)  [other-drive]\",\"check\":\"py.win.posix-style-check\"}"), "{}", lines[2]);
    assert!(lines[2].contains("\"check\":\"py.win.posix-style-check\",\"lang\":\"Python\",\"os\":\"windows\",\"status\":\"escapes\",\"opens\":\"D:x\",\"lands\":\"D:\\\\x\",\"kind\":\"other-drive\""));
}

#[test]
fn api_output() {
    let o = run(&["api", "--os", "posix", "/etc/passwd"], "");
    assert_eq!(o.status.code(), Some(0));
    let text = out(&o);
    assert!(text.contains("Python   os.path.join(base, p)                      /etc/passwd  OUTSIDE"), "{text}");
    assert!(text.contains("Node.js  path.join(base, p)                         /srv/app/etc/passwd  inside"));
    let o = run(&["api", "--os", "windows", "--win-base", "D:\\data", "C:x"], "");
    assert!(out(&o).contains("Python   ntpath.join(base, p)                       C:x  lands C:\\cwd\\x  OUTSIDE"));
}

#[test]
fn find_and_list() {
    let o = run(&["find", "--depth", "3", "py.abspath-startswith", "go.islocal"], "");
    assert_eq!(o.status.code(), Some(1));
    let text = out(&o);
    assert!(
        text.starts_with("FAILS  py.abspath-startswith\n       '../app2'      opens /srv/app2  [sibling-prefix]\n"),
        "{text}"
    );
    assert!(text.contains("HOLDS  go.islocal  (372 inputs of up to 3 tokens, none escapes)"), "{text}");
    let o = run(&["find", "--depth", "4", "go.islocal"], "");
    assert_eq!(o.status.code(), Some(0));
    let o = run(&["find", "--json", "--depth", "3", "py.abspath-startswith", "go.islocal"], "");
    assert_eq!(o.status.code(), Some(1));
    let text = out(&o);
    assert!(
        text.starts_with(
            "{\"input\":\"py.abspath-startswith\",\"ok\":false,\"findings\":[{\"rule\":\"pathguard/sibling-prefix\""
        ),
        "{text}"
    );
    assert!(
        text.contains("\n{\"input\":\"go.islocal\",\"ok\":true,\"findings\":[],\"check\":\"go.islocal\""),
        "{text}"
    );
    let o = run(&["list", "--json"], "");
    assert_eq!(out(&o).lines().count(), 34);
}
