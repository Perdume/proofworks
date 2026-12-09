//! The data-driven cookie tests of web-platform-tests, run against the jar.
//!
//! tests/data/wpt.jsonl is extracted from WPT (commit and procedure in
//! research/cookieguard/wpt/) without running any WPT code. Each test sets
//! cookies through `Set-Cookie` or `document.cookie` and compares what
//! `document.cookie` (or the `Cookie` header seen by /cookies/resources/list.py)
//! returns with the value the WPT authors expect from an RFC 6265bis browser.

mod common;
use common::json::{self, Json};
use cookieguard::date::days_from_civil;
use cookieguard::jar::{GetContext, Jar, Origin, SetContext};
use cookieguard::request;

const CROSS_SITE_HOST: &str = "not-web-platform.test";

/// WPT expectations that contradict RFC 6265bis, with the evidence. Each must
/// keep failing here, and every browser in tests/data/wpt-browsers.tsv fails it.
const WPT_BUGS: &[(&str, &str)] = &[(
    "Cookie with %x9 after Secure attribute is handled correctly.",
    "the page is http://, so `Secure` (with the trailing HTAB trimmed, §5.6 step 5) makes \
     §5.7 step 13 ignore the cookie; the test expects it stored",
)];

/// The HTTP layer, not the cookie algorithm, decides what happens to CR, LF and
/// NUL in a header (RFC 9110 §5.5, RFC 9112 §2.2): reject the message, replace
/// the byte with SP, or end the field line at a bare CR or LF. WPT accepts any
/// of these, depending on the test.
fn transport_variants(b: &[u8]) -> Vec<Option<Vec<u8>>> {
    if !b.iter().any(|&c| matches!(c, 0 | b'\n' | b'\r')) {
        return vec![Some(b.to_vec())];
    }
    let replaced = b.iter().map(|&c| if matches!(c, 0 | b'\n' | b'\r') { b' ' } else { c }).collect();
    let cut = b.iter().position(|&c| matches!(c, b'\n' | b'\r')).map(|i| b[..i].to_vec());
    vec![None, Some(replaced), cut]
}

fn cookies(j: &Json) -> Vec<String> {
    match j {
        Json::Str(s) => vec![s.clone()],
        Json::Arr(a) => a.iter().map(|x| x.str().to_string()).collect(),
        _ => panic!("cookie"),
    }
}

/// wptserve's isomorphic_encode: one byte per code point up to U+00FF.
fn latin1(s: &str) -> Option<Vec<u8>> {
    s.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect()
}

fn http_has(jar: &mut Jar, host: &str, secure: bool, same_site: bool, name: &str, value: &str, now: i64) -> bool {
    let o = Origin { host: host.as_bytes(), path: b"/cookies/resources/list.py", secure };
    let ctx = GetContext { same_site, ..GetContext::HTTP };
    let h = jar.cookie_string(&o, &ctx, now);
    request::parse(&h).iter().any(|(n, v)| *n == name.as_bytes() && *v == value.as_bytes())
}

