//! The command line: help, version, usage errors, exit codes, text and JSON
//! reports, response heads from files and standard input, scenario files.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: &str) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_httpcache")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

#[test]
fn help_and_version() {
    for h in ["--help", "-h"] {
        let (code, out, err) = run(&[h], "");
        assert_eq!(code, 0);
        assert!(out.starts_with("httpcache - "), "{out}");
        assert!(out.contains("Exit status:"));
        assert!(err.is_empty());
    }
    let (code, out, _) = run(&["--version"], "");
    assert_eq!((code, out.as_str()), (0, concat!("httpcache ", env!("CARGO_PKG_VERSION"), "\n")));
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &["--bogus"][..],
        &["--cache", "cdn", "-R", "A: b"],
        &["--model", "nginx", "-R", "A: b"],
        &["--fail-on", "loud", "-R", "A: b"],
        &["--expect", "cached", "-R", "A: b"],
        &["--after", "soon", "-R", "A: b"],
        &["-R", "no colon"],
        &["--status", "42", "-R", "A: b"],
        &["--received", "yesterday", "-R", "A: b"],
        &["a", "b"],
    ] {
        let (code, out, err) = run(args, "");
        assert_eq!(code, 2, "{args:?}: {out}{err}");
        assert!(err.starts_with("httpcache: "), "{args:?}: {err}");
    }
    let (code, _, err) = run(&[], "");
    assert_eq!(code, 2);
    assert!(err.contains("no response"), "{err}");
}

#[test]
fn text_report_for_a_response_head_on_stdin() {
    let head = "HTTP/1.1 301 Moved\r\nLocation: /x\r\n\r\nHTTP/2 200\r\ndate: Thu, 01 Jan 2026 00:00:00 GMT\r\ncache-control: public, max-age=60, s-maxage=600\r\netag: \"v1\"\r\n\r\n";
    let (code, out, _) = run(&["--after", "120"], head);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT\n"), "{out}");
    let shared = out.split("private cache").next().unwrap();
    assert!(shared.contains("lifetime:  600 s: s-maxage=600"), "{out}");
    assert!(shared.contains("repeat:    at +120 s: served from cache (fresh)"), "{out}");
    let private = out.split("private cache (browser)").nth(1).unwrap();
    assert!(private.contains("lifetime:  60 s: max-age=60"), "{out}");
    assert!(private.contains("revalidated with the origin before use"), "{out}");
    assert!(private.contains("sends If-None-Match: \"v1\""), "{out}");
}

#[test]
fn findings_and_fail_on() {
    // A typo is a high finding: exit 1 by default.
    let (code, out, _) = run(&["-R", "Cache-Control: max-age=60, must-revalidte"], "");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("high   httpcache/unknown-directive"), "{out}");
    let (code, _, _) = run(&["--fail-on", "never", "-R", "Cache-Control: max-age=60, must-revalidte"], "");
    assert_eq!(code, 0);
    // no-cache-stores is low: only --fail-on low fails.
    let (code, _, _) = run(&["-R", "Cache-Control: no-cache"], "");
    assert_eq!(code, 0);
    let (code, _, _) = run(&["--fail-on", "low", "-R", "Cache-Control: no-cache"], "");
    assert_eq!(code, 1);
}

#[test]
fn expectations() {
    let base = ["-R", "Cache-Control: private, max-age=60"];
    let with = |more: &[&str]| -> (i32, String) {
        let mut a = base.to_vec();
        a.extend_from_slice(more);
        let (c, o, _) = run(&a, "");
        (c, o)
    };
    assert_eq!(with(&["--expect", "private:stored", "--expect", "shared:not-stored"]).0, 0);
    let (code, out) = with(&["--expect", "stored"]);
    assert_eq!(code, 1);
    assert!(out.contains("FAILED shared: expected stored"), "{out}");
    assert_eq!(with(&["--cache", "private", "--after", "30", "--expect", "hit", "--expect", "fresh"]).0, 0);
    assert_eq!(with(&["--cache", "private", "--after", "90", "--expect", "miss", "--expect", "stale"]).0, 0);
    assert_eq!(with(&["--cache", "private", "--after", "90", "--expect", "hit"]).0, 1);
}

