//! cors_check behaviour the Chromium record does not reach: the traps it
//! exists for, the argument forms (objects, pairs, pasted header text, hops),
//! requirements and incomplete answers, wording, and argument errors.

mod common;
use common::*;

fn check(args: Vec<(&str, Json)>) -> Json {
    ok("cors_check", obj(args))
}

fn summary(args: Vec<(&str, Json)>) -> String {
    let r = call("cors_check", obj(args));
    assert!(!r.is_error, "{}", r.summary);
    r.summary
}

fn headers(pairs: &[(&str, &str)]) -> Json {
    obj(pairs.iter().map(|(k, v)| (*k, s(*v))).collect())
}

const APP: &str = "https://app.example";
const API: &str = "https://api.example/v1/items";

fn base(method: &str) -> Vec<(&'static str, Json)> {
    vec![("origin", s(APP)), ("url", s(API)), ("method", s(method))]
}

fn failure(v: &Json) -> &Json {
    get(v, "failure").unwrap_or_else(|| panic!("no failure"))
}

fn fixes_of(v: &Json) -> Vec<(String, String, String, String)> {
    arr_of(v, "fixes")
        .iter()
        .map(|f| {
            (
                str_of(f, "on").to_string(),
                str_of(f, "kind").to_string(),
                str_of(f, "header").to_string(),
                str_of(f, "value").to_string(),
            )
        })
        .collect()
}

fn has_fix(v: &Json, on: &str, header: &str, value: &str) -> bool {
    fixes_of(v).iter().any(|(o, _, h, x)| o == on && h == header && x == value)
}

// ---------------------------------------------------------------------------
// the traps
// ---------------------------------------------------------------------------

#[test]
fn wildcard_with_credentials_is_refused() {
    let mut a = base("PUT");
    a.push(("request_headers", headers(&[("Content-Type", "application/json")])));
    a.push(("credentials", s("include")));
    a.push((
        "preflight_response_headers",
        headers(&[("Access-Control-Allow-Origin", "*"), ("Access-Control-Allow-Methods", "PUT")]),
    ));
    a.push(("response_headers", headers(&[("Access-Control-Allow-Origin", APP)])));
    let v = check(a.clone());
    assert_eq!(str_of(&v, "verdict"), "blocked");
    let f = failure(&v);
    assert_eq!(str_of(f, "stage"), "preflight");
    assert_eq!(str_of(f, "error"), "PreflightWildcardOriginNotAllowed");
    assert!(str_of(f, "explanation").contains("refused when the request includes credentials"));
    let console = str_of(&v, "console");
    assert_eq!(
        console,
        "Access to fetch at 'https://api.example/v1/items' from origin 'https://app.example' has been blocked by CORS policy: Response to preflight request doesn't pass access control check: The value of the 'Access-Control-Allow-Origin' header in the response must not be the wildcard '*' when the request's credentials mode is 'include'."
    );
    assert!(console.ends_with(str_of(f, "reason")));
    assert!(has_fix(&v, "preflight", "Access-Control-Allow-Origin", APP));
    assert!(has_fix(&v, "preflight", "Access-Control-Allow-Credentials", "true"));
    assert!(has_fix(&v, "preflight", "Access-Control-Allow-Headers", "content-type"));
    // why there is a preflight at all
    let p = get(&v, "preflight").unwrap();
    assert!(bool_of(p, "needed"));
    let reasons: Vec<&str> = arr_of(p, "reasons").iter().map(|r| str_of(r, "name")).collect();
    assert_eq!(reasons, ["PUT", "content-type"]);
    let text = summary(a);
    assert!(
        text.starts_with(
            "Blocked at the preflight (OPTIONS https://api.example/v1/items): Access-Control-Allow-Origin is `*`"
        ),
        "{text}"
    );
    assert!(text.contains("Content-Type `application/json` is not application/x-www-form-urlencoded"), "{text}");
    assert!(text.contains("`Access-Control-Allow-Origin: https://app.example`"), "{text}");
}

