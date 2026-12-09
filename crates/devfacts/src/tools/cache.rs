//! HTTP caching: what a shared cache (CDN, reverse proxy) and a private cache
//! (the browser) do with a response, decided from the headers alone.
//!
//! - `http_cache_check`: whether each cache may store the response and the
//!   rule that decided, its freshness lifetime and where it came from, its age,
//!   what a repeat request gets after a given time (served from the cache,
//!   served stale, revalidated with which `If-None-Match` /
//!   `If-Modified-Since`, forwarded) and how that changes as the response
//!   ages, what a 304 does to the stored response, header findings, and where
//!   npm `http-cache-semantics` 4.3.0 and Chromium 158 decide differently.
//!
//! Engine: `httpcache` (RFC 9111, with an exact model of http-cache-semantics
//! 4.3.0 checked against the library on 6,036 recorded scenarios, and 59
//! cases replayed in Chromium 158's HTTP cache).

use crate::val::{arr, b, get, get_str, get_usize, null, obj, opt_s, s};
use httpcache::cc::{self, Directives};
use httpcache::{
    CacheKind, EPOCH, Model, Outcome, Profile, Quirk, Request, Response, Scenario, Source, Step, Verdict, date,
    evaluate, evaluate_core,
};
use mcpserve::{Json, Tool, ToolResult};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![http_cache_check()]
}

/// The library the `http_cache_semantics` answers model, as the engine's
/// oracle record names it (`tests/http_cache_oracle.rs` checks the record).
pub const LIBRARY: &str = "http-cache-semantics 4.3.0";
/// The browser whose departures the `chromium` notes describe.
pub const BROWSER: &str = "Chromium 158";
/// Most header lines in one header argument.
pub const MAX_HEADERS: usize = 200;
/// Longest header text in one argument.
pub const MAX_HEADER_TEXT: usize = 65_536;
/// Largest number of seconds an argument may give (about 3,000 years).
pub const MAX_SECONDS: usize = 100_000_000_000;

fn headers_schema(what: &str) -> String {
    format!(
        r#"{{"description":"{what} As an object {{\"Name\": \"value\"}}, as [[\"Name\", \"value\"], ...] pairs (to repeat a name), or as text: `Name: value` lines as curl -sI, curl -v or DevTools print them, a status line first if you have one.","anyOf":[{{"type":"object"}},{{"type":"array","maxItems":{MAX_HEADERS},"items":{{"type":"array","items":{{"type":"string"}},"minItems":2,"maxItems":2}}}},{{"type":"string","maxLength":{MAX_HEADER_TEXT}}}]}}"#
    )
}

fn response_schema(what: &str, default: u16) -> String {
    let headers = headers_schema("Its headers.");
    format!(
        r#"{{"description":"{what} An object with status and headers, or the whole head as text (curl -sI output; with several heads, as curl -sIL prints a redirect chain, the last one).","anyOf":[{{"type":"object","properties":{{"status":{{"type":"integer","minimum":100,"maximum":999,"description":"Default {default}, or the status line of the header text."}},"headers":{headers}}},"additionalProperties":false}},{{"type":"string","maxLength":{MAX_HEADER_TEXT}}}]}}"#
    )
}

fn request_schema(what: &str, default_method: &str) -> String {
    let headers = headers_schema("Its headers (a `GET /path HTTP/1.1` line in the text sets the method).");
    format!(
        r#"{{"type":"object","description":"{what}","properties":{{"method":{{"type":"string","minLength":1,"maxLength":32,"description":"Default {default_method}."}},"url":{{"type":["string","null"],"description":"The URL (informational: the cache key is the URL; give the same request twice to ask about reuse)."}},"headers":{headers}}},"additionalProperties":false}}"#
    )
}

