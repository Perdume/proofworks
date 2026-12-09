//! The `cspguard` binary: output, exit status, usage errors (CLI.md).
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
    assert!(lines[0].starts_with("{\"input\":\"http://b.test/i.png\",\"ok\":true,\"findings\":[]"), "{t}");
    assert!(lines[0].contains("\"allowed\":true"), "{t}");
    assert!(lines[0].contains("\"upgraded\":\"https://b.test/i.png\""), "{t}");
    assert!(
        lines[1].starts_with(
            "{\"input\":\"data:,x\",\"ok\":false,\"findings\":[{\"rule\":\"cspguard/no-match\",\"severity\":\"high\""
        ),
        "{t}"
    );
    assert!(lines[1].contains("\"allowed\":false") && lines[1].contains("\"reason\":\"no-match\""), "{t}");
    assert!(lines[1].contains("\"policy\":1,"), "{t}");
    assert_ne!(a, b);

    // A report-only violation is a low finding on an allowed (ok) line.
    let o = run(&["check", "--json", "--page", "https://a.test/", "-r", "img-src 'none'", "img", "/x.png"], None);
    assert_eq!(o.status.code(), Some(0));
    let t = out(&o);
    jcs::parse(t.trim_end()).expect("JSON");
    assert!(t.contains("\"ok\":true,\"findings\":[{\"rule\":\"cspguard/no-match\",\"severity\":\"low\""), "{t}");

    // A target that is not a URL is a line with an error, and exit 1.
    let o = run(
        &["check", "--json", "--page", "https://a.test/", "-p", "img-src *", "img", "http://[::1", "/ok.png"],
        None,
    );
    assert_eq!(o.status.code(), Some(1));
    let t = out(&o);
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines.len(), 2, "{t}");
    assert!(lines[0].starts_with("{\"input\":\"http://[::1\",\"ok\":false,\"findings\":[]"), "{t}");
    assert!(lines[0].contains("\"error\":"), "{t}");
    assert!(lines[1].contains("\"ok\":true"), "{t}");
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
fn fetch_and_object_documents() {
    let p = "connect-src https://b.test; upgrade-insecure-requests";
    let o = run(&["check", "--page", "http://a.test/", "-p", p, "fetch", "http://b.test/x"], None);
    assert_eq!(o.status.code(), Some(1));
    assert!(out(&o).contains("blocks the URL as written: connect-src"), "{}", out(&o));
    let o = run(&["check", "--page", "http://a.test/", "-p", p, "connect", "http://b.test/x"], None);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(out(&o).contains("allows the upgraded URL"), "{}", out(&o));

    let p = "object-src data:; default-src 'none'";
    let o = run(&["check", "--page", "http://a.test/", "-p", p, "object", "data:text/html,x"], None);
    assert_eq!(o.status.code(), Some(0));
    let o = run(
        &["check", "--json", "--page", "http://a.test/", "-p", p, "--document", "object", "data:text/html,x"],
        None,
    );
    assert_eq!(o.status.code(), Some(1));
    let t = out(&o);
    jcs::parse(t.trim_end()).expect("JSON");
    assert!(t.contains("\"effective\":\"object-src\"") && t.contains("\"effective\":\"frame-src\""), "{t}");

    let o = run(&["check", "--page", "http://a.test/", "-p", p, "--document", "img", "/x"], None);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn parse_and_lint_from_stdin() {
    // Parsing drops the query and the misspelled directive: exit 1.
    let o = run(&["parse"], Some("Content-Security-Policy: default-src 'self' https://x.test/a?b; script-sr 'none'\n"));
    assert_eq!(o.status.code(), Some(1));
    let t = out(&o);
    assert!(
        t.starts_with("policy 1 (header enforce): default-src 'self' https://x.test/a?b; script-sr 'none'\n"),
        "{t}"
    );
    assert!(t.contains("unrecognized directive 'script-sr'"), "{t}");
    let o = run(&["parse", "-p", "default-src 'self'; img-src https:"], None);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));

    let o =
        run(&["lint", "--json"], Some("content-security-policy-report-only: script-src 'unsafe-inline' 'nonce-abc'\n"));
    assert_eq!(o.status.code(), Some(1));
    let t = out(&o);
    assert_eq!(t.lines().count(), 1);
    jcs::parse(t.trim_end()).expect("JSON");
    assert!(t.contains("\"rule\":\"cspguard/unsafe-inline-ignored\",\"severity\":\"medium\""), "{t}");
    assert!(t.contains("\"code\":\"unsafe-inline-ignored\""), "{t}");
    assert!(t.contains("\"ok\":false"), "{t}");

    // --fail-on picks the level: the warning passes at high, the note fails at low.
    let pol = "content-security-policy-report-only: script-src 'unsafe-inline' 'nonce-abc'\n";
    assert_eq!(run(&["lint", "--fail-on", "high"], Some(pol)).status.code(), Some(0));
    assert_eq!(run(&["lint", "--fail-on", "never", "--json"], Some(pol)).status.code(), Some(0));
    let quiet = "default-src 'self'; object-src 'none'; base-uri 'none'";
    assert_eq!(run(&["lint", "--fail-on", "low", "-p", quiet], None).status.code(), Some(1));
    let o = run(&["lint", "--fail-on", "loud", "-p", quiet], None);
    assert_eq!(o.status.code(), Some(2));

    let o = run(&["lint", "-p", "default-src 'self'; object-src 'none'; base-uri 'none'"], None);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));

    let o = run(&["parse", "--json", "-m", "frame-ancestors 'none'; img-src *"], None);
    assert_eq!(o.status.code(), Some(1));
    let t = out(&o);
    jcs::parse(t.trim_end()).expect("JSON");
    assert!(t.starts_with("{\"input\":\"frame-ancestors 'none'; img-src *\",\"ok\":false,"), "{t}");
    assert!(t.contains("\"rule\":\"cspguard/ignored-in-meta\""), "{t}");
}

#[test]
fn hash_command() {
    let o = run(&["hash", "alert(1)"], None);
    assert_eq!(out(&o), "'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='\n");
    let o = run(&["hash"], Some("alert(1)"));
    assert_eq!(out(&o), "'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='\n");
    let o = run(&["hash", "--alg", "sha512", "--json", "a", "b"], None);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(out(&o).lines().count(), 2);
    assert!(out(&o).starts_with("{\"input\":\"a\",\"ok\":true,\"findings\":[],\"source\":\"'sha512-"), "{}", out(&o));
}
