//! The `wheeltags` command line: GAPS.md §G5 conventions and exit codes.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_wheeltags"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn help_version_usage() {
    let (code, out, err) = run(&["--help"], "");
    assert_eq!(code, 0);
    assert!(out.starts_with("usage: wheeltags"));
    assert!(err.is_empty());
    let (code, out, _) = run(&["--version"], "");
    assert_eq!(
        (code, out.trim()),
        (0, concat!("wheeltags ", env!("CARGO_PKG_VERSION")))
    );
    for args in [
        &[][..],
        &["frobnicate"],
        &["check", "--bogus"],
        &["check", "x.whl", "--python", "3.12"],
        &["tags", "--platform", "win32"],
    ] {
        let (code, out, err) = run(args, "");
        assert_eq!(code, 2, "{args:?}");
        assert!(out.is_empty(), "{args:?}");
        assert!(
            err.starts_with("wheeltags: ") && err.ends_with("Try 'wheeltags --help'.\n"),
            "{args:?}: {err}"
        );
    }
}

#[test]
fn check_exit_codes_and_json() {
    let env = ["--python", "3.12", "--platform", "manylinux2014_x86_64"];
    let good = "numpy-2.3.0-cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64.whl";
    let bad = "numpy-2.3.0-cp312-cp312-manylinux_2_28_x86_64.whl";
    let (code, out, _) = run(&[&["check", good][..], &env].concat(), "");
    assert_eq!(code, 0);
    assert!(out.contains(": yes, as cp312-cp312-manylinux_2_17_x86_64"));
    let (code, out, _) = run(&[&["check", good, bad, "--json"][..], &env].concat(), "");
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    // CLI.md: input as given, ok (installs), findings first; then the report.
    assert!(
        lines[0].starts_with(&format!(
            "{{\"input\":\"{good}\",\"ok\":true,\"findings\":[],\"file\":"
        )) && lines[0].contains("\"installable\":true")
    );
    assert!(lines[1].starts_with(&format!("{{\"input\":\"{bad}\",\"ok\":false,\"findings\":[{{\"rule\":\"wheeltags/glibc-too-old\",\"severity\":\"high\"")));
    assert!(lines[1].contains("\"code\":\"glibc_too_old\""));
    // DEL and U+2028 are escaped, paths kept in input and reduced in file.
    let odd = "dist/a\u{7f}\u{2028}-1.0-py3-none-any.whl";
    let (_, out, _) = run(&[&["check", odd, "--json"][..], &env].concat(), "");
    assert!(
        out.starts_with("{\"input\":\"dist/a\\u007f\\u2028-1.0-py3-none-any.whl\""),
        "{out}"
    );
    assert!(
        out.contains("\"file\":\"a\\u007f\\u2028-1.0-py3-none-any.whl\""),
        "{out}"
    );
    assert_eq!(out.lines().count(), 1);
    // Names from standard input, paths reduced to file names.
    let (code, out, _) = run(
        &[&["check"][..], &env].concat(),
        &format!("dist/{good}\n\n{bad}\n"),
    );
    assert_eq!(code, 1);
    assert_eq!(out.lines().filter(|l| l.starts_with("numpy")).count(), 2);
    // An invalid name is a finding, not a usage error.
    let (code, out, _) = run(&[&["check", "nope.whl", "--json"][..], &env].concat(), "");
    assert_eq!(code, 1);
    assert!(out.contains("\"ok\":false") && out.contains("\"kind\":\"parts\""));
}

#[test]
fn pip_mode_and_select() {
    let w = "foo-1.0-cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64.whl";
    let (code, out, _) = run(
        &[
            "check",
            w,
            "--pip",
            "--python",
            "3.12",
            "--platform",
            "manylinux_2_28_x86_64",
        ],
        "",
    );
    assert_eq!(code, 1);
    assert!(out.contains("pip_literal"));
    let (code, _, _) = run(
        &[
            "check",
            w,
            "--pip",
            "--python",
            "3.12",
            "--platform",
            "manylinux_2_28_x86_64",
            "--platform",
            "manylinux2014_x86_64",
        ],
        "",
    );
    assert_eq!(code, 0);
    let (code, out, _) = run(
        &[
            "select",
            "foo-1.0-py3-none-any.whl",
            "foo-1.1-cp312-cp312-win_amd64.whl",
            "--python",
            "3.12",
            "--platform",
            "win_amd64",
            "--json",
        ],
        "",
    );
    assert_eq!(code, 0);
    assert!(out.starts_with(
        "{\"input\":[\"foo-1.0-py3-none-any.whl\",\"foo-1.1-cp312-cp312-win_amd64.whl\"],\"ok\":true,\"findings\":[],\"project\":\"foo\",\"chosen\":\"foo-1.1-cp312-cp312-win_amd64.whl\""
    ));
    let (code, out, _) = run(
        &[
            "tags",
            "--python",
            "3.12",
            "--platform",
            "win_amd64",
            "--limit",
            "1",
        ],
        "",
    );
    assert_eq!((code, out.as_str()), (0, "cp312-cp312-win_amd64\n"));
}
