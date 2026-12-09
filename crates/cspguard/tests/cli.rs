//! The `cspguard` binary: output, exit status, usage errors (GAPS.md G5).
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(args: &[&str], stdin: Option<&str>) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_cspguard"));
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = c.spawn().expect("spawn cspguard");
    if let Some(s) = stdin {
        child.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    }
    child.wait_with_output().expect("wait")
}

fn out(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}
fn err(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

#[test]
fn help_and_version() {
    for a in ["--help", "-h"] {
        let o = run(&[a], None);
        assert_eq!(o.status.code(), Some(0));
        assert!(out(&o).contains("usage:"), "{}", out(&o));
        assert!(err(&o).is_empty());
    }
    let o = run(&["check", "--help"], None);
    assert_eq!(o.status.code(), Some(0));
    let o = run(&["--version"], None);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(out(&o), format!("cspguard {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn usage_errors() {
    for args in [
        &[][..],
        &["frob"][..],
        &["check", "-p", "default-src 'none'", "img", "/x"][..],
        &["check", "--page", "https://a.test/", "img", "/x"][..],
        &["check", "--page", "https://a.test/", "-p", "img-src *", "nope", "/x"][..],
        &["check", "--page", "https://a.test/", "-p", "img-src *", "img"][..],
        &["check", "--page", "https://a.test/", "-p", "img-src *", "eval", "x"][..],
        &["check", "--page", "nota url", "-p", "img-src *", "img", "/x"][..],
        &["lint", "--frob"][..],
        &["hash", "--alg", "md5", "x"][..],
        &["parse"][..],
    ] {
        let o = run(args, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", err(&o));
        assert!(out(&o).is_empty(), "{args:?}");
        let e = err(&o);
        assert!(e.starts_with("cspguard: "), "{args:?}: {e}");
        assert!(e.ends_with("Try 'cspguard --help'.\n"), "{args:?}: {e}");
    }
}

#[test]
fn check_exit_status_and_text() {
    let p = "script-src 'nonce-r4nd0m' 'strict-dynamic' https://cdn.test; object-src 'none'";
    let o = run(&["check", "--page", "https://a.test/", "-p", p, "script", "https://cdn.test/app.js"], None);
    assert_eq!(o.status.code(), Some(1));
    let t = out(&o);
    assert!(t.starts_with("BLOCKED: script https://cdn.test/app.js\n"), "{t}");
    assert!(t.contains("'strict-dynamic' turns host-sources"), "{t}");

    let o = run(
        &["check", "--page", "https://a.test/", "-p", p, "--nonce", "r4nd0m", "script", "https://x.test/a.js"],
        None,
    );
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(out(&o).contains("the nonce matches"));

    // Relative targets resolve against the page; several targets, one result each.
    let o = run(
        &["check", "--page", "https://a.test/d/", "-p", "img-src 'self'", "img", "x.png", "https://b.test/y.png"],
        None,
    );
    assert_eq!(o.status.code(), Some(1));
    let t = out(&o);
    assert!(t.contains("allowed: img https://a.test/d/x.png"), "{t}");
    assert!(t.contains("BLOCKED: img https://b.test/y.png"), "{t}");

    // Report-only policies never block.
    let o = run(&["check", "--page", "https://a.test/", "-r", "default-src 'none'", "img", "/x.png"], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).contains("reports"));
}

#[test]
fn check_json() {
    let o = run(
        &[
            "check",
            "--json",
            "--page",
            "http://a.test/",
            "-p",
            "upgrade-insecure-requests; img-src https:",
            "img",
            "http://b.test/i.png",
            "data:,x",
        ],
        None,
    );
    assert_eq!(o.status.code(), Some(1));
    let t = out(&o);
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines.len(), 2, "{t}");
    let a = jcs::parse(lines[0]).expect("JSON");
    let b = jcs::parse(lines[1]).expect("JSON");
    assert!(lines[0].contains("\"allowed\":true"), "{t}");
    assert!(lines[0].contains("\"upgraded\":\"https://b.test/i.png\""), "{t}");
    assert!(lines[1].contains("\"allowed\":false") && lines[1].contains("\"reason\":\"no-match\""), "{t}");
    assert_ne!(a, b);
}

#[test]
fn check_inline_eval_framed() {
    let h = "'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='";
    let pol = format!("script-src {h}");
    let o = run(&["check", "--page", "https://a.test/", "-p", &pol, "inline-script", "alert(1)"], None);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let o = run(&["check", "--page", "https://a.test/", "-p", &pol, "script-attr", "alert(1)"], None);
    assert_eq!(o.status.code(), Some(1));
    assert!(out(&o).contains("needs 'unsafe-hashes'"), "{}", out(&o));

    let o = run(&["check", "--page", "https://a.test/", "-p", "script-src 'self' 'wasm-unsafe-eval'", "wasm"], None);
    assert_eq!(o.status.code(), Some(0));
    let o = run(&["check", "--page", "https://a.test/", "-p", "script-src 'self' 'wasm-unsafe-eval'", "eval"], None);
    assert_eq!(o.status.code(), Some(1));

    let o = run(
        &["check", "--page", "https://a.test/", "-p", "frame-ancestors 'self'", "framed", "https://a.test/top"],
        None,
    );
    assert_eq!(o.status.code(), Some(0));
    let o = run(
        &[
            "check",
            "--page",
            "https://a.test/",
            "-p",
            "frame-ancestors 'self'",
            "framed",
            "https://a.test/p",
            "https://evil.test/",
        ],
        None,
    );
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn parse_and_lint_from_stdin() {
    let o = run(&["parse"], Some("Content-Security-Policy: default-src 'self' https://x.test/a?b; script-sr 'none'\n"));
    assert_eq!(o.status.code(), Some(0));
    let t = out(&o);
    assert!(
        t.starts_with("policy 1 (header enforce): default-src 'self' https://x.test/a?b; script-sr 'none'\n"),
        "{t}"
    );
    assert!(t.contains("unrecognized directive 'script-sr'"), "{t}");

    let o =
        run(&["lint", "--json"], Some("content-security-policy-report-only: script-src 'unsafe-inline' 'nonce-abc'\n"));
    assert_eq!(o.status.code(), Some(1));
    let t = out(&o);
    assert_eq!(t.lines().count(), 1);
    jcs::parse(t.trim_end()).expect("JSON");
    assert!(t.contains("\"code\":\"unsafe-inline-ignored\""), "{t}");

    let o = run(&["lint", "-p", "default-src 'self'; object-src 'none'; base-uri 'none'"], None);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));

    let o = run(&["parse", "--json", "-m", "frame-ancestors 'none'; img-src *"], None);
    assert_eq!(o.status.code(), Some(0));
    let t = out(&o);
    jcs::parse(t.trim_end()).expect("JSON");
    assert!(t.contains("\"code\":\"ignored-in-meta\""), "{t}");
}

#[test]
fn hash_command() {
    let o = run(&["hash", "alert(1)"], None);
    assert_eq!(out(&o), "'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='\n");
    let o = run(&["hash"], Some("alert(1)"));
    assert_eq!(out(&o), "'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='\n");
    let o = run(&["hash", "--alg", "sha512", "--json", "a", "b"], None);
    assert_eq!(out(&o).lines().count(), 2);
}