#[test]
fn json_line_shape() {
    let (code, out, _) = run(&["--json", "--cache", "shared", "-R", "Cache-Control: max-age=60", "-R", "Set-Cookie: s=1"], "");
    assert_eq!(code, 1, "{out}");
    assert_eq!(out.lines().count(), 1);
    assert!(out.starts_with(r#"{"input":"-","ok":false,"findings":[{"rule":"httpcache/set-cookie-shared","severity":"high","message":"#), "{out}");
    assert!(out.contains(r#""expect_failed":[],"verdicts":[{"model":"rfc9111","cache":"shared","storable":true,"#), "{out}");
    let (code, out, _) = run(&["--json", "--cache", "private", "-R", "Cache-Control: max-age=60", "--after", "30"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with(r#"{"input":"-","ok":true,"findings":[],"#), "{out}");
    assert!(out.contains(r#""reuse":{"outcome":"fresh","served_from_cache":true,"if_none_match":null,"if_modified_since":null,"#), "{out}");
}

#[test]
fn compare_names_the_quirk() {
    let (code, out, _) = run(&["--compare", "--cache", "private", "-R", "Cache-Control: max-age=60, must-revalidate", "-R", "ETag: \"a\"", "--after", "30"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("http-cache-semantics 4.3.0 differs: repeat: validate"), "{out}");
    assert!(out.contains("because of must-revalidate-while-fresh [RFC 9111 §5.2.2.2]"), "{out}");
    let (_, out, _) = run(&["--json", "--compare", "--cache", "private", "-R", "Cache-Control: max-age=60, must-revalidate", "--after", "30"], "");
    assert!(out.contains(r#""http_cache_semantics":{"differs":["repeat: validate"],"quirks":["must-revalidate-while-fresh"]}"#), "{out}");
    let (_, out, _) = run(&["--model", "hcs", "--cache", "private", "-R", "Cache-Control: max-age=60, must-revalidate", "--after", "30"], "");
    assert!(out.contains("[model: http-cache-semantics 4.3.0]"), "{out}");
    assert!(out.contains("revalidated with the origin before use"), "{out}");
}

#[test]
fn revalidation_with_a_304() {
    let (code, out, _) = run(
        &["--cache", "private", "-R", "Date: Thu, 01 Jan 2026 00:00:00 GMT", "-R", "Cache-Control: max-age=60", "-R", "ETag: \"a\"", "--after", "90", "--304-header", "ETag: \"a\"", "--304-header", "Cache-Control: max-age=600"],
        "",
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("after 304: stored response updated"), "{out}");
    assert!(out.contains("now: lifetime 600 s (max-age), age 0 s, fresh"), "{out}");
}

#[test]
fn scenario_files() {
    let lines = concat!(
        r#"{"id":"a","cache":"private","response":{"headers":[["Cache-Control","max-age=60"]]},"after":30,"next":true}"#,
        "\n",
        r#"{"id":"b","response":{"status":"x"}}"#,
        "\n",
    );
    let (code, out, _) = run(&["--scenario", "-", "--json"], lines);
    assert_eq!(code, 1, "{out}");
    let l: Vec<&str> = out.lines().collect();
    assert_eq!(l.len(), 2, "{out}");
    assert!(l[0].starts_with(r#"{"input":"a","ok":true,"#), "{out}");
    assert!(l[0].contains(r#""outcome":"fresh""#), "{out}");
    assert!(l[1].starts_with(r#"{"input":"-:2","ok":false,"error":"response.status: expected 100-999","findings":[]}"#), "{out}");
}

#[test]
fn qualified_no_cache_withholds_fields() {
    let (_, out, _) = run(&["--cache", "private", "-R", "Cache-Control: no-cache=\"Set-Cookie\", max-age=60", "--after", "1"], "");
    assert!(out.contains("withhold:  set-cookie"), "{out}");
    assert!(out.contains("served from cache (fresh)"), "{out}");
    assert!(out.contains("httpcache/qualified-directive"), "{out}");
}