fn http_cache_check() -> Tool {
    let request = request_schema(
        "The request that fetched the response: method and the headers that matter to caches (Authorization, Cookie, Accept-Encoding and the other Vary fields, Cache-Control, Pragma). Default: GET with no headers.",
        "GET",
    );
    let next = request_schema(
        "The later request that might be answered from the cache, response_age_seconds after the response arrived. Default: the same request again. Give it to ask about a different method, a request Cache-Control (no-cache, max-age=0, max-stale, min-fresh, only-if-cached) or other Vary values.",
        "the method of request",
    );
    let response = response_schema("The response the cache received: status and headers (Cache-Control, Expires, Date, Age, Last-Modified, ETag, Vary, Set-Cookie, Pragma).", 200);
    let validation = response_schema(
        "Optional: the origin's answer to the revalidation sent at the time of the repeat request, to see how the stored response is updated (a 304 that matches it, or a full response that replaces it).",
        304,
    );
    let input = format!(
        r#"{{"type":"object","properties":{{
"request":{request},
"response":{response},
"cache":{{"type":"string","enum":["shared","private","both"],"description":"shared: a CDN or reverse proxy (s-maxage applies, private and Authorization keep responses out); private: the browser's cache; both (default)."}},
"response_age_seconds":{{"type":"integer","minimum":0,"maximum":{MAX_SECONDS},"description":"Seconds between the cache receiving the response and the repeat request (default 0). Not the Age header: an Age added by a CDN goes in the response headers."}},
"next_request":{next},
"received_at":{{"anyOf":[{{"type":"string","minLength":1,"maxLength":64}},{{"type":"integer","minimum":0,"maximum":{MAX_SECONDS}}}],"description":"When the cache received the response: RFC 3339 (2026-03-01T12:00:00Z), an HTTP-date, or Unix seconds. Default: the response's Date (a response just fetched), else the current time."}},
"response_delay_seconds":{{"type":"integer","minimum":0,"maximum":{MAX_SECONDS},"description":"Seconds between sending the request and receiving the response (default 0); RFC 9111 §4.2.3 adds it to an Age header."}},
"validation_response":{validation}
}},"required":["response"],"additionalProperties":false}}"#
    );
    let step = r#"{"type":"object","properties":{"rule":{"type":"string"},"clause":{"type":"string"},"text":{"type":"string"}},"required":["rule","clause","text"],"additionalProperties":false}"#;
    let steps = format!(r#"{{"type":"array","items":{step}}}"#);
    let outcomes = r#"["fresh","stale","stale-while-revalidate","validate","forward","write-through","gateway-timeout"]"#;
    let sources = r#"["s-maxage","max-age","expires","heuristic","none","forced"]"#;
    let reuse = format!(
        r#"{{"type":["object","null"],"description":"The repeat request (null when the response is not stored): fresh and stale (max-stale) are served from the cache, stale-while-revalidate is served and revalidated in the background, validate sends a conditional request with if_none_match / if_modified_since (both null: the origin must send the full response), forward goes to the origin as if nothing were stored, write-through is an unsafe method, gateway-timeout is only-if-cached.","properties":{{"at_seconds":{{"type":"integer"}},"method":{{"type":"string"}},"outcome":{{"type":"string","enum":{outcomes}}},"served_from_cache":{{"type":"boolean"}},"if_none_match":{{"type":["string","null"]}},"if_modified_since":{{"type":["string","null"]}},"steps":{steps}}},"required":["at_seconds","method","outcome","served_from_cache","if_none_match","if_modified_since","steps"],"additionalProperties":false}}"#
    );
    let timeline = format!(
        r#"{{"type":"array","description":"What the repeat request gets as the stored response ages: each entry holds from from_seconds after receipt until the next entry (whole seconds). Empty when the response is not stored.","items":{{"type":"object","properties":{{"from_seconds":{{"type":"integer"}},"outcome":{{"type":"string","enum":{outcomes}}}}},"required":["from_seconds","outcome"],"additionalProperties":false}}}}"#
    );
    let revalidated = format!(
        r#"{{"type":["object","null"],"description":"With validation_response: whether the 304 selects the stored response (selected) or a full response replaces it (modified), the steps, the updated headers, and the updated response's storability, lifetime, age and freshness.","properties":{{"selected":{{"type":"boolean"}},"modified":{{"type":"boolean"}},"steps":{steps},"headers":{{"type":["array","null"],"items":{{"type":"array","items":{{"type":"string"}}}}}},"storable":{{"type":["boolean","null"]}},"lifetime_seconds":{{"type":["number","null"]}},"lifetime_source":{{"type":["string","null"]}},"current_age":{{"type":["number","null"]}},"fresh":{{"type":["boolean","null"]}}}},"required":["selected","modified","steps","headers","storable","lifetime_seconds","lifetime_source","current_age","fresh"],"additionalProperties":false}}"#
    );
    let hcs = format!(
        r#"{{"type":"object","description":"What npm http-cache-semantics 4.3.0 (behind got, cacheable-request and npm's make-fetch-happen) decides for the same exchange: storable(), maxAge(), age(), timeToLive(), evaluateRequest() with its validators, revalidatedPolicy(); differs lists where it departs from RFC 9111 here, quirks the library behaviours that cause it.","properties":{{"storable":{{"type":"boolean"}},"lifetime_seconds":{{"type":"number"}},"current_age":{{"type":"number"}},"fresh":{{"type":"boolean"}},"ttl_seconds":{{"type":"number"}},"outcome":{{"type":["string","null"],"enum":[{o},null]}},"if_none_match":{{"type":["string","null"]}},"if_modified_since":{{"type":["string","null"]}},"revalidated":{{"type":["object","null"],"properties":{{"selected":{{"type":"boolean"}},"modified":{{"type":"boolean"}},"storable":{{"type":["boolean","null"]}},"lifetime_seconds":{{"type":["number","null"]}},"current_age":{{"type":["number","null"]}},"fresh":{{"type":["boolean","null"]}},"ttl_seconds":{{"type":["number","null"]}}}},"required":["selected","modified","storable","lifetime_seconds","current_age","fresh","ttl_seconds"],"additionalProperties":false}},"differs":{{"type":"array","items":{{"type":"string"}}}},"quirks":{{"type":"array","items":{{"type":"object","properties":{{"id":{{"type":"string"}},"clause":{{"type":"string"}}}},"required":["id","clause"],"additionalProperties":false}}}}}},"required":["storable","lifetime_seconds","current_age","fresh","ttl_seconds","outcome","if_none_match","if_modified_since","revalidated","differs","quirks"],"additionalProperties":false}}"#,
        o = &outcomes[1..outcomes.len() - 1]
    );
    let cache_entry = format!(
        r#"{{"type":"object","properties":{{
"cache":{{"type":"string","enum":["shared","private"]}},
"storable":{{"type":"boolean"}},
"store":{steps},
"withheld":{{"type":"array","items":{{"type":"string"}},"description":"Fields the cache leaves out: no-cache=\"...\" fields are not sent without revalidation; in a shared cache, private=\"...\" fields are not stored."}},
"lifetime_seconds":{{"type":"number","description":"Freshness lifetime (RFC 9111 §4.2.1)."}},
"lifetime_source":{{"type":"string","enum":{sources}}},
"freshness":{steps},
"age":{{"type":"object","description":"RFC 9111 §4.2.3 at the repeat request, in seconds.","properties":{{"age_value":{{"type":"number"}},"apparent_age":{{"type":"number"}},"corrected_age_value":{{"type":"number"}},"corrected_initial_age":{{"type":"number"}},"resident_time":{{"type":"number"}},"current_age":{{"type":"number"}}}},"required":["age_value","apparent_age","corrected_age_value","corrected_initial_age","resident_time","current_age"],"additionalProperties":false}},
"fresh":{{"type":"boolean"}},
"remaining_seconds":{{"type":"number","description":"lifetime_seconds - current_age: fresh for this long more, or stale by minus it."}},
"ttl_seconds":{{"type":"number","description":"How long the cache may still answer without the origin, stale-while-revalidate and stale-if-error included."}},
"reuse":{reuse},
"timeline":{timeline},
"revalidated":{revalidated},
"http_cache_semantics":{hcs},
"chromium":{{"type":"array","description":"Private cache only: where Chromium 158's HTTP cache decides differently for this exchange, from the departures recorded in Chromium itself.","items":{{"type":"object","properties":{{"rule":{{"type":"string"}},"text":{{"type":"string"}}}},"required":["rule","text"],"additionalProperties":false}}}}
}},"required":["cache","storable","store","withheld","lifetime_seconds","lifetime_source","freshness","age","fresh","remaining_seconds","ttl_seconds","reuse","timeline","revalidated","http_cache_semantics","chromium"],"additionalProperties":false}}"#
    );
    let output = format!(
        r#"{{"type":"object","properties":{{
"exchange":{{"type":"object","description":"The exchange as the tool read it.","properties":{{"method":{{"type":"string"}},"status":{{"type":"integer"}},"received_at":{{"type":"string","description":"RFC 3339, UTC."}},"received_from":{{"type":"string","enum":["argument","date-header","clock"]}},"repeat_at_seconds":{{"type":"integer"}},"repeat_method":{{"type":"string"}},"response_headers":{{"type":"array","items":{{"type":"array","items":{{"type":"string"}}}}}}}},"required":["method","status","received_at","received_from","repeat_at_seconds","repeat_method","response_headers"],"additionalProperties":false}},
"caches":{{"type":"array","items":{cache_entry}}},
"findings":{{"type":"array","description":"Advice about the response headers (misspelt or contradictory directives, Set-Cookie or Authorization in a shared cache, heuristic freshness, invalid dates), each tied to the clause that makes it a mistake.","items":{{"type":"object","properties":{{"rule":{{"type":"string"}},"severity":{{"type":"string","enum":["low","medium","high"]}},"message":{{"type":"string"}}}},"required":["rule","severity","message"],"additionalProperties":false}}}},
"notes":{{"type":"array","items":{{"type":"string"}}}}
}},"required":["exchange","caches","findings","notes"],"additionalProperties":false}}"#
    );
    Tool::new(
        "http_cache_check",
        "Is this response cached, for how long, and when is it revalidated",
        "Decides what an HTTP cache does with a response from the request and response headers alone, rule by rule as RFC 9111 defines it, for a shared cache (CDN, reverse proxy) and a private cache (the browser): whether it may be stored and why not, its freshness lifetime (s-maxage > max-age > Expires - Date > 10% of Date - Last-Modified) and age (Date, Age, transit time), what a repeat request gets after N seconds and from when on it changes (served fresh, stale-while-revalidate, revalidated with which If-None-Match / If-Modified-Since, forwarded), and what a 304 does to the stored response. Each decision names its RFC clause; findings flag misspelt or contradictory directives, Set-Cookie or Authorization in a shared cache and heuristic freshness. It also says where npm http-cache-semantics 4.3.0 (got, cacheable-request, npm) and Chromium 158 decide differently. Call it to design or review Cache-Control, Expires, ETag and Vary headers, for \"users still get the old file after a deploy\", \"a logged-in page was cached\", \"no-cache still caches\", or before trusting a CDN to cache an API, instead of reasoning it out: no-cache stores, a response without Cache-Control is still cached from its Last-Modified, must-revalidate lets a shared cache store an Authorization response, and an Age header from a CDN makes a max-age=60 response stale on arrival. Paste curl -sI output as the response; nothing is fetched.",
        &input,
        cache_handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---------------------------------------------------------------------------
// arguments
// ---------------------------------------------------------------------------

type Headers = Vec<(String, String)>;

/// A head read from an argument: the status (status line), the method
/// (request line) and the fields.
#[derive(Debug, Default)]
struct Head {
    status: Option<u16>,
    method: Option<String>,
    headers: Headers,
}

fn tchar(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c)
}