#[test]
fn json_content_type_needs_a_preflight_and_text_plain_does_not() {
    let mut a = base("POST");
    a.push(("request_headers", headers(&[("Content-Type", "application/json")])));
    let v = check(a);
    assert!(bool_of(get(&v, "preflight").unwrap(), "needed"));
    let mut a = base("POST");
    a.push(("body", s("text")));
    let v = check(a);
    assert!(!bool_of(get(&v, "preflight").unwrap(), "needed"));
    // fetch() adds the body's Content-Type itself
    assert_eq!(str_of(get(&v, "request").unwrap(), "implied_content_type"), "text/plain;charset=UTF-8");
}

#[test]
fn preflight_answered_401_fails_on_status() {
    let mut a = base("DELETE");
    a.push(("request_headers", headers(&[("Authorization", "Bearer t")])));
    a.push(("preflight_response_headers", s("HTTP/1.1 401 Unauthorized\r\nAccess-Control-Allow-Origin: https://app.example\r\nWWW-Authenticate: Bearer\r\n\r\n{\"error\":\"unauthorized\"}")));
    let v = check(a);
    assert_eq!(str_of(failure(&v), "error"), "PreflightInvalidStatus");
    assert!(str_of(failure(&v), "explanation").contains("status 401"));
    let kinds = fixes_of(&v);
    assert!(kinds.iter().any(|(on, k, _, x)| on == "preflight" && k == "status" && x == "204"), "{kinds:?}");
    assert!(has_fix(&v, "preflight", "Access-Control-Allow-Methods", "DELETE"));
    assert!(has_fix(&v, "preflight", "Access-Control-Allow-Headers", "authorization"));
}

#[test]
fn custom_methods_are_case_sensitive() {
    let mut a = base("patch");
    a.push((
        "preflight_response_headers",
        headers(&[("Access-Control-Allow-Origin", APP), ("Access-Control-Allow-Methods", "PATCH")]),
    ));
    let v = check(a);
    assert_eq!(str_of(get(&v, "request").unwrap(), "method"), "patch");
    let f = failure(&v);
    assert_eq!(str_of(f, "error"), "MethodDisallowedByPreflightResponse");
    assert!(str_of(f, "explanation").contains("write `PATCH` in the code"), "{}", str_of(f, "explanation"));
}

#[test]
fn allow_origin_must_equal_the_origin() {
    for (value, says) in [
        ("https://app.example/", "an origin has no trailing slash"),
        ("https://APP.example", "the comparison is exact"),
        ("http://app.example", "scheme, host and port must all match"),
    ] {
        let mut a = base("GET");
        a.push(("response_headers", headers(&[("Access-Control-Allow-Origin", value)])));
        let v = check(a);
        let f = failure(&v);
        assert_eq!(str_of(f, "stage"), "response");
        assert!(str_of(f, "explanation").contains(says), "{value}: {}", str_of(f, "explanation"));
    }
    // a header sent twice is one comma-separated value
    let mut a = base("GET");
    a.push((
        "response_headers",
        arr(vec![
            arr(vec![s("Access-Control-Allow-Origin"), s(APP)]),
            arr(vec![s("Access-Control-Allow-Origin"), s(APP)]),
        ]),
    ));
    let v = check(a);
    assert_eq!(str_of(failure(&v), "error"), "MultipleAllowOriginValues");
}

