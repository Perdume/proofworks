//! The command line: help, version, usage errors, exit codes, text and JSON
//! reports, scenario files, the preflight cache across scenarios.

use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], stdin: &str) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_corsguard")).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

const APP: &str = "https://app.example";
const API: &str = "https://api.example/v1/items";

#[test]
fn help_and_version() {
    for h in ["--help", "-h"] {
        let (code, out, err) = run(&[h], "");
        assert_eq!(code, 0);
        assert!(out.starts_with("corsguard - "), "{out}");
        assert!(out.contains("Exit status:"));
        assert!(err.is_empty());
    }
    let (code, out, _) = run(&["--version"], "");
    assert_eq!((code, out.as_str()), (0, concat!("corsguard ", env!("CARGO_PKG_VERSION"), "\n")));
    let (code, out, _) = run(&["-V"], "");
    assert_eq!(code, 0);
    assert!(out.starts_with("corsguard "));
    // --help wins wherever it appears.
    let (code, out, _) = run(&["--origin", "x", "stray", "--help"], "");
    assert_eq!(code, 0);
    assert!(out.starts_with("corsguard - "));
}

#[test]
fn json_findings_shape() {
    let (code, out, _) = run(&["--json", "--origin", APP, "--url", API, "-R", "Access-Control-Allow-Origin: *", "-R", "X-Total: 3", "--read", "X-Total"], "");
    assert_eq!(code, 1);
    assert!(
        out.starts_with(concat!(
            r#"{"input":"https://api.example/v1/items","ok":false,"findings":[{"rule":"corsguard/header-not-exposed","#,
            r#""severity":"medium","message":"JavaScript cannot read the response header x-total: list it in Access-Control-Expose-Headers"}],"#,
            r#""verdict":"readable","#
        )),
        "{out}"
    );
    let (code, out, _) = run(&["--json", "--origin", APP, "--url", API, "-X", "TRACE"], "");
    assert_eq!(code, 1);
    assert!(out.contains(r#""ok":false,"findings":[{"rule":"corsguard/invalid-request","severity":"high","message":"fetch() throws TypeError: 'TRACE' HTTP method is unsupported."}],"verdict":"invalid""#), "{out}");
    let (code, out, _) = run(&["--json", "--origin", APP, "--url", API, "-X", "DELETE"], "");
    assert_eq!(code, 0);
    assert!(out.starts_with(r#"{"input":"https://api.example/v1/items","ok":true,"findings":[],"verdict":"requirements","#), "{out}");
    assert!(!out.contains('\u{2028}'));
}

#[test]
fn usage_errors_exit_2() {
    for (args, msg) in [
        (&["--bogus"][..], "unknown option '--bogus'"),
        (&[][..], "give --origin and --url"),
        (&["--origin", APP][..], "give --origin and --url"),
        (&["--origin", "app.example", "--url", API][..], "--origin 'app.example'"),
        (&["--origin", APP, "--url", API, "--credentials", "all"][..], "--credentials"),
        (&["--origin", APP, "--url", API, "--status", "abc"][..], "--status"),
        (&["--origin", APP, "--url", API, "-H", "no colon"][..], "--header takes 'Name: value'"),
        (&["--origin", APP, "--url"][..], "--url"),
    ] {
        let (code, out, err) = run(args, "");
        assert_eq!(code, 2, "{args:?}: {out}{err}");
        assert!(err.starts_with("corsguard: "), "{args:?}: {err}");
        assert!(err.contains(msg), "{args:?}: {err}");
        assert!(err.ends_with("Try 'corsguard --help'.\n"), "{args:?}: {err}");
        assert!(out.is_empty());
    }
}

#[test]
fn readable_simple_get() {
    let (code, out, _) = run(&["--origin", APP, "--url", API, "-R", "Access-Control-Allow-Origin: *", "-R", "Content-Type: text/plain"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("READABLE  GET https://api.example/v1/items  from https://app.example"), "{out}");
    assert!(out.contains("preflight      not needed"), "{out}");
    assert!(out.contains("JS can read    content-type"), "{out}");
}

#[test]
fn wildcard_with_credentials_is_blocked_with_the_console_message() {
    let (code, out, _) = run(
        &[
            "--origin",
            APP,
            "--url",
            API,
            "-X",
            "PUT",
            "-H",
            "Content-Type: application/json",
            "--credentials",
            "include",
            "-P",
            "Access-Control-Allow-Origin: *",
            "-P",
            "Access-Control-Allow-Methods: PUT",
            "-R",
            "Access-Control-Allow-Origin: *",
        ],
        "",
    );
    assert_eq!(code, 1, "{out}");
    assert!(out.starts_with("BLOCKED   PUT"), "{out}");
    assert!(out.contains("failed at      preflight (hop 0): PreflightWildcardOriginNotAllowed"), "{out}");
    assert!(out.contains(
        "chromium says  Access to fetch at 'https://api.example/v1/items' from origin 'https://app.example' has been blocked by CORS policy: \
         Response to preflight request doesn't pass access control check: The value of the 'Access-Control-Allow-Origin' header in the \
         response must not be the wildcard '*' when the request's credentials mode is 'include'."
    ));
    assert!(out.contains("Access-Control-Request-Headers: content-type"), "{out}");
    assert!(out.contains("Access-Control-Allow-Origin: https://app.example"), "{out}");
    assert!(out.contains("Access-Control-Allow-Credentials: true"), "{out}");
}

#[test]
fn hidden_header_fails_read() {
    let args = ["--origin", APP, "--url", API, "-R", "Access-Control-Allow-Origin: https://app.example", "-R", "X-Total: 3", "--read", "X-Total"];
    let (code, out, _) = run(&args, "");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("not readable   x-total (asked with --read)"), "{out}");
    assert!(out.contains("Access-Control-Expose-Headers: x-total"), "{out}");
    let mut exposed = args.to_vec();
    exposed.extend(["-R", "Access-Control-Expose-Headers: X-Total"]);
    let (code, out, _) = run(&exposed, "");
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("JS can read    x-total"), "{out}");
}

#[test]
fn requirements_mode() {
    let (code, out, _) = run(&["--origin", APP, "--url", API, "-X", "PATCH", "-H", "X-Request-Id: 1"], "");
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("REQUIRES  PATCH"), "{out}");
    assert!(out.contains("Access-Control-Request-Method: PATCH"), "{out}");
    assert!(out.contains("Access-Control-Allow-Methods: PATCH"), "{out}");
    assert!(out.contains("Access-Control-Allow-Headers: x-request-id"), "{out}");
    let (code, out2, _) = run(&["--requirements", "--origin", APP, "--url", API, "-X", "PATCH", "-H", "X-Request-Id: 1"], "");
    assert_eq!((code, out2), (0, out));
    // Same origin: nothing to send.
    let (code, out, _) = run(&["--origin", "https://api.example", "--url", API, "-X", "DELETE"], "");
    assert_eq!(code, 0);
    assert!(out.contains("nothing: same-origin requests need no CORS headers"), "{out}");
}

#[test]
fn invalid_request_is_a_type_error() {
    let (code, out, _) = run(&["--origin", APP, "--url", API, "-X", "TRACE", "-R", "Access-Control-Allow-Origin: *"], "");
    assert_eq!(code, 1);
    assert!(out.starts_with("INVALID"), "{out}");
    assert!(out.contains("'TRACE' HTTP method is unsupported."), "{out}");
}

#[test]
fn local_network_access() {
    let base = ["--origin", "https://site.example", "--url", "http://192.168.1.10/api", "--page-space", "public", "-R", "Access-Control-Allow-Origin: *"];
    let (code, out, _) = run(&base, "");
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("Permission was denied for this request to access the `local` address space."), "{out}");
    let mut granted = base.to_vec();
    granted.extend(["--local-network", "granted"]);
    let (code, out, _) = run(&granted, "");
    assert_eq!(code, 0, "{out}");
}

#[test]
fn json_lines_and_redirect_scenarios() {
    let input = concat!(
        r#"{"origin":"https://app.example","url":"https://a.example/x","hops":["#,
        r#"{"response":{"status":302,"headers":{"Location":"https://b.example/y","Access-Control-Allow-Origin":"*"}}},"#,
        r#"{"response":{"headers":{"Access-Control-Allow-Origin":"https://app.example"}}}]}"#,
        "\n\n",
        r#"{"origin":"null","url":"https://a.example/x","response":{"headers":{"Access-Control-Allow-Origin":"null"}}}"#,
        "\n",
    );
    let (code, out, err) = run(&["--scenario", "-", "--json"], input);
    assert_eq!(code, 1, "{out}{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    // After a cross-origin redirect the origin is tainted to `null`.
    // CLI.md: input, ok, findings first, then the verdict.
    assert!(lines[0].starts_with(r#"{"input":"-#1","ok":false,"findings":[{"rule":"corsguard/allow-origin-mismatch","severity":"high","message":"Access to fetch at 'https://b.example/y'"#), "{}", lines[0]);
    assert!(lines[0].contains(r#","verdict":"blocked","#), "{}", lines[0]);
    assert!(lines[0].contains("(redirected from 'https://a.example/x') from origin 'https://app.example'"), "{}", lines[0]);
    assert!(lines[0].contains(r#""origin":"null""#), "{}", lines[0]);
    assert!(lines[1].starts_with(r#"{"input":"-#2","ok":true,"findings":[],"verdict":"readable","#), "{}", lines[1]);

    let (code, _, err) = run(&["--scenario", "-"], "{\"origin\": 1}");
    assert_eq!(code, 2);
    assert!(err.starts_with("corsguard: scenario 1: "), "{err}");
}

#[test]
fn session_shares_the_preflight_cache() {
    let one = r#"{"origin":"https://a.example","url":"https://b.example/x","method":"PUT","preflight":{"headers":{"Access-Control-Allow-Origin":"https://a.example","Access-Control-Allow-Methods":"PUT","Access-Control-Max-Age":"60"}},"response":{"headers":{"Access-Control-Allow-Origin":"https://a.example"}}}"#;
    let two = r#"{"origin":"https://a.example","url":"https://b.example/x","method":"PUT","response":{"headers":{"Access-Control-Allow-Origin":"https://a.example"}}}"#;
    let input = format!("{one}\n{two}\n");
    let (code, out, _) = run(&["--scenario", "-", "--session", "--json"], &input);
    assert_eq!(code, 0, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].contains(r#""method":"OPTIONS""#));
    assert!(!lines[1].contains(r#""method":"OPTIONS""#), "{}", lines[1]);
    // Without --session the second scenario lacks the preflight response it
    // needs: the verdict waits for it (exit 0, like --requirements).
    let (code, out, _) = run(&["--scenario", "-", "--json"], &input);
    assert_eq!(code, 0);
    assert!(out.lines().nth(1).unwrap().starts_with(r#"{"input":"-#2","ok":true,"findings":[],"verdict":"incomplete""#), "{out}");
}