fn token(t: &str) -> bool {
    !t.is_empty() && t.bytes().all(tchar)
}

/// `HTTP/1.1 304 Not Modified`, `HTTP/2 200` -> the status.
fn status_line(line: &str) -> Option<u16> {
    let rest = line.strip_prefix("HTTP/")?.split_once(' ')?.1.trim_start();
    let code = rest.get(..3)?;
    if code.bytes().all(|c| c.is_ascii_digit()) && rest.get(3..4).is_none_or(|c| c == " ") {
        code.parse().ok().filter(|c| (100..=999).contains(c))
    } else {
        None
    }
}

/// `GET /path HTTP/1.1` -> the method.
fn request_line(line: &str) -> Option<&str> {
    let mut parts = line.split(' ');
    let (Some(m), Some(_), Some(v), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    (token(m) && v.starts_with("HTTP/")).then_some(m)
}

fn shorten(line: &str) -> String {
    if line.chars().count() > 60 { format!("{}…", line.chars().take(60).collect::<String>()) } else { line.to_string() }
}

/// Header text: `Name: value` lines with an optional status or request line
/// first. Interim 1xx heads are skipped; when the text holds several heads
/// (`curl -sIL` through redirects), the last one is used. A blank line after
/// the last head ends it (the body follows). `curl -v` output is read from
/// its `< ` lines (response) or `> ` lines (request).
fn parse_head_text(text: &str, what: &str, response: bool, notes: &mut Vec<String>) -> Result<Head, String> {
    let verbose_prefix = if response { "< " } else { "> " };
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let verbose = lines.iter().any(|l| l.starts_with(verbose_prefix) || *l == verbose_prefix.trim_end());
    let mut head = Head::default();
    let mut started = false;
    let mut ended = false;
    let mut finals: Vec<u16> = Vec::new();
    let mut pseudo = Vec::new();
    for (i, raw) in lines.iter().enumerate() {
        let line = if verbose {
            match raw.strip_prefix(verbose_prefix) {
                Some(l) => l,
                None if *raw == verbose_prefix.trim_end() => "",
                None => continue,
            }
        } else {
            raw
        };
        if line.trim().is_empty() {
            if started {
                ended = true;
            }
            continue;
        }
        if let Some(code) = status_line(line) {
            if !response {
                return Err(format!("{what}: line {}: a status line in a request", i + 1));
            }
            // A new head: an interim one before the final, or the next
            // response of a redirect chain.
            if let Some(prev) = head.status.filter(|c| *c >= 200) {
                finals.push(prev);
            }
            head = Head { status: Some(code), ..Head::default() };
            started = code >= 200;
            ended = false;
            continue;
        }
        if ended {
            break; // the body
        }
        if let Some(m) = request_line(line) {
            if response {
                return Err(format!("{what}: line {}: a request line in a response", i + 1));
            }
            head.method = Some(m.to_string());
            started = true;
            continue;
        }
        if line.starts_with([' ', '\t']) {
            return Err(format!("{what}: line {}: a folded continuation line; put each header on one line", i + 1));
        }
        if let Some(rest) = line.strip_prefix(':') {
            // HTTP/2 pseudo-headers as some viewers show them.
            let name = rest.split(':').next().unwrap_or("");
            let value = rest.split_once(':').map_or("", |(_, v)| v.trim());
            match (name, response) {
                ("status", true) => {
                    let code: u16 = value
                        .get(..3)
                        .and_then(|c| c.parse().ok())
                        .filter(|c| (100..=999).contains(c))
                        .ok_or_else(|| format!("{what}: line {}: :status {value:?} is not a status", i + 1))?;
                    if let Some(prev) = head.status.filter(|c| *c >= 200) {
                        finals.push(prev);
                    }
                    head = Head { status: Some(code), ..Head::default() };
                    started = code >= 200;
                    continue;
                }
                ("method", false) => head.method = Some(value.to_string()),
                _ => pseudo.push(format!(":{name}")),
            }
            started = true;
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(format!("{what}: line {}: not a `Name: value` line: {:?}", i + 1, shorten(line)));
        };
        let name = name.trim_end();
        if !token(name) {
            return Err(format!("{what}: line {}: not a `Name: value` line: {:?}", i + 1, shorten(line)));
        }
        if head.headers.len() == MAX_HEADERS {
            return Err(format!("{what}: more than {MAX_HEADERS} header lines"));
        }
        head.headers.push((name.to_string(), value.trim_matches([' ', '\t']).to_string()));
        started = true;
    }
    if head.status.is_some_and(|c| c < 200) {
        return Err(format!("{what}: only an interim {} response; give the final one", head.status.unwrap_or(0)));
    }
    if !finals.is_empty() {
        let chain: Vec<String> = finals.iter().map(|c| c.to_string()).collect();
        notes.push(format!(
            "{what} holds {} responses (a redirect chain, as curl -L prints it): the last one{} was used, after {}",
            finals.len() + 1,
            head.status.map_or(String::new(), |c| format!(" ({c})")),
            chain.join(", ")
        ));
    }
    if !pseudo.is_empty() {
        notes.push(format!("{what}: skipped the HTTP/2 pseudo-headers {}", pseudo.join(", ")));
    }
    Ok(head)
}

/// A header argument: object, `[name, value]` pairs or text.
fn header_arg(v: Option<&Json>, what: &str, response: bool, notes: &mut Vec<String>) -> Result<Head, String> {
    let check = |name: &str| -> Result<(), String> {
        if token(name) { Ok(()) } else { Err(format!("{what}: {name:?} is not a header name")) }
    };
    match v {
        None | Some(Json::Null) => Ok(Head::default()),
        Some(Json::Object(pairs)) => {
            if pairs.len() > MAX_HEADERS {
                return Err(format!("{what}: more than {MAX_HEADERS} headers"));
            }
            let mut head = Head::default();
            for (k, x) in pairs {
                check(k)?;
                match x {
                    Json::String(val) => head.headers.push((k.clone(), val.clone())),
                    _ => return Err(format!("{what}: the value of {k:?} is not a string")),
                }
            }
            Ok(head)
        }
        Some(Json::Array(items)) => {
            let mut head = Head::default();
            for item in items {
                match item {
                    Json::Array(p) => match p.as_slice() {
                        [Json::String(k), Json::String(val)] => {
                            check(k)?;
                            head.headers.push((k.clone(), val.clone()));
                        }
                        _ => return Err(format!("{what}: each pair is [name, value]")),
                    },
                    _ => return Err(format!("{what}: each pair is [name, value]")),
                }
            }
            Ok(head)
        }
        Some(Json::String(text)) => parse_head_text(text, what, response, notes),
        Some(_) => Err(format!("{what}: an object, [name, value] pairs or `Name: value` text")),
    }
}

/// Methods fetch() and HTTP clients send upper-cased.
const METHODS: [&str; 9] = ["GET", "HEAD", "POST", "PUT", "DELETE", "OPTIONS", "PATCH", "TRACE", "CONNECT"];

fn method_arg(m: &str, what: &str, notes: &mut Vec<String>) -> Result<String, String> {
    if !token(m) {
        return Err(format!("{what}: {m:?} is not a method"));
    }
    match METHODS.iter().find(|x| x.eq_ignore_ascii_case(m)) {
        Some(up) if *up != m => {
            notes.push(format!("{what} {m:?} read as {up}"));
            Ok(up.to_string())
        }
        _ => Ok(m.to_string()),
    }
}

/// A request argument: method, URL, headers.
fn request_arg(v: Option<&Json>, what: &str, default_method: &str, notes: &mut Vec<String>) -> Result<(Request, bool), String> {
    let Some(v @ Json::Object(_)) = v else {
        return Ok((Request { method: default_method.to_string(), url: None, headers: Vec::new() }, false));
    };
    let given_headers = get(v, "headers").is_some_and(|h| *h != Json::Null);
    let head = header_arg(get(v, "headers"), &format!("{what}.headers"), false, notes)?;
    let method = match (get_str(v, "method"), head.method.as_deref()) {
        (Some(a), Some(t)) if !a.eq_ignore_ascii_case(t) => {
            return Err(format!("{what}: the request line says {t} and method says {a}"));
        }
        (Some(a), _) => method_arg(a, &format!("{what}.method"), notes)?,
        (None, Some(t)) => method_arg(t, &format!("{what}.method"), notes)?,
        (None, None) => default_method.to_string(),
    };
    Ok((Request { method, url: get_str(v, "url").map(String::from), headers: head.headers }, given_headers))
}

/// A response argument: an object with status and headers, or head text.
fn response_arg(v: Option<&Json>, what: &str, default: u16, notes: &mut Vec<String>) -> Result<Option<Response>, String> {
    let (status, head) = match v {
        None | Some(Json::Null) => return Ok(None),
        Some(text @ Json::String(_)) => (None, header_arg(Some(text), what, true, notes)?),
        Some(o) => (get_usize(o, "status"), header_arg(get(o, "headers"), &format!("{what}.headers"), true, notes)?),
    };
    let status = match (status, head.status) {
        (Some(a), Some(t)) if a != t as usize => {
            return Err(format!("{what}: the status line says {t} and status says {a}"));
        }
        (Some(a), _) => a as u16,
        (None, Some(t)) => t,
        (None, None) => default,
    };
    Ok(Some(Response { status, headers: head.headers }))
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// RFC 3339 `2026-03-01T12:00:00Z` / `...+09:00` / fractional seconds
/// (dropped) -> Unix seconds.
fn parse_rfc3339(t: &str) -> Option<i64> {
    let b = t.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':'
    {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let x = t.get(r)?;
        x.bytes().all(|c| c.is_ascii_digit()).then(|| x.parse().ok())?
    };
    let (y, mo, d, h, mi, se) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return None;
        }
    }
    let offset = match &t[i..] {
        "Z" | "z" => 0,
        z if z.len() == 6 && matches!(z.as_bytes()[0], b'+' | b'-') && z.as_bytes()[3] == b':' => {
            let (oh, om) = (num(i + 1..i + 3)?, num(i + 4..i + 6)?);
            if oh > 23 || om > 59 {
                return None;
            }
            let o = oh * 3600 + om * 60;
            if z.starts_with('-') { -o } else { o }
        }
        _ => return None,
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dim = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=12).contains(&mo) || d < 1 || d > dim[mo as usize - 1] || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se.min(59) - offset)
}