#[test]
fn a_custom_response_header_needs_expose_headers() {
    let mut a = base("GET");
    a.push(("read", strings(&["X-Total-Count", "Content-Type"])));
    a.push((
        "response_headers",
        headers(&[("Access-Control-Allow-Origin", "*"), ("X-Total-Count", "42"), ("Content-Type", "application/json")]),
    ));
    let v = check(a.clone());
    assert_eq!(str_of(&v, "verdict"), "headers_hidden");
    let r = get(&v, "readable").unwrap();
    assert_eq!(arr_of(r, "unreadable"), &[s("x-total-count")]);
    assert!(has_fix(&v, "response", "Access-Control-Expose-Headers", "x-total-count"));
    let text = summary(a);
    assert!(text.contains("JavaScript cannot read x-total-count (headers.get() returns null)"), "{text}");
    // listed: readable
    let mut a = base("GET");
    a.push(("read", strings(&["X-Total-Count"])));
    a.push((
        "response_headers",
        headers(&[
            ("Access-Control-Allow-Origin", "*"),
            ("Access-Control-Expose-Headers", "X-Total-Count"),
            ("X-Total-Count", "42"),
        ]),
    ));
    let v = check(a);
    assert_eq!(str_of(&v, "verdict"), "readable");
}

#[test]
fn allow_headers_star_and_credentials() {
    // With credentials `*` is a literal name in Access-Control-Allow-Headers.
    let mut a = base("GET");
    a.push(("credentials", s("include")));
    a.push(("request_headers", headers(&[("X-Api-Key", "k")])));
    a.push((
        "preflight_response_headers",
        headers(&[
            ("Access-Control-Allow-Origin", APP),
            ("Access-Control-Allow-Credentials", "true"),
            ("Access-Control-Allow-Headers", "*"),
        ]),
    ));
    let v = check(a);
    let f = failure(&v);
    assert_eq!(str_of(f, "error"), "HeaderDisallowedByPreflightResponse");
    assert!(str_of(f, "explanation").contains("with credentials `*` is a literal name there"));
    // Without credentials `*` covers Authorization in Chromium, unlike the
    // Fetch standard and Firefox: the verdict says so.
    let mut a = base("GET");
    a.push(("request_headers", headers(&[("Authorization", "Bearer t")])));
    a.push((
        "preflight_response_headers",
        headers(&[("Access-Control-Allow-Origin", APP), ("Access-Control-Allow-Headers", "*")]),
    ));
    a.push(("response_headers", headers(&[("Access-Control-Allow-Origin", APP)])));
    let v = check(a);
    assert_eq!(str_of(&v, "verdict"), "readable");
    let notes: Vec<&str> = arr_of(&v, "notes")
        .iter()
        .map(|x| match x {
            Json::String(t) => t.as_str(),
            _ => "",
        })
        .collect();
    assert!(notes.iter().any(|t| t.contains("Firefox require listing `Authorization`")), "{notes:?}");
}

#[test]
fn a_cross_origin_redirect_makes_the_origin_null() {
    let a = vec![
        ("origin", s(APP)),
        ("url", s("https://api.example/a")),
        (
            "hops",
            arr(vec![
                obj(vec![(
                    "response",
                    obj(vec![
                        ("status", n(302)),
                        (
                            "headers",
                            headers(&[("Location", "https://cdn.example/b"), ("Access-Control-Allow-Origin", "*")]),
                        ),
                    ]),
                )]),
                obj(vec![("response", obj(vec![("headers", headers(&[("Access-Control-Allow-Origin", APP)]))]))]),
            ]),
        ),
    ];
    let v = check(a);
    let f = failure(&v);
    assert_eq!(num_of(f, "hop"), 1);
    assert_eq!(str_of(f, "error"), "AllowOriginMismatch");
    assert!(str_of(f, "explanation").contains("the request's origin is `null`"));
    assert!(has_fix(&v, "response", "Access-Control-Allow-Origin", "null"));
    let net = arr_of(&v, "network");
    assert_eq!(get(&net[1], "origin"), Some(&s("null")));
    // the same redirect given flat stops at the next URL and says how to go on
    let text = summary(vec![
        ("origin", s(APP)),
        ("url", s("https://api.example/a")),
        ("response_status", n(302)),
        ("response_headers", headers(&[("Location", "https://cdn.example/b"), ("Access-Control-Allow-Origin", "*")])),
    ]);
    assert!(
        text.contains("redirects to https://cdn.example/b; give that URL's response as hops[1].response"),
        "{text}"
    );
}