#[test]
fn wpt() {
    let now = days_from_civil(2026, 12, 9) * 86_400;
    let data = include_str!("data/wpt.jsonl");
    let mut pass = 0;
    let mut fails = Vec::new();
    for line in data.lines() {
        let t = json::parse(line);
        let kind = t.get("kind").unwrap().str();
        let host = t.get("host").unwrap().str();
        let secure = t.get("secure").unwrap().bool();
        let page_path = t.get("page_path").unwrap().str();
        let name = t.get("name").unwrap().str();
        let mut jar = Jar::new();
        let ok = match kind {
            "http" | "dom" => {
                let expected = t.get("expected").unwrap().str();
                let set_path = if kind == "http" { "/cookies/resources/cookie.py" } else { page_path };
                let o = Origin { host: host.as_bytes(), path: set_path.as_bytes(), secure };
                let read_path = if kind == "http" && t.get("default_path").unwrap().bool() {
                    "/cookies/resources/echo-cookie.html"
                } else {
                    page_path
                };
                let r = Origin { host: host.as_bytes(), path: read_path.as_bytes(), secure };
                let lines: Vec<Vec<u8>> = cookies(t.get("cookie").unwrap())
                    .iter()
                    .map(|c| if kind == "http" { latin1(c).expect("Latin-1") } else { c.as_bytes().to_vec() })
                    .collect();
                // The outcomes the transport allows (only one, without CR/LF/NUL).
                let n_var = if kind == "http" { 3 } else { 1 };
                let mut outcomes = Vec::new();
                for v in 0..n_var {
                    let mut jar = Jar::new();
                    let mut failed_fetch = false;
                    for l in &lines {
                        let vars = if kind == "http" { transport_variants(l) } else { vec![Some(l.clone())] };
                        match vars.get(v).or(vars.first()).cloned().flatten() {
                            Some(b) => {
                                let ctx = if kind == "http" { SetContext::HTTP } else { SetContext::SCRIPT };
                                let _ = jar.set(&b, &o, &ctx, now);
                            }
                            None => failed_fetch = true,
                        }
                    }
                    let got = String::from_utf8_lossy(&jar.cookie_string(&r, &GetContext::SCRIPT, now)).into_owned();
                    outcomes.push((failed_fetch, got));
                }
                let allow_fail = t.get("allow_fetch_failure").unwrap().bool();
                let ok = outcomes.iter().any(|(failed, got)| if *failed { allow_fail } else { got == expected });
                ok || {
                    let got = &outcomes[0].1;
                    fails.push((
                        name.to_string(),
                        format!(
                            "{}: {name}\n    cookie {:?}\n    expected {expected:?}\n    got      {got:?}",
                            t.get("page").unwrap().str(),
                            cookies(t.get("cookie").unwrap())
                        ),
                    ));
                    false
                }
            }
            "prefix-http" => {
                let cross = t.get("cross_site").unwrap().bool();
                let (h, sec) = if cross { (CROSS_SITE_HOST, true) } else { (host, secure) };
                let o = Origin { host: h.as_bytes(), path: b"/cookies/resources/set.py", secure: sec };
                let c = t.get("cookie").unwrap().str();
                let ctx = SetContext { same_site: !cross, ..SetContext::HTTP };
                let _ = jar.set(c.as_bytes(), &o, &ctx, now);
                let n = t.get("cookie_name").unwrap().str();
                let v = t.get("cookie_value").unwrap().str();
                let got = http_has(&mut jar, h, sec, !cross, n, v, now);
                got == t.get("expect_http").unwrap().bool() || {
                    fails.push((
                        name.to_string(),
                        format!(
                            "{}: {name}\n    cookie {c:?}\n    expected via HTTP: {}",
                            t.get("page").unwrap().str(),
                            !got
                        ),
                    ));
                    false
                }
            }
            "prefix-dom" => {
                let o = Origin { host: host.as_bytes(), path: page_path.as_bytes(), secure };
                let c = t.get("cookie").unwrap().str();
                let _ = jar.set(c.as_bytes(), &o, &SetContext::SCRIPT, now);
                let n = t.get("cookie_name").unwrap().str();
                let v = t.get("cookie_value").unwrap().str();
                let dom = jar.cookie_string(&o, &GetContext::SCRIPT, now);
                let in_dom = request::parse(&dom).iter().any(|(a, b)| *a == n.as_bytes() && *b == v.as_bytes());
                let via_http = http_has(&mut jar, host, secure, true, n, v, now);
                (in_dom == t.get("expect_dom").unwrap().bool() && via_http == t.get("expect_http").unwrap().bool()) || {
                    fails.push((
                        name.to_string(),
                        format!(
                            "{}: {name}\n    cookie {c:?}\n    dom {in_dom} http {via_http}",
                            t.get("page").unwrap().str()
                        ),
                    ));
                    false
                }
            }
            k => panic!("unknown kind {k}"),
        };
        if ok {
            pass += 1;
        }
    }
    // Browsers on the same tests.
    let browsers = include_str!("data/wpt-browsers.tsv");
    let mut passes = [0usize; 3];
    let mut rows = 0;
    for l in browsers.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = l.split('\t').collect();
        rows += 1;
        for b in 0..3 {
            passes[b] += usize::from(f[2 + b] == "PASS");
        }
        if let Some((_, why)) = WPT_BUGS.iter().find(|(n, _)| *n == f[1]) {
            assert!(f[2..5].iter().all(|s| *s != "PASS"), "a browser passes {}: revisit WPT_BUGS ({why})", f[1]);
        }
    }
    assert_eq!(rows, pass + fails.len(), "wpt-browsers.tsv is out of date");
    let mut unexpected = 0;
    for (name, f) in &fails {
        match WPT_BUGS.iter().find(|(n, _)| n == name) {
            Some((_, why)) => println!("WPT bug (all browsers fail it too): {name}: {why}"),
            None => {
                unexpected += 1;
                println!("FAIL {f}");
            }
        }
    }
    let bugs_hit = fails.len() - unexpected;
    assert_eq!(bugs_hit, WPT_BUGS.len(), "a WPT_BUGS entry passes now");
    println!(
        "wpt: {pass} of {} WPT cookie tests pass (the rest: {} WPT bug that every browser fails too); chrome 158 passes {}, firefox 161 {}, safari 27.2 {}",
        pass + fails.len(),
        bugs_hit,
        passes[0],
        passes[1],
        passes[2]
    );
    assert_eq!(unexpected, 0, "{unexpected} WPT tests fail");
}