fn rfc3339(t: i64) -> String {
    let (y, m, d) = date::civil(t.div_euclid(86_400));
    let s = t.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

fn clock() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(EPOCH, |d| d.as_secs() as i64)
}

fn header<'a>(h: &'a Headers, name: &str) -> Option<&'a str> {
    h.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

/// All lines of a field joined as a list (RFC 9110 §5.3).
fn joined(h: &Headers, name: &str) -> Option<String> {
    let parts: Vec<&str> = h.iter().filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

struct Parsed {
    scenario: Scenario,
    kinds: Vec<CacheKind>,
    received_from: &'static str,
    notes: Vec<String>,
}

fn parse_args(args: &Json) -> Result<Parsed, String> {
    let mut notes = Vec::new();
    let (request, _) = request_arg(get(args, "request"), "request", "GET", &mut notes)?;
    let response = response_arg(get(args, "response"), "response", 200, &mut notes)?
        .ok_or("response: give the response's status and headers (curl -sI prints them)")?;
    if response.headers.is_empty() {
        notes.push(String::from("the response has no headers: give its Cache-Control, Expires, Date, Last-Modified, ETag and Vary as the server sends them (curl -sI URL)"));
    }
    let kinds = match get_str(args, "cache").unwrap_or("both") {
        "shared" => vec![CacheKind::Shared],
        "private" => vec![CacheKind::Private],
        _ => vec![CacheKind::Shared, CacheKind::Private],
    };
    let after = get_usize(args, "response_age_seconds").unwrap_or(0) as i64;
    let delay = get_usize(args, "response_delay_seconds").unwrap_or(0) as i64;
    let date_header = header(&response.headers, "date").and_then(|d| date::parse(d, clock()));
    let (response_time, received_from) = match get(args, "received_at") {
        Some(Json::Number(x)) => (*x as i64, "argument"),
        Some(Json::String(t)) => {
            let t = t.trim();
            let at = parse_rfc3339(t).or_else(|| date::parse(t, clock())).ok_or_else(|| {
                format!("received_at {t:?}: write RFC 3339 (2026-03-01T12:00:00Z), an HTTP-date (Sun, 01 Mar 2026 12:00:00 GMT) or Unix seconds")
            })?;
            (at, "argument")
        }
        _ => match date_header {
            Some(d) => (d, "date-header"),
            None => {
                let now = clock();
                if header(&response.headers, "expires").is_some() || header(&response.headers, "last-modified").is_some() {
                    notes.push(format!(
                        "the response has no valid Date, so the cache's clock dates it: received_at is now ({}); give received_at for another moment",
                        rfc3339(now)
                    ));
                }
                (now, "clock")
            }
        },
    };
    let (next, next_headers_given) = request_arg(get(args, "next_request"), "next_request", &request.method, &mut notes)?;
    let next = if next_headers_given { next } else { Request { headers: request.headers.clone(), ..next } };
    let validation = response_arg(get(args, "validation_response"), "validation_response", 304, &mut notes)?;
    let scenario = Scenario {
        cache: kinds[0],
        request,
        response,
        request_time: response_time - delay,
        response_time,
        now: response_time + after,
        next: Some(next),
        validation,
    };
    Ok(Parsed { scenario, kinds, received_from, notes })
}

// ---------------------------------------------------------------------------
// analysis
// ---------------------------------------------------------------------------

fn for_kind(sc: &Scenario, k: CacheKind) -> Scenario {
    Scenario { cache: k, ..sc.clone() }
}

fn at(sc: &Scenario, t: i64) -> Scenario {
    Scenario { now: sc.response_time + t, ..sc.clone() }
}

/// The repeat request's outcome as the stored response ages: every age at
/// which a rule can switch (the lifetime, request max-age and min-fresh,
/// max-stale, stale-while-revalidate) is a candidate; the outcome is
/// evaluated there and on both sides, and runs of the same outcome merge.
pub fn timeline(sc: &Scenario, v: &Verdict) -> Vec<(i64, Outcome)> {
    if !v.storable || sc.next.is_none() {
        return Vec::new();
    }
    let p = Profile::RFC9111;
    let init = v.age.corrected_initial_age;
    let lifetime = v.lifetime;
    let next = sc.next.as_ref().map(|n| n.headers.clone()).unwrap_or_default();
    let req_cc = Directives::parse(&joined(&next, "cache-control").unwrap_or_default());
    let res_cc = Directives::parse(&joined(&sc.response.headers, "cache-control").unwrap_or_default());
    let num = |d: &Directives, name: &str| d.arg(name).flatten().and_then(|a| cc::delta_seconds(Some(a)));
    let mut ages = vec![lifetime];
    if let Some(x) = num(&req_cc, "max-age") {
        ages.push(x);
    }
    if let Some(x) = num(&req_cc, "min-fresh") {
        ages.push(lifetime - x);
    }
    if let Some(x) = num(&req_cc, "max-stale") {
        ages.push(lifetime + x);
    }
    if let Some(x) = num(&res_cc, "stale-while-revalidate") {
        ages.push(lifetime + x);
    }
    let limit = MAX_SECONDS as i64;
    let mut ts = vec![0i64];
    for a in ages {
        let k = a - init;
        if k.is_finite() && k < limit as f64 {
            let f = k.floor() as i64;
            ts.extend((f - 1..=f + 2).filter(|t| (0..=limit).contains(t)));
        }
    }
    ts.sort_unstable();
    ts.dedup();
    let mut out: Vec<(i64, Outcome)> = Vec::new();
    for t in ts {
        let o = evaluate_core(&at(sc, t), p).reuse.map_or(Outcome::Forward, |r| r.outcome);
        if out.last().is_none_or(|(_, last)| *last != o) {
            out.push((t, o));
        }
    }
    out
}

/// Where the library's verdict differs from the RFC's, in words.
fn differences(v: &Verdict, h: &Verdict) -> Vec<String> {
    let mut d = Vec::new();
    if v.storable != h.storable {
        d.push(format!("{} it", if h.storable { "stores" } else { "does not store" }));
    }
    if h.storable && v.storable && v.lifetime != h.lifetime {
        d.push(format!("lifetime {} s", secs(h.lifetime)));
    }
    if h.storable && v.storable && v.age.current_age != h.age.current_age {
        d.push(format!("age {} s", secs(h.age.current_age)));
    }
    let o = |x: &Verdict| x.reuse.as_ref().map(|r| (r.outcome, r.if_none_match.clone(), r.if_modified_since.clone()));
    if let (Some(a), Some(b)) = (o(v), o(h)) {
        if a.0 != b.0 {
            d.push(format!("repeat request: {}", b.0.name()));
        } else if a != b {
            d.push(format!(
                "validators: If-None-Match {}, If-Modified-Since {}",
                b.1.as_deref().unwrap_or("none"),
                b.2.as_deref().unwrap_or("none")
            ));
        }
    }
    if let (Some(a), Some(b)) = (&v.revalidated, &h.revalidated) {
        let k = |r: &httpcache::Revalidated| {
            (r.selected, r.modified, r.verdict.as_ref().map(|u| (u.storable, u.lifetime, u.age.current_age)))
        };
        if k(a) != k(b) {
            match &b.verdict {
                Some(u) if b.selected || b.modified => {
                    d.push(format!("after the 304: lifetime {} s, age {} s", secs(u.lifetime), secs(u.age.current_age)))
                }
                _ => d.push(String::from("after the 304: the stored response is not updated")),
            }
        }
    }
    d
}

/// The library quirks whose removal alone changes the library's verdict.
fn blame(sc: &Scenario, h: &Verdict) -> Vec<Quirk> {
    let hp = Model::HttpCacheSemantics.profile();
    let key = |v: &Verdict| {
        (
            v.storable,
            v.lifetime,
            v.age.current_age,
            v.reuse.as_ref().map(|r| (r.outcome, r.if_none_match.clone(), r.if_modified_since.clone())),
            v.revalidated
                .as_ref()
                .map(|r| (r.selected, r.modified, r.verdict.as_ref().map(|u| (u.storable, u.lifetime, u.age.current_age)))),
        )
    };
    let base = key(h);
    hp.quirks().filter(|q| key(&evaluate_core(sc, hp.without(*q))) != base).collect()
}

/// A lenient reading of an `Expires` that is not an HTTP-date: an IMF date
/// with `+0000` / `-0000` / `UTC` instead of `GMT`, or ISO 8601 (Chromium
/// reads both).
fn lenient_expires(v: &str) -> Option<i64> {
    let v = v.trim();
    for suffix in [" +0000", " -0000", " UTC", " UT"] {
        if let Some(stem) = v.strip_suffix(suffix) {
            if let Some(t) = date::parse(&format!("{stem} GMT"), clock()) {
                return Some(t);
            }
        }
    }
    parse_rfc3339(v)
}

/// Chromium 158's departures from RFC 9111 recorded in its HTTP cache
/// (httpcache's tests/data/chromium-cases.jsonl), for a private cache.
pub fn chromium_notes(sc: &Scenario, v: &Verdict) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if sc.cache != CacheKind::Private || !v.storable {
        return out;
    }
    let h = &sc.response.headers;
    let raw_cc = joined(h, "cache-control").unwrap_or_default();
    let cc = Directives::parse(&raw_cc);
    let lower = raw_cc.to_ascii_lowercase();
    let quoted_max_age = lower.split(',').any(|d| {
        let d = d.trim();
        d.strip_prefix("max-age").is_some_and(|r| r.trim_start().strip_prefix('=').is_some_and(|r| r.trim_start().starts_with('"')))
    });
    if v.source == Source::MaxAge && quoted_max_age {
        out.push((
            "chromium/max-age-quoted",
            String::from("Chromium 158 does not read a quoted max-age=\"N\": the response gets no lifetime from it and is revalidated on reuse (RFC 9111 §5.2 asks recipients to accept the quoted form; senders must not use it)"),
        ));
    }
    if cc.get("max-age").is_some() && !quoted_max_age && cc::delta_seconds(cc.arg("max-age").flatten()).is_none() {
        out.push((
            "chromium/max-age-invalid",
            String::from("Chromium 158 ignores an invalid max-age and falls back to Expires or the Last-Modified heuristic, so it may serve the response fresh; RFC 9111 §4.2.1 encourages treating invalid freshness information as stale"),
        ));
    }
    if v.source == Source::Expires {
        if let Some(e) = header(h, "expires") {
            if date::parse(e, sc.response_time).is_none() {
                if let Some(t) = lenient_expires(e) {
                    out.push((
                        "chromium/expires-format",
                        format!(
                            "Chromium 158 reads Expires: {e} as {} although it is not an HTTP-date, and keeps the response fresh until then; RFC 9111 §5.3 treats an invalid Expires as already expired",
                            date::format(t)
                        ),
                    ));
                }
            }
        }
    }
    if v.source == Source::Heuristic && (sc.response.status == 404 || cc.has("must-revalidate")) {
        let what = if sc.response.status == 404 { "a 404" } else { "a response with must-revalidate" };
        out.push((
            "chromium/no-heuristic",
            format!(
                "Chromium 158 gives {what} no heuristic lifetime: it goes back to the server instead of reusing it for {} s (the heuristic is optional, RFC 9111 §4.2.2)",
                secs(v.lifetime)
            ),
        ));
    }
    if matches!(sc.response.status, 301 | 410) && v.source == Source::None && !cc.has("no-cache") {
        out.push((
            "chromium/bare-permanent",
            format!(
                "Chromium 158 serves a {} without any freshness information from its cache without asking the server (RFC 9111 §4.2.2 allows a heuristic lifetime for this status); send Cache-Control to control it",
                sc.response.status
            ),
        ));
    }
    if joined(h, "pragma").is_some_and(|p| p.to_ascii_lowercase().split(',').any(|x| x.trim() == "no-cache")) {
        out.push((
            "chromium/pragma-response",
            String::from("Chromium 158 treats the response's Pragma: no-cache as Cache-Control: no-cache and revalidates on every use, even next to max-age (RFC 9111 §5.4 gives it no meaning in a response)"),
        ));
    }
    if let Some(r) = &v.reuse {
        let has_validator = header(h, "etag").is_some() || header(h, "last-modified").is_some();
        if r.outcome == Outcome::Forward && has_validator && r.steps.iter().any(|x| x.rule == "vary-star" || x.rule == "vary-mismatch") {
            out.push((
                "chromium/vary-validates",
                String::from("Chromium 158 revalidates the stored response with its ETag or Last-Modified instead of forwarding the request (RFC 9111 §4.3.1 allows validating a response the cache cannot select)"),
            ));
        }
        if r.steps.iter().any(|x| x.rule == "request-no-cache") {
            out.push((
                "chromium/request-no-cache",
                String::from("for a request that carries Cache-Control: no-cache or Pragma: no-cache, Chromium 158 fetches the response in full without If-None-Match / If-Modified-Since instead of revalidating (request directives are advisory, RFC 9111 §5.2.1)"),
            ));
        }
        if r.steps.iter().any(|x| x.rule == "max-stale" || x.rule == "request-min-fresh") {
            out.push((
                "chromium/request-staleness",
                String::from("Chromium 158 ignores the request's max-stale and min-fresh and decides from the response's freshness alone (request directives are advisory, RFC 9111 §5.2.1)"),
            ));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// wording and results
// ---------------------------------------------------------------------------

fn secs(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 { format!("{}", x as i64) } else { format!("{x:.1}") }
}

/// A JSON number from seconds.
fn num(x: f64) -> Json {
    Json::Number(x)
}

fn int(x: i64) -> Json {
    Json::Number(x as f64)
}

fn step_json(x: &Step) -> Json {
    obj(vec![("rule", s(x.rule)), ("clause", s(x.clause)), ("text", s(x.text.clone()))])
}

fn steps_json(v: &[Step]) -> Json {
    arr(v.iter().map(step_json).collect())
}

fn pairs_json(h: &Headers) -> Json {
    arr(h.iter().map(|(k, x)| arr(vec![s(k.clone()), s(x.clone())])).collect())
}

fn kind_label(k: CacheKind) -> &'static str {
    match k {
        CacheKind::Shared => "Shared cache (CDN, proxy)",
        CacheKind::Private => "Private cache (browser)",
    }
}

fn outcome_phrase(o: Outcome) -> &'static str {
    match o {
        Outcome::Fresh => "served from the cache",
        Outcome::Stale => "served stale from the cache (the request's max-stale allows it)",
        Outcome::StaleWhileRevalidate => "served stale and revalidated in the background",
        Outcome::Validate => "revalidated with the origin before use",
        Outcome::Forward => "forwarded to the origin (the stored response cannot be used)",
        Outcome::WriteThrough => "written through to the origin (not a safe method)",
        Outcome::GatewayTimeout => "answered 504 (only-if-cached)",
    }
}

fn short_outcome(o: Outcome) -> &'static str {
    match o {
        Outcome::Fresh => "served from the cache",
        Outcome::Stale => "served stale",
        Outcome::StaleWhileRevalidate => "served stale while revalidating",
        Outcome::Validate => "revalidated",
        Outcome::Forward => "forwarded",
        Outcome::WriteThrough => "written through",
        Outcome::GatewayTimeout => "504",
    }
}