#[test]
fn local_network_access() {
    // a public HTTPS page reaching a private address: the user's permission
    let mut a = vec![("origin", s("https://shop.example")), ("url", s("http://192.168.0.10/api"))];
    a.push(("response_headers", headers(&[("Access-Control-Allow-Origin", "*")])));
    let v = check(a.clone());
    let f = failure(&v);
    assert_eq!(str_of(f, "error"), "LocalNetworkAccessPermissionDenied");
    assert!(str_of(f, "explanation").contains("requesting a local address"));
    assert!(fixes_of(&v).iter().any(|(on, kind, _, _)| on == "page" && kind == "page"));
    a.push(("local_network", s("granted")));
    assert_eq!(str_of(&check(a), "verdict"), "readable");
    // a plain-http public page may not reach it at all
    let v = check(vec![
        ("origin", s("http://shop.example")),
        ("url", s("http://localhost:8080/api")),
        ("response_headers", headers(&[("Access-Control-Allow-Origin", "*")])),
    ]);
    assert_eq!(str_of(failure(&v), "error"), "InsecureLocalNetwork");
    // a host name that resolves to a private address, named by the caller
    let v = check(vec![
        ("origin", s("https://shop.example")),
        ("url", s("https://nas.home.arpa/api")),
        ("address_spaces", arr(vec![obj(vec![("origin", s("https://nas.home.arpa")), ("space", s("local"))])])),
        ("response_headers", headers(&[("Access-Control-Allow-Origin", "*")])),
    ]);
    assert_eq!(str_of(failure(&v), "error"), "LocalNetworkAccessPermissionDenied");
}

// ---------------------------------------------------------------------------
// requirements and incomplete answers
// ---------------------------------------------------------------------------

#[test]
fn without_responses_the_tool_lists_what_the_server_must_send() {
    let mut a = base("PATCH");
    a.push(("request_headers", headers(&[("X-Request-Id", "1"), ("Content-Type", "application/json")])));
    a.push(("credentials", s("include")));
    let v = check(a.clone());
    assert_eq!(str_of(&v, "verdict"), "requirements");
    let net = arr_of(&v, "network");
    assert_eq!(net.len(), 2, "the preflight, then the request itself");
    assert!(bool_of(&net[0], "preflight") && !bool_of(&net[1], "preflight"));
    assert_eq!(str_of(&net[0], "access_control_request_headers"), "content-type,x-request-id");
    assert_eq!(
        str_of(&net[0], "curl"),
        "curl -sS -o /dev/null -D - -X OPTIONS https://api.example/v1/items -H 'Origin: https://app.example' -H 'Access-Control-Request-Method: PATCH' -H 'Access-Control-Request-Headers: content-type,x-request-id'"
    );
    assert_eq!(
        str_of(&net[1], "curl"),
        "curl -sS -o /dev/null -D - -X PATCH https://api.example/v1/items -H 'Origin: https://app.example' -H 'X-Request-Id: 1' -H 'Content-Type: application/json'"
    );
    assert!(has_fix(&v, "preflight", "Access-Control-Allow-Methods", "PATCH"));
    assert!(has_fix(&v, "preflight", "Access-Control-Allow-Headers", "content-type, x-request-id"));
    assert!(has_fix(&v, "response", "Access-Control-Allow-Credentials", "true"));
    let text = summary(a);
    assert!(text.starts_with("Chromium sends a preflight first (the method PATCH is not GET, HEAD or POST; x-request-id is not a CORS-safelisted header;"), "{text}");
    assert!(
        text.contains("the server must answer the preflight with a 2xx status such as 204 (no redirect)"),
        "{text}"
    );
    // optional headers stay out of the sentence
    assert!(!text.contains("Max-Age"), "{text}");
    // a simple request: no preflight
    let v = check(base("GET"));
    let net = arr_of(&v, "network");
    assert_eq!(net.len(), 1);
    assert_eq!(
        str_of(&net[0], "curl"),
        "curl -sS -o /dev/null -D - https://api.example/v1/items -H 'Origin: https://app.example'"
    );
    // same origin: nothing to send
    let v = check(vec![("origin", s(APP)), ("url", s("https://app.example/api"))]);
    assert!(!bool_of(get(&v, "request").unwrap(), "cross_origin"));
    assert!(arr_of(&v, "fixes").is_empty());
}

