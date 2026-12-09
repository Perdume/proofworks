//! The command-line tool: output and exit status.
use std::process::Command;

fn run(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_cookieguard")).args(args).output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap())
}

#[test]
fn cli() {
    let (code, out) = run(&["audit", "sid=abc; theme=dark"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("clean"));

    let (code, out) = run(&["desync", "a=b; ; c=d"]);
    assert_eq!(code, 1);
    assert!(out.contains("difference: python on c: cookie hidden"), "{out}");

    let (code, out) = run(&["desync", "-x", "sid=one; sid=\\x74wo"]);
    assert_eq!(code, 1);
    assert!(out.contains("python           sid=two"), "{out}");
    assert!(out.contains("go               sid=one"), "{out}");

    let (code, out) = run(&["check", "https://example.com/app/x", "__Host-sid=1; Secure; Path=/app"]);
    assert_eq!(code, 1);
    assert!(out.contains("rejected (§5.7 step 21)"), "{out}");
    let (code, out) = run(&["check", "https://example.com/", "__Host-sid=1; Secure; Path=/"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("(host-only)"));

    let (code, out) = run(&["lint", "__Secure-x=1"]);
    assert_eq!(code, 1, "{out}");
    let (code, _) = run(&["lint", "sid=1; Path=/; Secure; HttpOnly; SameSite=Lax"]);
    assert_eq!(code, 0);

    let (code, _) = run(&["nonsense"]);
    assert_eq!(code, 2);
    println!("cli: audit, desync, check and lint give the documented output and exit status");
}