fn validators_phrase(r: &httpcache::Reuse) -> String {
    let mut v = Vec::new();
    if let Some(t) = &r.if_none_match {
        v.push(format!("If-None-Match: {t}"));
    }
    if let Some(t) = &r.if_modified_since {
        v.push(format!("If-Modified-Since: {t}"));
    }
    match (r.outcome, v.is_empty()) {
        (Outcome::Validate | Outcome::StaleWhileRevalidate, false) => format!(", sending {}", v.join(" and ")),
        (Outcome::Validate, true) => String::from(" (no ETag or Last-Modified: the origin must send the full response)"),
        _ => String::new(),
    }
}

/// `served from the cache until +600 s, then revalidated`.
fn timeline_phrase(tl: &[(i64, Outcome)]) -> String {
    match tl {
        [] => String::new(),
        [(_, o)] => format!("every repeat is {}", short_outcome(*o)),
        _ => {
            let mut parts = Vec::new();
            for w in tl.windows(2) {
                parts.push(format!("{} until +{} s", short_outcome(w[0].1), w[1].0));
            }
            parts.push(format!("then {}", short_outcome(tl[tl.len() - 1].1)));
            parts.join(", ")
        }
    }
}

fn cache_sentence(sc: &Scenario, v: &Verdict, tl: &[(i64, Outcome)]) -> String {
    let label = kind_label(v.cache);
    let first = |steps: &[Step]| steps.first().map(|x| format!("{} [{}]", x.text, x.clause)).unwrap_or_default();
    if !v.storable {
        return format!("{label}: does not store it: {}.", first(&v.store));
    }
    let mut out = format!(
        "{label}: stores it ({}); lifetime {} s: {}",
        first(&v.store),
        secs(v.lifetime),
        v.freshness.first().map(|x| x.text.clone()).unwrap_or_else(|| v.source.name().to_string())
    );
    if v.age.corrected_initial_age > 0.0 {
        out.push_str(&format!(", already {} s old on arrival", secs(v.age.corrected_initial_age)));
    }
    if let Some(r) = &v.reuse {
        let t = sc.now - sc.response_time;
        let why = match r.outcome {
            Outcome::Fresh => String::new(),
            _ => r.steps.last().map(|x| format!(" because {} [{}]", x.text, x.clause)).unwrap_or_default(),
        };
        out.push_str(&format!("; a repeat at +{t} s is {}{}{why}", outcome_phrase(r.outcome), validators_phrase(r)));
        if tl.len() > 1 {
            out.push_str(&format!(" ({})", timeline_phrase(tl)));
        }
    }
    if !v.withheld.is_empty() {
        out.push_str(&format!("; withholds {}", v.withheld.join(", ")));
    }
    if let Some(r) = &v.revalidated {
        let what = if r.modified {
            "the full response replaces the stored one"
        } else if r.selected {
            "the 304 updates the stored response"
        } else {
            "the 304 does not match the stored response, which is not updated"
        };
        out.push_str(&format!("; after the origin's answer {what}"));
        if let Some(u) = r.verdict.as_ref().filter(|_| r.selected || r.modified) {
            out.push_str(&format!(
                " (now lifetime {} s from {}, age {} s, {})",
                secs(u.lifetime),
                u.source.name(),
                secs(u.age.current_age),
                if u.fresh { "fresh" } else { "stale" }
            ));
        }
    }
    out.push('.');
    out
}