#[test]
fn a_missing_preflight_answer_is_named_and_the_response_still_checked() {
    let mut a = base("POST");
    a.push(("request_headers", headers(&[("Content-Type", "application/json")])));
    a.push((
        "response_headers",
        s("HTTP/2 200\naccess-control-allow-origin: https://app.example/\ncontent-type: application/json\n"),
    ));
    let v = check(a.clone());
    assert_eq!(str_of(&v, "verdict"), "incomplete");
    let needs = get(&v, "needs").unwrap();
    assert_eq!((num_of(needs, "hop"), str_of(needs, "response")), (0, "preflight"));
    assert!(fixes_of(&v).iter().all(|(on, _, _, _)| on == "preflight"));
    let after = get(&v, "after_preflight").unwrap();
    assert_eq!(str_of(after, "verdict"), "blocked");
    assert!(str_of(failure(after), "explanation").contains("an origin has no trailing slash"));
    // the network shows the request that follows the preflight
    assert_eq!(arr_of(&v, "network").len(), 2);
    let text = summary(a);
    assert!(text.contains("No answer to it was given: pass preflight_response_headers"), "{text}");
    assert!(text.contains("With such a preflight, the response given is blocked at the response"), "{text}");
    // only the preflight given: the response is missing
    let mut a = base("PUT");
    a.push((
        "preflight_response_headers",
        headers(&[("Access-Control-Allow-Origin", APP), ("Access-Control-Allow-Methods", "PUT")]),
    ));
    let v = check(a);
    let needs = get(&v, "needs").unwrap();
    assert_eq!(str_of(needs, "response"), "response");
    assert!(has_fix(&v, "response", "Access-Control-Allow-Origin", APP));
}

// ---------------------------------------------------------------------------
// argument forms and wording
// ---------------------------------------------------------------------------

#[test]
fn pasted_header_text() {
    // curl -i output: an interim 100, the status line, headers, the body
    let text = "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: https://app.example\r\nX-Id:7\r\n\r\n{\"a\":1}\n";
    let mut a = base("GET");
    a.push(("response_headers", s(text)));
    a.push(("read", strings(&["x-id"])));
    let v = check(a);
    assert_eq!(str_of(&v, "verdict"), "headers_hidden");
    assert_eq!(num_of(get(&v, "readable").unwrap(), "status"), 200);
    // DevTools' HTTP/2 request view: pseudo-headers are skipped, with a note
    let mut a = base("GET");
    a.push(("request_headers", s(":method: GET\n:path: /v1/items\nauthorization: Bearer t\n")));
    let v = check(a);
    assert_eq!(arr_of(get(&v, "request").unwrap(), "headers").len(), 1);
    assert!(
        arr_of(&v, "notes")
            .iter()
            .any(|x| *x == s("request_headers: skipped the HTTP/2 pseudo-headers :method, :path."))
    );
    // DevTools' Disable cache headers: a note
    let mut a = base("GET");
    a.push(("request_headers", s("Cache-Control: no-cache\nPragma: no-cache")));
    let text = summary(a);
    assert!(text.contains("Disable cache"), "{text}");
}

