//! The command-line tool: outputs and exit codes.
use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: &[u8]) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_b64strict"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin).unwrap();
    let o = c.wait_with_output().unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn cli() {
    assert_eq!(run(&["encode"], b"hello"), (0, "aGVsbG8=\n".into(), String::new()));
    assert_eq!(run(&["encode", "--url", "--no-pad"], b"\xfb\xff"), (0, "-_8\n".into(), String::new()));
    assert_eq!(run(&["encode", "--ct"], b"hello").1, "aGVsbG8=\n");
    assert_eq!(run(&["decode"], b"aGVsbG8=\n").1, "hello");
    assert_eq!(run(&["decode", "--ct"], b"aGVsbG8=").1, "hello");
    let (code, _, err) = run(&["decode"], b"aGVsbG9=\n");
    assert_eq!(code, 1);
    assert!(err.contains("non-canonical") && err.contains("offset 6"), "{err}");
    assert_eq!(run(&["check", "aGVsbG8=", "Zg"], b"").0, 0);
    assert_eq!(run(&["check", "aGVsbG8=", "Zh"], b"").0, 1);
    assert_eq!(run(&["check", "--no-pad", "Zg=="], b"").0, 1);
    let (code, out, _) = run(&["lint", "ab==cd"], b"");
    assert_eq!(code, 1);
    assert!(out.contains("read 3 ways") && out.contains("69b71d"), "{out}");
    assert_eq!(run(&["lint", "aGVsbG8="], b"").0, 0);
    // A base64url string that starts with '-' is input, not an option.
    assert!(run(&["lint", "-_-_aGk="], b"").1.contains("canonical (url-safe)"));
    assert!(run(&["lint", "-e", "aGVs\\nbG8="], b"").1.contains("whitespace 0x0a"));
    assert_eq!(run(&["canon", "--from", "node", "aGVs bG9="], b""), (0, "aGVsbG8=\n".into(), String::new()));
    assert_eq!(run(&["canon", "--from", "go-std-strict", "aGVsbG9="], b"").0, 1);
    let (code, out, _) = run(&["variants", "--only", "ruby-strict,java", "aGVsbG8="], b"");
    assert_eq!(code, 1);
    assert!(out.contains("ruby-strict             0") && out.contains("java                    4"), "{out}");
    let tok = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IngiLCJpYXQiOjE1MTYyMzkwMjJ9.prtY2duuRbcACD0KECjz3Q68XdtFbEQsFMtlJKhwjyo";
    let (code, out, _) = run(&["jws", tok], b"");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("signature  canonical base64url") && out.contains("node-base64url       8320"), "{out}");
    let (code, out, _) = run(&["jws", "--only", "go-rawurl-strict", &tok.replace("jyo", "jyp")], b"");
    assert_eq!(code, 1);
    assert!(out.contains("NOT canonical"), "{out}");
    assert_eq!(run(&["models"], b"").1.lines().count(), 25);
    assert_eq!(run(&["frobnicate"], b"").0, 2);
    assert_eq!(run(&["lint", "--bogus"], b"").0, 2);
    println!("cli: encode/decode/check/lint/canon/variants/jws/models exit codes and outputs ok");
}