/// `text` ending in a full stop (unless it ends in other punctuation).
fn sentence(text: &str) -> String {
    if text.ends_with(['.', '?', '!']) { text.to_string() } else { format!("{text}.") }
}

fn hcs_json(v: &Verdict, h: &Verdict, sc: &Scenario) -> (Json, Vec<String>, Vec<Quirk>) {
    let differs = differences(v, h);
    let quirks = if differs.is_empty() { Vec::new() } else { blame(sc, h) };
    let reuse = h.reuse.as_ref().filter(|_| h.storable);
    let reval = match &h.revalidated {
        None => null(),
        Some(r) => {
            let u = r.verdict.as_ref().filter(|_| r.selected || r.modified);
            obj(vec![
                ("selected", b(r.selected)),
                ("modified", b(r.modified)),
                ("storable", u.map_or(null(), |u| b(u.storable))),
                ("lifetime_seconds", u.map_or(null(), |u| num(u.lifetime))),
                ("current_age", u.map_or(null(), |u| num(u.age.current_age))),
                ("fresh", u.map_or(null(), |u| b(u.fresh))),
                ("ttl_seconds", u.map_or(null(), |u| num(u.ttl_ms / 1000.0))),
            ])
        }
    };
    let json = obj(vec![
        ("storable", b(h.storable)),
        ("lifetime_seconds", num(h.lifetime)),
        ("current_age", num(h.age.current_age)),
        ("fresh", b(h.fresh)),
        ("ttl_seconds", num(h.ttl_ms / 1000.0)),
        ("outcome", reuse.map_or(null(), |r| s(r.outcome.name()))),
        ("if_none_match", opt_s(reuse.and_then(|r| r.if_none_match.clone()))),
        ("if_modified_since", opt_s(reuse.and_then(|r| r.if_modified_since.clone()))),
        ("revalidated", reval),
        ("differs", arr(differs.iter().map(|x| s(x.clone())).collect())),
        ("quirks", arr(quirks.iter().map(|q| obj(vec![("id", s(q.id())), ("clause", s(q.clause()))])).collect())),
    ]);
    (json, differs, quirks)
}