#[test]
fn forbidden_request_headers_are_dropped() {
    let mut a = base("GET");
    a.push(("request_headers", headers(&[("Cookie", "sid=1"), ("Origin", "https://evil.example"), ("X-Ok", "1")])));
    let v = check(a);
    let req = get(&v, "request").unwrap();
    let dropped: Vec<&str> = arr_of(req, "dropped_headers").iter().map(|d| str_of(d, "name")).collect();
    assert_eq!(dropped, ["Cookie", "Origin"]);
    assert_eq!(arr_of(req, "headers").len(), 1);
}

#[test]
fn fetch_refuses_some_requests_before_sending() {
    let v = check(base("CONNECT"));
    assert_eq!(str_of(&v, "verdict"), "invalid_request");
    assert_eq!(str_of(&v, "error"), "'CONNECT' HTTP method is unsupported.");
    assert!(arr_of(&v, "network").is_empty());
    let mut a = base("GET");
    a.push(("body", s("text")));
    let v = check(a);
    assert_eq!(str_of(&v, "error"), "Request with GET/HEAD method cannot have body.");
}

#[test]
fn preflight_cache_lifetime() {
    let mut a = base("PUT");
    a.push((
        "preflight_response_headers",
        headers(&[
            ("Access-Control-Allow-Origin", APP),
            ("Access-Control-Allow-Methods", "PUT"),
            ("Access-Control-Max-Age", "86400"),
        ]),
    ));
    a.push(("response_headers", headers(&[("Access-Control-Allow-Origin", APP)])));
    let v = check(a);
    let cache = arr_of(&v, "preflight_cache");
    assert_eq!(num_of(&cache[0], "seconds"), 7200);
    assert!(str_of(&cache[0], "why").contains("capped"));
}

#[test]
fn curl_quotes_for_the_shell() {
    let v = check(vec![
        ("origin", s(APP)),
        ("url", s("https://api.example/search?q=a b")),
        ("request_headers", headers(&[("X-Note", "it's")])),
    ]);
    let net = arr_of(&v, "network");
    assert_eq!(net.len(), 2);
    let curl = str_of(&net[1], "curl");
    assert!(curl.contains(r"-H 'X-Note: it'\''s'"), "{curl}");
    assert!(curl.contains("'https://api.example/search?q=a%20b'"), "{curl}");
}

// ---------------------------------------------------------------------------
// argument errors
// ---------------------------------------------------------------------------

#[test]
fn argument_errors() {
    let e = err("cors_check", obj(vec![("origin", s("app.example")), ("url", s(API))]));
    assert!(e.starts_with("origin \"app.example\":"), "{e}");
    let e = err("cors_check", obj(vec![("url", s(API))]));
    assert!(e.contains("origin"), "{e}");
    let mut a = base("GET");
    a.push(("response_headers", headers(&[("Access-Control-Allow-Origin", "*")])));
    a.push(("hops", arr(vec![obj(vec![])])));
    let e = err("cors_check", obj(a));
    assert!(e.starts_with("give either hops or response_headers, not both"), "{e}");
    let mut a = base("GET");
    a.push(("response_headers", obj(vec![("Access-Control-Allow-Origin", n(1))])));
    let e = err("cors_check", obj(a));
    assert!(e.contains("is not a string"), "{e}");
    let mut a = base("GET");
    a.push(("response_headers", s("HTTP/1.1 200 OK\nnot a header line\n")));
    let e = err("cors_check", obj(a));
    assert!(e.starts_with("response_headers: line 2: not a `Name: value` line"), "{e}");
    let mut a = base("GET");
    a.push(("response_status", n(204)));
    a.push(("response_headers", s("HTTP/1.1 200 OK\nA: b\n")));
    let e = err("cors_check", obj(a));
    assert!(e.contains("the status line says 200 and the status argument 204"), "{e}");
    let mut a = base("GET");
    a.push(("body", s("xml")));
    let e = err("cors_check", obj(a));
    assert!(e.starts_with("body \"xml\""), "{e}");
    let mut a = base("GET");
    a.push(("credentials", s("true")));
    assert!(!err("cors_check", obj(a)).is_empty());
}
