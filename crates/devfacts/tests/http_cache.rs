//! http_cache_check behaviour the recorded oracles do not reach: the traps it
//! exists for, the argument forms (objects, pairs, pasted curl output, times),
//! the wording, and argument errors.

mod common;
use common::*;

const DATE: &str = "Thu, 01 Jan 2026 00:00:00 GMT";

fn headers(pairs: &[(&str, &str)]) -> Json {
    obj(pairs.iter().map(|(k, v)| (*k, s(*v))).collect())
}

fn response(pairs: &[(&str, &str)]) -> Json {
    obj(vec![("headers", headers(pairs))])
}

fn check(args: Vec<(&str, Json)>) -> Json {
    ok("http_cache_check", obj(args))
}

fn summary(args: Vec<(&str, Json)>) -> String {
    let r = call("http_cache_check", obj(args));
    assert!(!r.is_error, "{}", r.summary);
    r.summary
}

/// The entry for one cache.
fn cache<'a>(v: &'a Json, kind: &str) -> &'a Json {
    arr_of(v, "caches").iter().find(|c| str_of(c, "cache") == kind).unwrap_or_else(|| panic!("no {kind} cache"))
}

fn number(v: &Json, key: &str) -> f64 {
    match get(v, key) {
        Some(Json::Number(x)) => *x,
        other => panic!("{key}: expected a number, got {other:?}"),
    }
}

fn reuse(c: &Json) -> &Json {
    get(c, "reuse").filter(|r| **r != Json::Null).unwrap_or_else(|| panic!("no reuse"))
}

fn outcome(c: &Json) -> &str {
    str_of(reuse(c), "outcome")
}

fn rules(items: &[Json]) -> Vec<&str> {
    items.iter().map(|x| str_of(x, "rule")).collect()
}

fn timeline(c: &Json) -> Vec<(usize, &str)> {
    arr_of(c, "timeline").iter().map(|x| (num_of(x, "from_seconds"), str_of(x, "outcome"))).collect()
}

// ---------------------------------------------------------------------------
// the traps
// ---------------------------------------------------------------------------

#[test]
fn no_cache_is_stored_and_revalidated_every_time() {
    let v = check(vec![("response", response(&[("Date", DATE), ("Cache-Control", "no-cache"), ("ETag", "\"a\"")]))]);
    for kind in ["shared", "private"] {
        let c = cache(&v, kind);
        assert!(bool_of(c, "storable"), "{kind}: no-cache stores");
        assert_eq!(outcome(c), "validate");
        assert_eq!(str_of(reuse(c), "if_none_match"), "\"a\"");
        assert_eq!(timeline(c), vec![(0, "validate")]);
    }
    assert!(rules(arr_of(&v, "findings")).contains(&"httpcache/no-cache-stores"));
}

#[test]
fn no_store_is_not_stored_anywhere() {
    let v = check(vec![("response", response(&[("Cache-Control", "no-store, max-age=600")]))]);
    for kind in ["shared", "private"] {
        let c = cache(&v, kind);
        assert!(!bool_of(c, "storable"));
        assert_eq!(rules(arr_of(c, "store")), ["no-store"]);
        assert_eq!(get(c, "reuse"), Some(&Json::Null));
        assert!(arr_of(c, "timeline").is_empty());
    }
    let text = summary(vec![("response", response(&[("Cache-Control", "no-store")]))]);
    assert!(text.starts_with("Each cache, shared (CDN, proxy) and private (browser): does not store it"), "{text}");
}

#[test]
fn private_stays_out_of_shared_caches_and_s_maxage_is_theirs() {
    let v = check(vec![("response", response(&[("Date", DATE), ("Cache-Control", "private, max-age=600")]))]);
    assert!(!bool_of(cache(&v, "shared"), "storable"));
    assert!(bool_of(cache(&v, "private"), "storable"));
    let v = check(vec![("response", response(&[("Date", DATE), ("Cache-Control", "max-age=300, s-maxage=3600")]))]);
    let (shared, private) = (cache(&v, "shared"), cache(&v, "private"));
    assert_eq!((number(shared, "lifetime_seconds"), str_of(shared, "lifetime_source")), (3600.0, "s-maxage"));
    assert_eq!((number(private, "lifetime_seconds"), str_of(private, "lifetime_source")), (300.0, "max-age"));
}