fn cache_json(sc: &Scenario, v: &Verdict, tl: &[(i64, Outcome)], hcs: Json, chromium: &[(&str, String)]) -> Json {
    let a = &v.age;
    let reuse = match &v.reuse {
        Some(r) if v.storable => obj(vec![
            ("at_seconds", int(sc.now - sc.response_time)),
            ("method", s(sc.next.as_ref().map_or("GET", |n| n.method.as_str()))),
            ("outcome", s(r.outcome.name())),
            ("served_from_cache", b(r.outcome.served_from_cache())),
            ("if_none_match", opt_s(r.if_none_match.clone())),
            ("if_modified_since", opt_s(r.if_modified_since.clone())),
            ("steps", steps_json(&r.steps)),
        ]),
        _ => null(),
    };
    let revalidated = match &v.revalidated {
        None => null(),
        Some(r) => {
            let u = r.verdict.as_ref();
            obj(vec![
                ("selected", b(r.selected)),
                ("modified", b(r.modified)),
                ("steps", steps_json(&r.steps)),
                ("headers", r.updated.as_ref().map_or(null(), |x| pairs_json(&x.response.headers))),
                ("storable", u.map_or(null(), |u| b(u.storable))),
                ("lifetime_seconds", u.map_or(null(), |u| num(u.lifetime))),
                ("lifetime_source", u.map_or(null(), |u| s(u.source.name()))),
                ("current_age", u.map_or(null(), |u| num(u.age.current_age))),
                ("fresh", u.map_or(null(), |u| b(u.fresh))),
            ])
        }
    };
    obj(vec![
        ("cache", s(v.cache.name())),
        ("storable", b(v.storable)),
        ("store", steps_json(&v.store)),
        ("withheld", arr(v.withheld.iter().map(|f| s(f.clone())).collect())),
        ("lifetime_seconds", num(v.lifetime)),
        ("lifetime_source", s(v.source.name())),
        ("freshness", steps_json(&v.freshness)),
        (
            "age",
            obj(vec![
                ("age_value", num(a.age_value)),
                ("apparent_age", num(a.apparent_age)),
                ("corrected_age_value", num(a.corrected_age_value)),
                ("corrected_initial_age", num(a.corrected_initial_age)),
                ("resident_time", num(a.resident_time)),
                ("current_age", num(a.current_age)),
            ]),
        ),
        ("fresh", b(v.fresh)),
        ("remaining_seconds", num(v.lifetime - a.current_age)),
        ("ttl_seconds", num(v.ttl_ms / 1000.0)),
        ("reuse", reuse),
        ("timeline", arr(tl.iter().map(|(t, o)| obj(vec![("from_seconds", int(*t)), ("outcome", s(o.name()))])).collect())),
        ("revalidated", revalidated),
        ("http_cache_semantics", hcs),
        ("chromium", arr(chromium.iter().map(|(r, t)| obj(vec![("rule", s(*r)), ("text", s(t.clone()))])).collect())),
    ])
}

