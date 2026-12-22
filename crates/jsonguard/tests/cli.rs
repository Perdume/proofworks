//! The built `jsonguard` command: what it says about a document, and that it
//! claims no more than the detector looked at.

use std::io::Write;
use std::process::{Command, Stdio};

/// `jsonguard ARGS` with `stdin`: the exit status and standard output.
fn jsonguard(args: &[&str], stdin: &[u8]) -> (Option<i32>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_jsonguard"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the built command");
    child.stdin.take().expect("a pipe").write_all(stdin).expect("the command reads its input");
    let out = child.wait_with_output().expect("the command ends");
    (out.status.code(), String::from_utf8(out.stdout).expect("text"))
}

/// The readers part on a byte that is not UTF-8 and on data after the value
/// (tests/bytes.rs, `NOT_FLAGGED_YET`), and `hazards()` does not look at
/// either. The command must not say that they agree.
#[test]
fn no_hazard_is_not_agreement() {
    for doc in [&b"{\"name\":\"caf\xe9\"}"[..], b"{\"a\":1}{\"a\":2}", b"{\"a\":1}"] {
        let (code, out) = jsonguard(&["detect"], doc);
        assert_eq!(code, Some(0), "{doc:?}");
        assert!(out.starts_with("ok: no hazard found"), "{out}");
        assert!(!out.contains("agree"), "{out}");
        assert!(out.contains("not UTF-8") && out.contains("after the value"), "what was not compared is named: {out}");
    }
    let (_, help) = jsonguard(&["--help"], b"");
    assert!(help.contains("not UTF-8") && help.contains("after the value"), "{help}");
}