#[test]
fn no_cache_control_still_caches_from_last_modified() {
    // 31 days since Last-Modified: 10 % is 267,840 s (about three days).
    let v = check(vec![
        ("response", response(&[("Date", DATE), ("Last-Modified", "Mon, 01 Dec 2025 00:00:00 GMT")])),
        ("response_age_seconds", n(86_400)),
    ]);
    let c = cache(&v, "private");
    assert_eq!((number(c, "lifetime_seconds"), str_of(c, "lifetime_source")), (267_840.0, "heuristic"));
    assert_eq!(outcome(c), "fresh");
    assert_eq!(timeline(c), vec![(0, "fresh"), (267_840, "validate")]);
    assert!(rules(arr_of(&v, "findings")).contains(&"httpcache/heuristic-freshness"));
}

#[test]
fn an_age_header_makes_a_response_stale_on_arrival() {
    let v = check(vec![
        ("response", response(&[("Date", DATE), ("Cache-Control", "max-age=60"), ("Age", "1200"), ("ETag", "\"x\"")])),
        ("cache", s("private")),
    ]);
    let c = cache(&v, "private");
    assert!(!bool_of(c, "fresh"));
    assert_eq!(number(c, "remaining_seconds"), -1140.0);
    assert_eq!(number(get(c, "age").unwrap(), "corrected_initial_age"), 1200.0);
    assert_eq!(outcome(c), "validate");
    let text = summary(vec![
        ("response", response(&[("Date", DATE), ("Cache-Control", "max-age=60"), ("Age", "1200")])),
        ("cache", s("private")),
    ]);
    assert!(text.contains("already 1200 s old on arrival"), "{text}");
    // The request-to-response delay adds to the Age header (RFC 9111 §4.2.3).
    let v = check(vec![
        ("response", response(&[("Date", DATE), ("Cache-Control", "max-age=600"), ("Age", "100")])),
        ("response_delay_seconds", n(10)),
        ("cache", s("private")),
    ]);
    assert_eq!(number(get(cache(&v, "private"), "age").unwrap(), "corrected_age_value"), 110.0);
}

#[test]
fn authorization_keeps_responses_out_of_shared_caches_unless_allowed() {
    let req = obj(vec![("headers", headers(&[("Authorization", "Bearer t")]))]);
    let v = check(vec![("request", req.clone()), ("response", response(&[("Cache-Control", "max-age=60")]))]);
    assert_eq!(rules(arr_of(cache(&v, "shared"), "store")), ["authorization"]);
    assert!(bool_of(cache(&v, "private"), "storable"));
    let v = check(vec![("request", req), ("response", response(&[("Cache-Control", "max-age=60, must-revalidate")]))]);
    assert!(bool_of(cache(&v, "shared"), "storable"), "must-revalidate lets a shared cache store it");
    assert!(rules(arr_of(&v, "findings")).contains(&"httpcache/authorized-shared"));
}

#[test]
fn set_cookie_in_a_shared_cache_is_a_high_finding() {
    let text = summary(vec![("response", response(&[("Cache-Control", "public, max-age=600"), ("Set-Cookie", "sid=1")]))]);
    assert!(text.contains("Findings: high httpcache/set-cookie-shared"), "{text}");
}

#[test]
fn the_timeline_follows_stale_while_revalidate() {
    let v = check(vec![
        ("response", response(&[("Date", DATE), ("Cache-Control", "max-age=600, stale-while-revalidate=60"), ("ETag", "\"r\"")])),
        ("cache", s("shared")),
        ("response_age_seconds", n(630)),
    ]);
    let c = cache(&v, "shared");
    assert_eq!(timeline(c), vec![(0, "fresh"), (600, "stale-while-revalidate"), (660, "validate")]);
    assert_eq!(outcome(c), "stale-while-revalidate");
    assert!(bool_of(reuse(c), "served_from_cache"));
    assert_eq!(number(c, "ttl_seconds"), 30.0);
}