fn cache_handler(args: &Json) -> ToolResult {
    let Parsed { scenario, kinds, received_from, mut notes } = match parse_args(args) {
        Ok(p) => p,
        Err(e) => return ToolResult::error(e),
    };
    let mut parts = Vec::new();
    let mut sentences: Vec<String> = Vec::new();
    let mut caches = Vec::new();
    let mut findings = Vec::new();
    let mut library = Vec::new();
    let mut browser = Vec::new();
    for k in &kinds {
        let sc = for_kind(&scenario, *k);
        let v = evaluate(&sc, Profile::RFC9111);
        let h = evaluate_core(&sc, Model::HttpCacheSemantics.profile());
        let tl = timeline(&sc, &v);
        let (hcs, differs, quirks) = hcs_json(&v, &h, &sc);
        let chromium = chromium_notes(&sc, &v);
        sentences.push(cache_sentence(&sc, &v, &tl));
        if !differs.is_empty() {
            let why = if quirks.is_empty() {
                String::new()
            } else {
                format!(" ({})", quirks.iter().map(|q| q.id()).collect::<Vec<_>>().join(", "))
            };
            library.push(format!("in the {} cache {}{why}", k.name(), differs.join(", ")));
        }
        browser.extend(chromium.iter().map(|(_, t)| t.clone()));
        caches.push(cache_json(&sc, &v, &tl, hcs, &chromium));
        if findings.is_empty() {
            findings = v.findings.clone();
        }
    }
    // The same verdict for both caches is said once.
    match sentences.as_slice() {
        [a, b] if a.strip_prefix(kind_label(CacheKind::Shared)) == b.strip_prefix(kind_label(CacheKind::Private)) => {
            let rest = a.strip_prefix(kind_label(CacheKind::Shared)).unwrap_or_default();
            parts.push(format!("Each cache, shared (CDN, proxy) and private (browser){rest}"));
        }
        _ => parts.extend(sentences),
    }
    if !library.is_empty() {
        parts.push(format!("{LIBRARY} (got, cacheable-request, npm) differs: {}.", library.join("; ")));
    }
    for t in &browser {
        parts.push(sentence(t));
    }
    let serious: Vec<String> = findings
        .iter()
        .filter(|f| f.severity >= httpcache::Severity::Medium)
        .map(|f| format!("{} {}: {}", f.severity.name(), f.rule, f.message))
        .collect();
    if !serious.is_empty() {
        parts.push(sentence(&format!("Findings: {}", serious.join("; "))));
    }
    let mut summary = parts.join(" ");
    for note in &notes {
        summary.push_str(" Note: ");
        summary.push_str(&sentence(note));
    }
    notes.dedup();
    let sc = &scenario;
    let exchange = obj(vec![
        ("method", s(sc.request.method.clone())),
        ("status", int(sc.response.status as i64)),
        ("received_at", s(rfc3339(sc.response_time))),
        ("received_from", s(received_from)),
        ("repeat_at_seconds", int(sc.now - sc.response_time)),
        ("repeat_method", s(sc.next.as_ref().map_or("GET", |n| n.method.as_str()))),
        ("response_headers", pairs_json(&sc.response.headers)),
    ]);
    let findings = arr(findings
        .iter()
        .map(|f| obj(vec![("rule", s(f.rule)), ("severity", s(f.severity.name())), ("message", s(f.message.clone()))]))
        .collect());
    ToolResult::ok(
        summary,
        obj(vec![
            ("exchange", exchange),
            ("caches", arr(caches)),
            ("findings", findings),
            ("notes", arr(notes.iter().map(|n| s(n.clone())).collect())),
        ]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        assert_eq!(status_line("HTTP/1.1 304 Not Modified"), Some(304));
        assert_eq!(status_line("HTTP/2 200"), Some(200));
        assert_eq!(status_line("HTTP/1.1 2040"), None);
        assert_eq!(request_line("GET /a HTTP/1.1"), Some("GET"));
        assert_eq!(request_line("Cache-Control: x"), None);
    }

    #[test]
    fn head_text() {
        let mut notes = Vec::new();
        let h = parse_head_text(
            "HTTP/1.1 301 Moved\r\nLocation: /b\r\n\r\nHTTP/1.1 100 Continue\r\n\r\nHTTP/2 200\r\ncache-control: max-age=60\r\n\r\nbody: x",
            "response",
            true,
            &mut notes,
        )
        .unwrap();
        assert_eq!(h.status, Some(200));
        assert_eq!(h.headers, vec![("cache-control".to_string(), "max-age=60".to_string())]);
        assert!(notes[0].contains("2 responses"), "{notes:?}");
        let v = parse_head_text("* Trying\n> GET /x HTTP/2\n> accept: */*\n>\n< HTTP/2 200\n< etag: \"a\"\n<\n{ [5 bytes data]", "r", true, &mut notes).unwrap();
        assert_eq!((v.status, v.headers.len()), (Some(200), 1));
        let q = parse_head_text("> GET /x HTTP/2\n> accept: */*\n>\n< HTTP/2 200\n", "q", false, &mut notes).unwrap();
        assert_eq!((q.method.as_deref(), q.headers.len()), (Some("GET"), 1));
        assert!(parse_head_text("A: b\n c", "x", true, &mut notes).unwrap_err().contains("folded"));
        assert!(parse_head_text("not a header", "x", true, &mut notes).unwrap_err().contains("line 1"));
        assert!(parse_head_text("HTTP/1.1 103 Early Hints\nLink: </a>\n", "x", true, &mut notes).unwrap_err().contains("interim"));
    }

    #[test]
    fn instants() {
        assert_eq!(parse_rfc3339("2026-01-01T00:00:00Z"), Some(EPOCH));
        assert_eq!(parse_rfc3339("2026-01-01T09:00:00.5+09:00"), Some(EPOCH));
        assert_eq!(parse_rfc3339("2025-12-31T19:00:00-05:00"), Some(EPOCH));
        assert_eq!(parse_rfc3339("2026-02-30T00:00:00Z"), None);
        assert_eq!(parse_rfc3339("2026-01-01"), None);
        assert_eq!(rfc3339(EPOCH + 3661), "2026-01-01T01:01:01Z");
        assert_eq!(lenient_expires("Thu, 01 Jan 2026 00:10:00 +0000"), Some(EPOCH + 600));
        assert_eq!(lenient_expires("2026-01-01T00:10:00Z"), Some(EPOCH + 600));
        assert_eq!(lenient_expires("0"), None);
    }
}
