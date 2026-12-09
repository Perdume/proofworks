//! The command line: scan (never prints a secret), mask with a map, restore.
mod common;
use common::*;
use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], input: &str) -> (String, String, i32) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_secretscan"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // a process that exits before reading (--version) closes the pipe early
    let _ = c.stdin.take().unwrap().write_all(input.as_bytes());
    let o = c.wait_with_output().unwrap();
    (
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
        o.status.code().unwrap(),
    )
}

#[test]
fn conventions() {
    // CLI.md: --version, unknown options and commands are usage errors (2)
    let (out, err, code) = run(&["--version"], "");
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        (
            concat!("secretscan ", env!("CARGO_PKG_VERSION"), "\n"),
            "",
            0
        )
    );
    let (help, _, code) = run(&["scan", "--help"], "");
    assert!(
        code == 0 && help.contains("usage:") && help.contains("exit status"),
        "{help}"
    );
    for args in [
        &["--no-such-option"][..],
        &["scan", "--no-such-option"],
        &["frobnicate"],
        &["scan", "--kinds", "nope"],
        &["mask", "--mode", "token"],
        &["restore"],
    ] {
        let (out, err, code) = run(args, "");
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(
            out.is_empty()
                && err.starts_with("secretscan: ")
                && err.contains("Try 'secretscan --help'."),
            "{args:?}: {err}"
        );
    }
    let (_, err, code) = run(&["scan", "/no/such/file"], "");
    assert!(
        code == 2 && err.starts_with("secretscan: /no/such/file"),
        "{err}"
    );
}

#[test]
fn cli() {
    let mut r = Rng::new(3);
    let tok = crc_token(&mut r, "ghp_");
    let doc = format!(
        "export GITHUB_TOKEN={tok}\nexample ghp_{}\nDB_PASSWORD=hunter2hunter2\n",
        "x".repeat(36)
    );
    let (out, _, code) = run(&["scan"], &doc);
    assert_eq!(code, 1);
    assert_eq!(out.lines().count(), 3, "{out}");
    assert!(
        !out.contains(&tok) && !out.contains("hunter2"),
        "scan printed a secret: {out}"
    );
    assert!(
        out.contains("\tgithub\tvalid\tcrc32\tghp_********"),
        "{out}"
    );
    assert!(out.contains("\tgithub\tinvalid\tplaceholder\t"), "{out}");
    let (out, _, code) = run(&["mask"], &doc);
    assert_eq!(code, 0);
    assert!(
        out.contains("GITHUB_TOKEN=ghp_********")
            && out.contains(&format!("ghp_{}", "x".repeat(36)))
            && out.contains("DB_PASSWORD=********"),
        "{out}"
    );
    let dir = std::env::temp_dir().join(format!("secretscan-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let map = dir.join("map.tsv");
    let map = map.to_str().unwrap();
    let (masked, _, _) = run(&["mask", "--mode", "token", "--map", map], &doc);
    assert!(
        masked.contains("GITHUB_TOKEN=[GITHUB_TOKEN_1]") && masked.contains("[PASSWORD_1]"),
        "{masked}"
    );
    let reply = masked
        .replace("[GITHUB_TOKEN_1]", "\\[GITHUB\\_TOKEN\\_1\\]")
        .replace("[PASSWORD_1]", "[password 1]");
    let (back, _, code) = run(&["restore", "--map", map], &reply);
    assert!(code == 0 && back == doc, "{back}");
    let (_, err, code) = run(&["mask", "--mode", "token"], &doc);
    assert!(code == 2 && err.contains("--map"));
    let (out, _, code) = run(&["scan"], "nothing here\n");
    assert!(code == 0 && out.is_empty());
    let (out, _, _) = run(&["scan", "--kinds", "password"], &doc);
    assert_eq!(out.lines().count(), 1);
    std::fs::remove_dir_all(&dir).ok();
    println!(
        "cli: scan prints previews only and exits 1 on secrets, mask, token map, restore of rewritten tokens, kinds filter"
    );
}