#[test]
fn the_repeat_request_can_differ() {
    let res = response(&[("Date", DATE), ("Cache-Control", "max-age=600"), ("ETag", "\"m\""), ("Vary", "Accept-Encoding")]);
    let gzip = obj(vec![("headers", headers(&[("Accept-Encoding", "gzip")]))]);
    // Default: the same request again, so Vary matches.
    let v = check(vec![("request", gzip.clone()), ("response", res.clone()), ("cache", s("private"))]);
    assert_eq!(outcome(cache(&v, "private")), "fresh");
    // Other Vary values: forwarded; Chromium validates instead.
    let br = obj(vec![("headers", headers(&[("Accept-Encoding", "br")]))]);
    let v = check(vec![("request", gzip.clone()), ("next_request", br), ("response", res.clone()), ("cache", s("private"))]);
    let c = cache(&v, "private");
    assert_eq!(outcome(c), "forward");
    assert_eq!(rules(arr_of(c, "chromium")), ["chromium/vary-validates"]);
    // A next request with only a method keeps the first request's headers.
    let head = obj(vec![("method", s("HEAD"))]);
    let v = check(vec![("request", gzip.clone()), ("next_request", head), ("response", res.clone()), ("cache", s("private"))]);
    assert_eq!((str_of(reuse(cache(&v, "private")), "method"), outcome(cache(&v, "private"))), ("HEAD", "fresh"));
    // A request max-age=0 revalidates once the response is older than 0 s
    // (at exactly 0 s it still accepts it); POST writes through.
    let zero = obj(vec![("headers", headers(&[("Accept-Encoding", "gzip"), ("Cache-Control", "max-age=0")]))]);
    let v = check(vec![
        ("request", gzip.clone()),
        ("next_request", zero),
        ("response", res.clone()),
        ("cache", s("private")),
        ("response_age_seconds", n(1)),
    ]);
    assert_eq!(outcome(cache(&v, "private")), "validate");
    assert_eq!(timeline(cache(&v, "private")), vec![(0, "fresh"), (1, "validate")]);
    let post = obj(vec![("method", s("POST"))]);
    let v = check(vec![("request", gzip), ("next_request", post), ("response", res), ("cache", s("shared"))]);
    assert_eq!(outcome(cache(&v, "shared")), "write-through");
    assert_eq!(str_of(get(&v, "exchange").unwrap(), "repeat_method"), "POST");
}

#[test]
fn a_304_updates_the_stored_response() {
    let v = check(vec![
        ("response", response(&[("Date", DATE), ("Cache-Control", "max-age=60"), ("ETag", "\"a\"")])),
        ("cache", s("private")),
        ("response_age_seconds", n(90)),
        ("validation_response", s("HTTP/1.1 304 Not Modified\nETag: \"a\"\nCache-Control: max-age=600")),
    ]);
    let r = get(cache(&v, "private"), "revalidated").unwrap();
    assert!(bool_of(r, "selected") && !bool_of(r, "modified"));
    assert_eq!((number(r, "lifetime_seconds"), bool_of(r, "fresh")), (600.0, true));
    let text = summary(vec![
        ("response", response(&[("Date", DATE), ("Cache-Control", "max-age=60"), ("ETag", "\"a\"")])),
        ("cache", s("private")),
        ("validation_response", obj(vec![("headers", headers(&[("ETag", "\"b\"")]))])),
    ]);
    assert!(text.contains("the 304 does not match the stored response"), "{text}");
}

#[test]
fn library_and_browser_differences() {
    let v = check(vec![("response", response(&[("Date", DATE), ("Cache-Control", "max-age=600, must-revalidate"), ("ETag", "\"v\"")]))]);
    let h = get(cache(&v, "private"), "http_cache_semantics").unwrap();
    assert_eq!(str_of(h, "outcome"), "validate");
    assert_eq!(arr_of(h, "quirks").iter().map(|q| str_of(q, "id")).collect::<Vec<_>>(), ["must-revalidate-while-fresh"]);
    let res = response(&[("Date", DATE), ("Cache-Control", "max-age=600"), ("Pragma", "no-cache")]);
    let v = check(vec![("response", res.clone())]);
    assert!(arr_of(cache(&v, "shared"), "chromium").is_empty(), "Chromium notes are for the private cache");
    assert_eq!(rules(arr_of(cache(&v, "private"), "chromium")), ["chromium/pragma-response"]);
    let text = summary(vec![("response", res)]);
    assert!(text.contains("Chromium 158 treats the response's Pragma: no-cache as Cache-Control: no-cache"), "{text}");
}

// ---------------------------------------------------------------------------
// arguments
// ---------------------------------------------------------------------------

#[test]
fn pasted_curl_output() {
    // curl -sIL through a redirect: the last head counts.
    let text = "HTTP/2 301\r\nlocation: /app.js\r\ncache-control: max-age=3600\r\n\r\nHTTP/2 200\r\ndate: Thu, 01 Jan 2026 00:00:00 GMT\r\ncache-control: max-age=60\r\n\r\n";
    let r = call("http_cache_check", obj(vec![("response", s(text)), ("cache", s("private"))]));
    let v = r.structured.unwrap();
    assert_eq!(num_of(get(&v, "exchange").unwrap(), "status"), 200);
    assert_eq!(number(cache(&v, "private"), "lifetime_seconds"), 60.0);
    assert!(r.summary.contains("holds 2 responses"), "{}", r.summary);
    // curl -v: the request from its > lines, the response from its < lines.
    let verbose = "* Connected\n> GET /a HTTP/2\n> accept-encoding: gzip\n>\n< HTTP/2 404\n< cache-control: max-age=30\n<\n";
    let v = check(vec![
        ("request", obj(vec![("headers", s(verbose))])),
        ("response", s(verbose)),
        ("cache", s("private")),
    ]);
    let ex = get(&v, "exchange").unwrap();
    assert_eq!((str_of(ex, "method"), num_of(ex, "status")), ("GET", 404));
    // A status argument and a status line must agree.
    let e = err("http_cache_check", obj(vec![("response", obj(vec![("status", n(200)), ("headers", s("HTTP/1.1 404 Not Found\n"))]))]));
    assert!(e.contains("the status line says 404"), "{e}");
}

#[test]
fn methods_and_header_names() {
    let r = call(
        "http_cache_check",
        obj(vec![("request", obj(vec![("method", s("get"))])), ("response", response(&[("Cache-Control", "max-age=1")]))]),
    );
    assert!(!r.is_error);
    assert_eq!(str_of(get(r.structured.as_ref().unwrap(), "exchange").unwrap(), "method"), "GET");
    assert!(r.summary.contains("request.method \"get\" read as GET"), "{}", r.summary);
    let e = err("http_cache_check", obj(vec![("response", response(&[("Cache Control", "max-age=1")]))]));
    assert!(e.contains("is not a header name"), "{e}");
    let e = err("http_cache_check", obj(vec![("response", s("Cache-Control max-age=1"))]));
    assert!(e.contains("not a `Name: value` line"), "{e}");
    let e = err("http_cache_check", obj(vec![("request", obj(vec![]))]));
    assert!(e.contains("response"), "{e}");
}

#[test]
fn receipt_times() {
    let res = response(&[("Date", DATE), ("Cache-Control", "max-age=600")]);
    // Received when the Date says (a response just fetched).
    let v = check(vec![("response", res.clone())]);
    let ex = get(&v, "exchange").unwrap();
    assert_eq!((str_of(ex, "received_at"), str_of(ex, "received_from")), ("2026-01-01T00:00:00Z", "date-header"));
    // Received later than its Date: the apparent age counts.
    for at in [s("2026-01-01T09:10:00+09:00"), s("Thu, 01 Jan 2026 00:10:00 GMT"), n(1_767_226_200)] {
        let v = check(vec![("response", res.clone()), ("received_at", at), ("cache", s("private"))]);
        let c = cache(&v, "private");
        assert_eq!(number(get(c, "age").unwrap(), "apparent_age"), 600.0);
        assert!(!bool_of(c, "fresh"));
        assert_eq!(str_of(get(&v, "exchange").unwrap(), "received_from"), "argument");
    }
    let e = err("http_cache_check", obj(vec![("response", res), ("received_at", s("yesterday"))]));
    assert!(e.contains("received_at \"yesterday\""), "{e}");
    // No Date: the clock dates it, and says so when it matters.
    let r = call("http_cache_check", obj(vec![("response", response(&[("Expires", DATE)]))]));
    assert_eq!(str_of(get(r.structured.as_ref().unwrap(), "exchange").unwrap(), "received_from"), "clock");
    assert!(r.summary.contains("has no valid Date"), "{}", r.summary);
}

#[test]
fn summary_names_the_decision() {
    let text = summary(vec![
        ("response", s("HTTP/2 200\ndate: Thu, 01 Jan 2026 00:00:00 GMT\ncache-control: public, max-age=300, s-maxage=3600, must-revalidate\netag: \"v7\"")),
        ("response_age_seconds", n(600)),
    ]);
    assert!(text.starts_with("Shared cache (CDN, proxy): stores it (storable because of public [RFC 9111 §3]); lifetime 3600 s: s-maxage=3600"), "{text}");
    assert!(text.contains("Private cache (browser): stores it"), "{text}");
    assert!(text.contains("a repeat at +600 s is revalidated with the origin before use, sending If-None-Match: \"v7\" because must-revalidate forbids serving it stale [RFC 9111 §4.2.4]"), "{text}");
    assert!(text.contains("(served from the cache until +300 s, then revalidated)"), "{text}");
    assert!(text.contains("http-cache-semantics 4.3.0 (got, cacheable-request, npm) differs: in the shared cache repeat request: validate (must-revalidate-while-fresh)"), "{text}");
}
