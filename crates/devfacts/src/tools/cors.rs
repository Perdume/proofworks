//! CORS: what Chromium does with a cross-origin `fetch()`, decided from the
//! request and the response headers alone.
//!
//! - `cors_check`: whether the browser sends a preflight and what it carries,
//!   each step of the Fetch CORS algorithm and how it went, the step that
//!   blocks the request with Chromium's exact console message, the response
//!   headers that fix it, and which response headers JavaScript can read.
//!   Without responses: what the server must answer.
//!
//! Engine: `corsguard` (Chromium's CORS checks, compared with Chromium itself
//! on 3,441 recorded cases on every gate run and on fresh random cases in its
//! full gate).

use crate::val::{arr, b, get, get_array, get_str, get_strings, get_usize, n, null, obj, opt_s, plural, s};
use corsguard::{
    AddressSpace, Block, Body, CorsError, Credentials, Exchange, Fix, Hop, Origin, Outcome, Permission,
    PreflightReason, Scenario, Url, Verdict,
};
use mcpserve::{Json, Tool, ToolResult};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![cors_check()]
}

/// The browser whose behaviour the answers follow: the Chromium release
/// corsguard's oracle record was taken from (`tests/cors_oracle.rs` checks
/// that the record still names it).
pub const BROWSER: &str = "Chromium 158";
/// Most header lines in one header argument.
pub const MAX_HEADERS: usize = 200;
/// Longest header text (`Name: value` lines) in one argument.
pub const MAX_HEADER_TEXT: usize = 65_536;
/// Most URLs in a redirect chain (Chromium follows at most 20 redirects, so
/// a longer chain ends in a network error there).
pub const MAX_HOPS: usize = 25;
/// Most response header names in `read`.
const MAX_READ: usize = 100;

fn headers_schema(what: &str) -> String {
    format!(
        r#"{{"description":"{what} As an object {{\"Name\": \"value\"}}, as [[\"Name\", \"value\"], ...] pairs (to repeat a name), or as text: `Name: value` lines as curl -i or DevTools print them, an HTTP status line first if you have one.","anyOf":[{{"type":"object"}},{{"type":"array","maxItems":{MAX_HEADERS},"items":{{"type":"array","items":{{"type":"string"}},"minItems":2,"maxItems":2}}}},{{"type":"string","maxLength":{MAX_HEADER_TEXT}}}]}}"#
    )
}

fn exchange_schema(what: &str, default: u16) -> String {
    let headers = headers_schema("Its headers.");
    format!(
        r#"{{"type":["object","null"],"description":"{what}","properties":{{"status":{{"type":"integer","minimum":100,"maximum":999,"description":"Default {default}, or the status line of the header text."}},"headers":{headers}}},"additionalProperties":false}}"#
    )
}

fn cors_check() -> Tool {
    let request_headers = headers_schema(
        "Headers the page's code sets on the request (fetch() headers, axios headers, ...). Only what the code sets: the browser adds Origin, Accept-Encoding, User-Agent and the like itself, and DevTools' `Cache-Control: no-cache` comes from its Disable cache box.",
    );
    let preflight_headers = headers_schema(
        "The headers of the server's answer to the preflight (the OPTIONS request); e.g. the output of the `curl` command this tool prints for it.",
    );
    let response_headers = headers_schema("The headers of the server's response to the request itself.");
    let hop_preflight = exchange_schema("The answer to the preflight at this URL (if the browser sends one).", 204);
    let hop_response = exchange_schema("The response at this URL; a 3xx with Location moves on to the next hop.", 200);
    let input = format!(
        r#"{{"type":"object","properties":{{
"origin":{{"type":"string","minLength":1,"description":"The origin of the page that calls fetch(): https://app.example, http://localhost:5173 (a page URL works too; its path is ignored), or null for a sandboxed iframe or a file: page."}},
"url":{{"type":"string","description":"The URL passed to fetch()."}},
"method":{{"type":"string","description":"The request method as the page writes it (default GET). DELETE, GET, HEAD, OPTIONS, POST and PUT are upper-cased; any other method is sent as written and compared case-sensitively."}},
"request_headers":{request_headers},
"credentials":{{"type":"string","enum":["omit","same-origin","include"],"description":"fetch()'s credentials option (default same-origin). XMLHttpRequest or axios withCredentials: true is include."}},
"body":{{"type":"string","minLength":1,"description":"The request body's kind, for the Content-Type fetch() adds when the page sets none: none (default), text (a string, e.g. JSON.stringify(...), sent as text/plain), urlencoded (URLSearchParams), formdata (FormData), arraybuffer, or blob:<type>."}},
"preflight_status":{{"type":"integer","minimum":100,"maximum":999,"description":"Status of the server's answer to the preflight (default 204, or the status line in preflight_response_headers)."}},
"preflight_response_headers":{preflight_headers},
"response_status":{{"type":"integer","minimum":100,"maximum":999,"description":"Status of the response (default 200, or the status line in response_headers)."}},
"response_headers":{response_headers},
"hops":{{"type":"array","minItems":1,"maxItems":{MAX_HOPS},"description":"Instead of the preflight_* and response_* fields, for a redirect chain: one entry per URL, the first for url, each next one for the URL the previous response redirects to.","items":{{"type":"object","properties":{{"preflight":{hop_preflight},"response":{hop_response}}},"additionalProperties":false}}}},
"read":{{"type":"array","maxItems":{MAX_READ},"items":{{"type":"string","minLength":1}},"description":"Response header names the page reads (response.headers.get(...)), e.g. X-Total-Count, Content-Disposition: the tool says whether JavaScript can see them."}},
"page_space":{{"type":"string","enum":["public","local","loopback"],"description":"The page's address space for Chrome's Local Network Access. Default: from the origin's host (IP literals, localhost and .local names), other names are public."}},
"address_spaces":{{"type":"array","maxItems":50,"items":{{"type":"object","properties":{{"origin":{{"type":"string","minLength":1}},"space":{{"type":"string","enum":["public","local","loopback"]}}}},"required":["origin","space"],"additionalProperties":false}},"description":"Address spaces of request origins whose host name resolves to a private or loopback address, e.g. [{{\"origin\":\"https://nas.home.arpa\",\"space\":\"local\"}}]. IP literals and localhost need none."}},
"local_network":{{"type":"string","enum":["prompt","granted","denied"],"description":"Chrome's Local Network Access permission for the page (default prompt: the result when the user does not allow it)."}}
}},"required":["origin","url"],"additionalProperties":false}}"#
    );
    let fix = r#"{"type":"object","properties":{"on":{"type":"string","enum":["page","preflight","response"],"description":"preflight: the server's answer to OPTIONS; response: the response itself; page: no header can fix it."},"hop":{"type":"integer"},"kind":{"type":"string","enum":["set","remove","status","page"],"description":"set: send this header with this value; remove: do not send the header; status: answer with this status; page: a change to the page or the user's settings, described in why."},"header":{"type":"string"},"value":{"type":"string"},"why":{"type":"string"}},"required":["on","hop","kind","header","value","why"],"additionalProperties":false}"#;
    let failure = r#"{"type":["object","null"],"description":"Where the request is blocked: the hop, the stage (preflight, redirect, response, redirect-location, local-network), Chromium's error name, the cause with the values involved, and Chromium's own reason text.","properties":{"hop":{"type":"integer"},"stage":{"type":"string"},"error":{"type":"string"},"explanation":{"type":"string"},"reason":{"type":"string","description":"The console message after 'has been blocked by CORS policy: '."},"disallowed_headers":{"type":"array","items":{"type":"string"},"description":"HeaderDisallowedByPreflightResponse: every request header the preflight does not allow (Chromium's message names one of them)."}},"required":["hop","stage","error","explanation","reason","disallowed_headers"],"additionalProperties":false}"#;
    let readable = r#"{"type":["object","null"],"description":"The response JavaScript gets: hop, status, final URL, whether CORS applied, the header names response.headers shows, the ones it hides, and the read names it cannot see.","properties":{"hop":{"type":"integer"},"status":{"type":"integer"},"url":{"type":"string"},"cors":{"type":"boolean"},"exposed":{"type":"array","items":{"type":"string"}},"hidden":{"type":"array","items":{"type":"string"}},"unreadable":{"type":"array","items":{"type":"string"}}},"required":["hop","status","url","cors","exposed","hidden","unreadable"],"additionalProperties":false}"#;
    let verdicts =
        r#"["readable","headers_hidden","blocked","invalid_request","network_error","incomplete","requirements"]"#;
    let output = format!(
        r#"{{"type":"object","properties":{{
"verdict":{{"type":"string","enum":{verdicts},"description":"readable: JavaScript gets the response (and every read header); headers_hidden: it gets the response but not every read header; blocked: a CORS failure, with Chromium's console message; invalid_request: fetch() throws before sending; network_error: TypeError without a CORS message; incomplete: a response the verdict needs was not given (see needs); requirements: no response was given, so fixes lists what the server must send."}},
"browser":{{"type":"string"}},
"request":{{"type":"object","description":"The request as fetch() sends it: the page's origin, the method after normalization, the headers after dropping forbidden ones (with why) and the Content-Type added for the body.","properties":{{"origin":{{"type":"string"}},"url":{{"type":"string"}},"method":{{"type":"string"}},"credentials":{{"type":"string"}},"cross_origin":{{"type":"boolean"}},"headers":{{"type":"array","items":{{"type":"array","items":{{"type":"string"}}}}}},"dropped_headers":{{"type":"array","items":{{"type":"object","properties":{{"name":{{"type":"string"}},"why":{{"type":"string"}}}},"required":["name","why"],"additionalProperties":false}}}},"implied_content_type":{{"type":["string","null"]}}}},"required":["origin","url","method","credentials","cross_origin","headers","dropped_headers","implied_content_type"],"additionalProperties":false}},
"preflight":{{"type":"object","description":"Whether the first request needs a preflight, and why: a method other than GET, HEAD and POST, or a header that is not CORS-safelisted (by name, by value, by length).","properties":{{"needed":{{"type":"boolean"}},"reasons":{{"type":"array","items":{{"type":"object","properties":{{"kind":{{"type":"string","enum":["method","header"]}},"name":{{"type":"string"}},"why":{{"type":"string"}}}},"required":["kind","name","why"],"additionalProperties":false}}}}}},"required":["needed","reasons"],"additionalProperties":false}},
"network":{{"type":"array","description":"The requests that go out, in order, with the CORS headers they carry and a curl command that sends the same request, to see the live server's answer (add cookies and the body yourself).","items":{{"type":"object","properties":{{"hop":{{"type":"integer"}},"preflight":{{"type":"boolean"}},"method":{{"type":"string"}},"url":{{"type":"string"}},"origin":{{"type":["string","null"]}},"access_control_request_method":{{"type":["string","null"]}},"access_control_request_headers":{{"type":["string","null"]}},"curl":{{"type":"string"}}}},"required":["hop","preflight","method","url","origin","access_control_request_method","access_control_request_headers","curl"],"additionalProperties":false}}}},
"steps":{{"type":"array","description":"Each step of the CORS algorithm Chromium ran, in order, and how it went.","items":{{"type":"object","properties":{{"hop":{{"type":"integer"}},"step":{{"type":"string"}},"ok":{{"type":"boolean"}},"detail":{{"type":"string"}}}},"required":["hop","step","ok","detail"],"additionalProperties":false}}}},
"failure":{failure},
"console":{{"type":["string","null"],"description":"The message Chromium prints in the console for a blocked request, exactly."}},
"error":{{"type":["string","null"],"description":"invalid_request: the TypeError message fetch() throws; network_error: why it fails."}},
"readable":{readable},
"needs":{{"type":["object","null"],"description":"incomplete: which response is missing (hop and preflight or response).","properties":{{"hop":{{"type":"integer"}},"response":{{"type":"string","enum":["preflight","response"]}}}},"required":["hop","response"],"additionalProperties":false}},
"fixes":{{"type":"array","description":"blocked: the changes that get past the failing step; headers_hidden: the Expose-Headers change; incomplete and requirements: what the missing response must contain.","items":{fix}}},
"after_preflight":{{"type":["object","null"],"description":"When only the preflight's answer is missing: what then happens to the response that was given, once a preflight with the fixes passes.","properties":{{"verdict":{{"type":"string","enum":{verdicts}}},"failure":{failure},"console":{{"type":["string","null"]}},"readable":{readable},"fixes":{{"type":"array","items":{fix}}}}},"required":["verdict","failure","console","readable","fixes"],"additionalProperties":false}},
"preflight_cache":{{"type":"array","description":"How long Chromium caches each preflight result (Access-Control-Max-Age; default 5 s, at most 7200 s).","items":{{"type":"object","properties":{{"hop":{{"type":"integer"}},"seconds":{{"type":"integer"}},"why":{{"type":"string"}}}},"required":["hop","seconds","why"],"additionalProperties":false}}}},
"notes":{{"type":"array","items":{{"type":"string"}},"description":"Where Chromium departs from the Fetch standard or Firefox on this request, cookie caveats, and remarks about the arguments."}}
}},"required":["verdict","browser","request","preflight","network","steps","failure","console","error","readable","needs","fixes","after_preflight","preflight_cache","notes"],"additionalProperties":false}}"#
    );
    Tool::new(
        "cors_check",
        "Why a cross-origin fetch() is blocked by CORS, and the fix",
        "Decides what Chrome does with a cross-origin fetch() from the request and the response headers alone, the way Chromium runs the Fetch standard's CORS checks (checked against Chromium itself): whether a preflight OPTIONS is sent and why, whether it passes, whether JavaScript gets the response and which headers it can read, and for a blocked request the failing step, the exact console message and the response headers to change. Call it for \"blocked by CORS policy\" errors, preflight failures, cookies or Authorization not working cross-origin, a custom response header that reads as null, or before writing CORS middleware settings, instead of reasoning it out: `*` is refused when credentials are included, Content-Type: application/json triggers a preflight, a preflight answered 401/404/redirect fails, Access-Control-Allow-Methods compares case-sensitively, the origin becomes `null` after a cross-origin redirect, and public pages reaching localhost or private IPs need Chrome's Local Network Access permission. Give no response headers to get what the server must send; nothing is fetched (each request comes with a curl command to get the live answer).",
        &input,
        cors_handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---------------------------------------------------------------------------
// arguments
// ---------------------------------------------------------------------------

/// `HTTP/1.1 204 No Content`, `HTTP/2 200`, `:status: 204` -> the status.
fn status_line(line: &str) -> Option<u16> {
    let rest =
        if let Some(r) = line.strip_prefix("HTTP/") { r.split_once(' ')?.1 } else { line.strip_prefix(":status:")? };
    let code = rest.trim_start().get(..3)?;
    if code.bytes().all(|c| c.is_ascii_digit()) && rest.trim_start().get(3..4).is_none_or(|c| c == " ") {
        code.parse().ok().filter(|c| (100..=999).contains(c))
    } else {
        None
    }
}

/// `GET /path HTTP/1.1`.
fn request_line(line: &str) -> bool {
    let mut parts = line.split(' ');
    let (Some(m), Some(_), Some(v), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !m.is_empty() && m.bytes().all(|c| c.is_ascii_alphabetic()) && v.starts_with("HTTP/")
}

fn shorten(line: &str) -> String {
    if line.chars().count() > 60 {
        format!("{}…", line.chars().take(60).collect::<String>())
    } else {
        line.to_string()
    }
}

/// Header lines as text: `Name: value` lines, an optional status line (or
/// request line) first; 1xx interim responses are skipped and the first
/// blank line after the headers ends them (the body follows).
fn parse_header_text(
    text: &str,
    what: &str,
    notes: &mut Vec<String>,
) -> Result<(Vec<(String, String)>, Option<u16>), String> {
    let mut out = Vec::new();
    let mut status = None;
    let mut started = false;
    let mut pseudo = Vec::new();
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if line.trim().is_empty() {
            if started {
                break;
            }
            continue;
        }
        if let Some(code) = status_line(line) {
            if started && status.is_some() {
                return Err(format!(
                    "{what}: line {}: a second status line; give one response per argument (a redirect chain goes in hops)",
                    i + 1
                ));
            }
            if code < 200 {
                // An interim response (100 Continue, 103 Early Hints): the
                // final one follows.
                out.clear();
                status = None;
                started = false;
            } else {
                status = Some(code);
                started = true;
            }
            continue;
        }
        if request_line(line) {
            started = true;
            continue;
        }
        if line.starts_with([' ', '\t']) {
            return Err(format!("{what}: line {}: a folded continuation line; put each header on one line", i + 1));
        }
        if let Some(rest) = line.strip_prefix(':') {
            // HTTP/2 pseudo-headers as some viewers show them.
            pseudo.push(format!(":{}", rest.split(':').next().unwrap_or("")));
            started = true;
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(format!("{what}: line {}: not a `Name: value` line: {:?}", i + 1, shorten(line)));
        };
        let name = name.trim_end();
        if name.is_empty() || name.contains([' ', '\t']) {
            return Err(format!("{what}: line {}: not a `Name: value` line: {:?}", i + 1, shorten(line)));
        }
        if out.len() == MAX_HEADERS {
            return Err(format!("{what}: more than {MAX_HEADERS} header lines"));
        }
        out.push((name.to_string(), value.trim_matches([' ', '\t']).to_string()));
        started = true;
    }
    if !pseudo.is_empty() {
        notes.push(format!("{what}: skipped the HTTP/2 pseudo-headers {}.", pseudo.join(", ")));
    }
    Ok((out, status))
}

/// A header argument: object, `[name, value]` pairs or text. Returns the
/// lines and the status of a status line in the text.
fn header_arg(
    v: Option<&Json>,
    what: &str,
    notes: &mut Vec<String>,
) -> Result<(Vec<(String, String)>, Option<u16>), String> {
    match v {
        None | Some(Json::Null) => Ok((Vec::new(), None)),
        Some(Json::Object(pairs)) => {
            if pairs.len() > MAX_HEADERS {
                return Err(format!("{what}: more than {MAX_HEADERS} headers"));
            }
            let mut out = Vec::new();
            for (k, x) in pairs {
                match x {
                    Json::String(val) => out.push((k.clone(), val.clone())),
                    _ => return Err(format!("{what}: the value of {k:?} is not a string")),
                }
            }
            Ok((out, None))
        }
        Some(Json::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                match item {
                    Json::Array(p) => match p.as_slice() {
                        [Json::String(k), Json::String(val)] => out.push((k.clone(), val.clone())),
                        _ => return Err(format!("{what}: each pair is [name, value]")),
                    },
                    _ => return Err(format!("{what}: each pair is [name, value]")),
                }
            }
            Ok((out, None))
        }
        Some(Json::String(text)) => parse_header_text(text, what, notes),
        Some(_) => Err(format!("{what}: an object, [name, value] pairs or `Name: value` text")),
    }
}

/// One server answer from a status argument and a header argument.
fn exchange(
    status: Option<usize>,
    headers: Option<&Json>,
    default: u16,
    what: &str,
    notes: &mut Vec<String>,
) -> Result<Option<Exchange>, String> {
    if status.is_none() && headers.is_none_or(|h| *h == Json::Null) {
        return Ok(None);
    }
    let (lines, text_status) = header_arg(headers, what, notes)?;
    let status = match (status, text_status) {
        (Some(a), Some(t)) if a != t as usize => {
            return Err(format!("{what}: the status line says {t} and the status argument {a}"));
        }
        (Some(a), _) => a as u16,
        (None, Some(t)) => t,
        (None, None) => default,
    };
    Ok(Some(Exchange { status, headers: lines }))
}

fn hop_exchange(
    h: &Json,
    key: &str,
    default: u16,
    what: &str,
    notes: &mut Vec<String>,
) -> Result<Option<Exchange>, String> {
    match get(h, key) {
        None | Some(Json::Null) => Ok(None),
        Some(e) => {
            let status = get_usize(e, "status");
            let headers = get(e, "headers");
            Ok(Some(
                exchange(status, headers, default, what, notes)?
                    .unwrap_or(Exchange { status: default, headers: Vec::new() }),
            ))
        }
    }
}

fn space_arg(v: Option<&str>) -> Option<AddressSpace> {
    v.and_then(AddressSpace::parse)
}

/// The scenario the arguments describe, and remarks about the arguments.
fn scenario(args: &Json) -> Result<(Scenario, Vec<String>), String> {
    let mut notes = Vec::new();
    let origin = get_str(args, "origin").unwrap_or_default();
    if let Err(e) = Origin::parse(origin) {
        return Err(format!(
            "origin {origin:?}: {e} (the page's origin, like https://app.example or http://localhost:5173, or null)"
        ));
    }
    let url = get_str(args, "url").unwrap_or_default();
    let mut sc = Scenario::new(origin, url);
    if let Some(m) = get_str(args, "method") {
        sc.method = m.to_string();
    }
    let (headers, _) = header_arg(get(args, "request_headers"), "request_headers", &mut notes)?;
    sc.headers = headers;
    if let Some(c) = get_str(args, "credentials") {
        sc.credentials =
            Credentials::parse(c).ok_or_else(|| format!("credentials {c:?}: omit, same-origin or include"))?;
    }
    if let Some(body) = get_str(args, "body") {
        sc.body = Body::parse(body)
            .ok_or_else(|| format!("body {body:?}: none, text, urlencoded, formdata, arraybuffer or blob:<type>"))?;
    }
    let flat = ["preflight_status", "preflight_response_headers", "response_status", "response_headers"];
    let flat_given: Vec<&str> =
        flat.iter().copied().filter(|k| get(args, k).is_some_and(|v| *v != Json::Null)).collect();
    let hops = get_array(args, "hops");
    if !hops.is_empty() && !flat_given.is_empty() {
        return Err(format!(
            "give either hops or {}, not both (hops[0] is the first URL's preflight and response)",
            flat_given.join(", ")
        ));
    }
    if hops.is_empty() {
        let pre = exchange(
            get_usize(args, "preflight_status"),
            get(args, "preflight_response_headers"),
            204,
            "preflight_response_headers",
            &mut notes,
        )?;
        let res = exchange(
            get_usize(args, "response_status"),
            get(args, "response_headers"),
            200,
            "response_headers",
            &mut notes,
        )?;
        if pre.is_some() || res.is_some() {
            sc.hops.push(Hop { preflight: pre, response: res });
        }
    } else {
        for (i, h) in hops.iter().enumerate() {
            let preflight = hop_exchange(h, "preflight", 204, &format!("hops[{i}].preflight"), &mut notes)?;
            let response = hop_exchange(h, "response", 200, &format!("hops[{i}].response"), &mut notes)?;
            sc.hops.push(Hop { preflight, response });
        }
    }
    sc.read = get_strings(args, "read").into_iter().map(String::from).collect();
    sc.page_space = space_arg(get_str(args, "page_space"));
    for entry in get_array(args, "address_spaces") {
        let o = get_str(entry, "origin").unwrap_or_default();
        let space = space_arg(get_str(entry, "space")).ok_or("address_spaces: space is public, local or loopback")?;
        if let Err(e) = Origin::parse(o) {
            return Err(format!("address_spaces: origin {o:?}: {e}"));
        }
        sc.spaces.push((o.to_string(), space));
    }
    if let Some(p) = get_str(args, "local_network") {
        sc.local_network = match p {
            "granted" => Permission::Granted,
            "denied" => Permission::Denied,
            _ => Permission::Prompt,
        };
    }
    // Headers that DevTools shows on the request although the page's code
    // usually does not set them.
    let devtools: Vec<String> = sc
        .headers
        .iter()
        .filter(|(name, value)| {
            let lower = name.to_ascii_lowercase();
            (lower == "cache-control" || lower == "pragma") && value.trim().eq_ignore_ascii_case("no-cache")
        })
        .map(|(name, value)| format!("`{name}: {value}`"))
        .collect();
    if !devtools.is_empty() {
        notes.push(format!(
            "request_headers has {}, which Chrome adds by itself when DevTools' Disable cache box is checked; if the page's code does not set {}, leave {} out (set by the page, they are not CORS-safelisted and need a preflight).",
            devtools.join(" and "),
            if devtools.len() == 1 { "it" } else { "them" },
            if devtools.len() == 1 { "it" } else { "them" }
        ));
    }
    Ok((sc, notes))
}

// ---------------------------------------------------------------------------
// wording
// ---------------------------------------------------------------------------

/// `'...'` with `'` escaped, for a POSIX shell.
fn sh_quote(text: &str) -> String {
    if !text.is_empty() && text.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_./:=@%+,".contains(&c)) {
        return text.to_string();
    }
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A curl command that sends what Chromium sends (without cookies or body)
/// and prints the response headers.
fn curl(net: &corsguard::NetRequest, v: &Verdict) -> String {
    let mut cmd = String::from("curl -sS -o /dev/null -D -");
    if net.method == "HEAD" {
        cmd.push_str(" -I");
    } else if net.method != "GET" {
        cmd.push_str(&format!(" -X {}", sh_quote(&net.method)));
    }
    // Bytes outside printable ASCII percent-encoded, as the browser sends
    // them (curl refuses a URL with a space).
    let mut url = String::new();
    for c in net.url.bytes() {
        if (0x21..0x7F).contains(&c) {
            url.push(c as char);
        } else {
            url.push_str(&format!("%{c:02X}"));
        }
    }
    cmd.push(' ');
    cmd.push_str(&sh_quote(&url));
    let mut header = |name: &str, value: &str| {
        cmd.push_str(" -H ");
        cmd.push_str(&sh_quote(&format!("{name}: {value}")));
    };
    if let Some(o) = &net.origin {
        header("Origin", o);
    }
    if net.preflight {
        if let Some(m) = &net.request_method {
            header("Access-Control-Request-Method", m);
        }
        if let Some(h) = &net.request_headers {
            header("Access-Control-Request-Headers", h);
        }
    } else {
        for (name, value) in &v.request.headers {
            header(name, value);
        }
    }
    cmd
}

fn quote(text: &str) -> String {
    format!("`{text}`")
}

fn credentials_word(include: bool) -> &'static str {
    if include { "; with credentials `*` is a literal name there, not a wildcard" } else { "" }
}

/// The address space Chromium gives the request URL of a hop.
fn target_space(sc: &Scenario, url: &str) -> Option<AddressSpace> {
    let u = Url::parse(url).ok()?;
    let here = u.origin().serialize();
    let over = sc.spaces.iter().find(|(o, _)| Origin::parse(o).map(|o| o.serialize()).as_deref() == Ok(here.as_str()));
    over.map(|(_, sp)| *sp).or_else(|| AddressSpace::of_host(&u.host)).or(Some(AddressSpace::Public))
}

fn hop_url(v: &Verdict, sc: &Scenario, hop: usize) -> String {
    v.network.iter().find(|r| r.hop == hop).map_or_else(|| sc.url.clone(), |r| r.url.clone())
}

fn hop_origin(v: &Verdict, hop: usize) -> String {
    v.network.iter().find(|r| r.hop == hop).and_then(|r| r.origin.clone()).unwrap_or_else(|| v.origin.clone())
}

/// The cause of a CORS failure, with the values involved.
fn explain_block(bl: &Block, v: &Verdict, sc: &Scenario) -> String {
    use CorsError::*;
    let hint = bl.hint.as_str();
    let origin = hop_origin(v, bl.hop);
    let include = sc.credentials == Credentials::Include;
    let hop = sc.hops.get(bl.hop);
    let pre_status = hop.and_then(|h| h.preflight.as_ref()).map(|e| e.status);
    let res_status = hop.and_then(|h| h.response.as_ref()).map(|e| e.status);
    match bl.error {
        WildcardOriginNotAllowed | PreflightWildcardOriginNotAllowed => {
            "Access-Control-Allow-Origin is `*`, which is refused when the request includes credentials (credentials: 'include')".into()
        }
        MissingAllowOriginHeader | PreflightMissingAllowOriginHeader => {
            "there is no Access-Control-Allow-Origin header".into()
        }
        MultipleAllowOriginValues | PreflightMultipleAllowOriginValues => format!(
            "Access-Control-Allow-Origin holds several values ({}): it must be one origin, and a header sent twice counts as one comma-separated value",
            quote(hint)
        ),
        InvalidAllowOriginValue | PreflightInvalidAllowOriginValue => {
            format!("Access-Control-Allow-Origin {} is not a valid origin", quote(hint))
        }
        AllowOriginMismatch | PreflightAllowOriginMismatch => {
            let mut out = format!("Access-Control-Allow-Origin is {}, but the request's origin is {}", quote(hint), quote(&origin));
            if origin == "null" {
                out.push_str(
                    " (a sandboxed page, or the request was redirected from one origin to another on the way): only `null`, or `*` without credentials, matches it",
                );
            } else if hint.trim_end_matches('/') == origin && hint != origin {
                out.push_str("; an origin has no trailing slash");
            } else if hint.eq_ignore_ascii_case(&origin) {
                out.push_str("; the comparison is exact, case included");
            } else {
                out.push_str("; scheme, host and port must all match");
            }
            out
        }
        InvalidAllowCredentials | PreflightInvalidAllowCredentials => {
            if hint.is_empty() {
                "the request includes credentials and there is no `Access-Control-Allow-Credentials: true`".into()
            } else {
                format!(
                    "the request includes credentials and Access-Control-Allow-Credentials is {}, not exactly `true`",
                    quote(hint)
                )
            }
        }
        PreflightInvalidStatus => format!(
            "the preflight response has status {}, not 2xx (OPTIONS is often caught by an auth check, or has no route: 401, 403, 404, 405)",
            pre_status.map_or("?".into(), |x| x.to_string())
        ),
        PreflightDisallowedRedirect => format!(
            "the preflight response is a {} redirect, and a preflight may not redirect",
            pre_status.map_or("3xx".into(), |x| x.to_string())
        ),
        InvalidAllowMethodsPreflightResponse => {
            "Access-Control-Allow-Methods cannot be parsed: it must be a comma-separated list of method names".into()
        }
        InvalidAllowHeadersPreflightResponse => {
            "Access-Control-Allow-Headers cannot be parsed: it must be a comma-separated list of header names".into()
        }
        MethodDisallowedByPreflightResponse => {
            let mut out = format!(
                "the method {} is not listed in Access-Control-Allow-Methods (compared case-sensitively{})",
                quote(hint),
                credentials_word(include)
            );
            if hint != hint.to_ascii_uppercase() {
                out.push_str(&format!(
                    "; fetch() upper-cases only DELETE, GET, HEAD, OPTIONS, POST and PUT, so {} goes out as written: write {} in the code, or list {} as written",
                    quote(hint),
                    quote(&hint.to_ascii_uppercase()),
                    quote(hint)
                ));
            }
            out
        }
        HeaderDisallowedByPreflightResponse => {
            let names: Vec<String> = bl.disallowed_headers.iter().map(|h| quote(h)).collect();
            format!(
                "the request {} {} not listed in Access-Control-Allow-Headers{}",
                if names.len() == 1 { "header" } else { "headers" },
                if names.len() == 1 { format!("{} is", names[0]) } else { format!("{} are", names.join(", ")) },
                credentials_word(include)
            )
        }
        RedirectContainsCredentials => format!(
            "the {} redirect's Location URL contains a user name or password",
            res_status.map_or("3xx".into(), |x| x.to_string())
        ),
        LocalNetworkAccessPermissionDenied => format!(
            "a page on a public address is requesting a {} address, which Chrome allows only with the user's Local Network Access permission",
            target_space(sc, &hop_url(v, sc, bl.hop)).map_or("private", AddressSpace::name)
        ),
        InsecureLocalNetwork => format!(
            "a page that is not a secure context (plain http on a public address) may not request a {} address at all",
            target_space(sc, &hop_url(v, sc, bl.hop)).map_or("private", AddressSpace::name)
        ),
    }
}

fn stage_phrase(bl: &Block, v: &Verdict, sc: &Scenario) -> String {
    let url = hop_url(v, sc, bl.hop);
    match bl.stage {
        "preflight" => format!("the preflight (OPTIONS {url})"),
        "redirect" => format!("the redirect from {url}"),
        "redirect-location" => format!("the redirect from {url}"),
        "local-network" => format!("Local Network Access, before {url} is requested"),
        _ => format!("the response from {url}"),
    }
}

/// The text after "has been blocked by CORS policy: ".
fn reason(message: &str) -> String {
    message.split_once("has been blocked by CORS policy: ").map_or(message, |(_, r)| r).to_string()
}

fn fix_kind(f: &Fix) -> &'static str {
    if f.on == "page" {
        "page"
    } else if f.header == "(status)" {
        "status"
    } else if f.value.is_empty() {
        "remove"
    } else {
        "set"
    }
}

fn fix_json(f: &Fix) -> Json {
    obj(vec![
        ("on", s(f.on)),
        ("hop", n(f.hop)),
        ("kind", s(fix_kind(f))),
        ("header", s(&f.header)),
        ("value", s(&f.value)),
        ("why", s(&f.why)),
    ])
}

fn optional(f: &Fix) -> bool {
    f.why.starts_with("optional") || f.why.starts_with("when ")
}

/// The fixes that go on one target (`page`, `preflight`, `response`), as
/// phrases. `required_only` leaves out optional ones (`Max-Age`, `Vary` when
/// the origin is echoed).
fn fix_items(fixes: &[Fix], on: &str, required_only: bool) -> Vec<String> {
    fixes
        .iter()
        .filter(|f| f.on == on && !(required_only && optional(f)))
        .map(|f| match fix_kind(f) {
            "page" => f.why.clone(),
            "status" => format!("a 2xx status such as {} (no redirect)", f.value),
            "remove" => format!("no {} header", f.header),
            _ => format!("`{}: {}`", f.header, f.value),
        })
        .collect()
}

/// Fixes as a clause, grouped by the response they go on:
/// "the preflight response: `A: b`, `C: d`; the response: `E: f`".
fn fixes_phrase(fixes: &[Fix]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (on, what) in [("page", "the page"), ("preflight", "the preflight response"), ("response", "the response")] {
        let items = fix_items(fixes, on, false);
        if !items.is_empty() {
            parts.push(format!("{what}: {}", items.join(", ")));
        }
    }
    parts.join("; ")
}

fn reasons_phrase(v: &Verdict) -> String {
    use corsguard::headers::UnsafeReason;
    let value_of = |name: &str| {
        v.request.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map_or(String::new(), |(_, x)| x.clone())
    };
    let mut budget = false;
    let mut parts = Vec::new();
    for r in &v.preflight_reasons {
        match r {
            PreflightReason::Method(m) => parts.push(format!("the method {m} is not GET, HEAD or POST")),
            PreflightReason::Header(h) => match h.reason {
                UnsafeReason::Name => parts.push(format!("{} is not a CORS-safelisted header", h.name)),
                UnsafeReason::Value if h.name == "content-type" => parts.push(format!(
                    "Content-Type {} is not application/x-www-form-urlencoded, multipart/form-data or text/plain",
                    quote(&value_of(&h.name))
                )),
                UnsafeReason::Value => {
                    parts.push(format!("the {} value {} is not CORS-safelisted", h.name, quote(&value_of(&h.name))))
                }
                UnsafeReason::TooLong => parts.push(format!("the {} value is longer than 128 bytes", h.name)),
                UnsafeReason::Budget => budget = true,
            },
        }
    }
    if budget {
        parts.push("the safelisted header values add up to more than 1024 bytes".into());
    }
    parts.join("; ")
}

fn sends_phrase(v: &Verdict, hop: usize) -> Option<String> {
    let p = v.network.iter().find(|r| r.hop == hop && r.preflight)?;
    let mut out = format!("OPTIONS {} with Origin: {}", p.url, p.origin.as_deref().unwrap_or("(none)"));
    if let Some(m) = &p.request_method {
        out.push_str(&format!(", Access-Control-Request-Method: {m}"));
    }
    if let Some(h) = &p.request_headers {
        out.push_str(&format!(", Access-Control-Request-Headers: {h}"));
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// results
// ---------------------------------------------------------------------------

fn failure_json(bl: &Block, v: &Verdict, sc: &Scenario) -> Json {
    obj(vec![
        ("hop", n(bl.hop)),
        ("stage", s(bl.stage)),
        ("error", s(bl.error.name())),
        ("explanation", s(explain_block(bl, v, sc))),
        ("reason", s(reason(&bl.message))),
        ("disallowed_headers", arr(bl.disallowed_headers.iter().map(s).collect())),
    ])
}

fn strs(items: &[String]) -> Json {
    arr(items.iter().map(s).collect())
}

fn readable_json(o: &Outcome) -> Json {
    match o {
        Outcome::Readable { hop, status, url, cors, exposed, hidden, unreadable, .. } => obj(vec![
            ("hop", n(*hop)),
            ("status", n(*status as usize)),
            ("url", s(url)),
            ("cors", b(*cors)),
            ("exposed", strs(exposed)),
            ("hidden", strs(hidden)),
            ("unreadable", strs(unreadable)),
        ]),
        _ => null(),
    }
}

fn verdict_name(o: &Outcome) -> &'static str {
    match o {
        Outcome::Readable { unreadable, .. } if !unreadable.is_empty() => "headers_hidden",
        Outcome::Readable { .. } => "readable",
        Outcome::Blocked(_) => "blocked",
        Outcome::InvalidRequest(_) => "invalid_request",
        Outcome::NetworkError(_) => "network_error",
        Outcome::Incomplete { .. } => "incomplete",
    }
}

fn outcome_fixes(o: &Outcome) -> &[Fix] {
    match o {
        Outcome::Blocked(bl) => &bl.fixes,
        Outcome::Readable { fixes, .. } => fixes,
        _ => &[],
    }
}

/// The result sentence for a decided outcome (readable, blocked, ...).
/// `nested` words it as the rest of "the response given ..." (the preflight
/// was assumed).
fn outcome_sentence(o: &Outcome, v: &Verdict, sc: &Scenario, nested: bool) -> String {
    match o {
        Outcome::Readable { hop, status, url, cors, exposed, hidden, unreadable, fixes } => {
            if !cors {
                return format!(
                    "Same-origin request: no CORS check applies, and JavaScript gets the {status} response."
                );
            }
            let from = if *hop > 0 {
                format!(" from {url} after {}", plural(*hop, "redirect", "redirects"))
            } else {
                String::new()
            };
            let lead = if unreadable.is_empty() {
                "Readable".to_string()
            } else {
                format!(
                    "Readable, but {} {} hidden",
                    unreadable.join(", "),
                    if unreadable.len() == 1 { "is" } else { "are" }
                )
            };
            let mut out = if nested {
                format!("is readable: JavaScript gets the {status} response{from}")
            } else if v.preflight_reasons.is_empty() {
                format!(
                    "{lead}: Chromium sends it without a preflight, and JavaScript gets the {status} response{from}"
                )
            } else {
                format!(
                    "{lead}: Chromium sends a preflight first ({}) and it passes, and JavaScript gets the {status} response{from}",
                    reasons_phrase(v)
                )
            };
            let names: Vec<&str> = exposed.iter().filter(|h| !unreadable.contains(h)).map(String::as_str).collect();
            if names.is_empty() {
                out.push_str("; response.headers shows no headers");
            } else {
                out.push_str(&format!("; response.headers shows {}", names.join(", ")));
            }
            if !hidden.is_empty() {
                out.push_str(&format!(" and hides {}", hidden.join(", ")));
            }
            out.push('.');
            if !unreadable.is_empty() {
                out.push_str(&format!(
                    " JavaScript cannot read {} (headers.get() returns null); fix {}.",
                    unreadable.join(", "),
                    fixes_phrase(fixes)
                ));
            }
            out
        }
        Outcome::Blocked(bl) => {
            let mut out = format!(
                "{} at {}: {}.",
                if nested { "is blocked" } else { "Blocked" },
                stage_phrase(bl, v, sc),
                explain_block(bl, v, sc)
            );
            if !nested && bl.stage == "preflight" && !v.preflight_reasons.is_empty() {
                out.push_str(&format!(" (The preflight is sent because {}.)", reasons_phrase(v)));
            }
            if !bl.fixes.is_empty() {
                out.push_str(&format!(" Fix {}.", fixes_phrase(&bl.fixes)));
            }
            out
        }
        Outcome::InvalidRequest(e) => format!("fetch() throws TypeError before sending anything: {e}"),
        Outcome::NetworkError(e) => {
            format!(
                "{}fails with TypeError: Failed to fetch, without a CORS message: {e}.",
                if nested { "" } else { "fetch() " }
            )
        }
        Outcome::Incomplete { hop, needs } => {
            format!("leads to hop {hop}, whose {needs} was not given (pass the redirect chain as hops).")
        }
    }
}

fn base_fields(v: &Verdict, sc: &Scenario) -> Vec<(&'static str, Json)> {
    let request = obj(vec![
        ("origin", s(&v.origin)),
        ("url", s(&sc.url)),
        ("method", s(&v.request.method)),
        ("credentials", s(sc.credentials.name())),
        ("cross_origin", b(v.cross_origin)),
        ("headers", arr(v.request.headers.iter().map(|(k, x)| arr(vec![s(k), s(x)])).collect())),
        (
            "dropped_headers",
            arr(v.request.dropped.iter().map(|(k, why)| obj(vec![("name", s(k)), ("why", s(*why))])).collect()),
        ),
        ("implied_content_type", opt_s(v.request.implied_content_type.clone())),
    ]);
    let reasons: Vec<Json> = v
        .preflight_reasons
        .iter()
        .map(|r| match r {
            PreflightReason::Method(m) => {
                obj(vec![("kind", s("method")), ("name", s(m)), ("why", s("not GET, HEAD or POST"))])
            }
            PreflightReason::Header(h) => {
                obj(vec![("kind", s("header")), ("name", s(&h.name)), ("why", s(h.reason.describe()))])
            }
        })
        .collect();
    let preflight = obj(vec![("needed", b(!v.preflight_reasons.is_empty())), ("reasons", arr(reasons))]);
    let network: Vec<Json> = v
        .network
        .iter()
        .map(|r| {
            obj(vec![
                ("hop", n(r.hop)),
                ("preflight", b(r.preflight)),
                ("method", s(&r.method)),
                ("url", s(&r.url)),
                ("origin", opt_s(r.origin.clone())),
                ("access_control_request_method", opt_s(r.request_method.clone())),
                ("access_control_request_headers", opt_s(r.request_headers.clone())),
                ("curl", s(curl(r, v))),
            ])
        })
        .collect();
    vec![("browser", s(BROWSER)), ("request", request), ("preflight", preflight), ("network", arr(network))]
}

fn steps_json(v: &Verdict) -> Json {
    arr(v
        .steps
        .iter()
        .map(|st| obj(vec![("hop", n(st.hop)), ("step", s(st.name)), ("ok", b(st.passed)), ("detail", s(&st.detail))]))
        .collect())
}

fn cache_json(v: &Verdict) -> Json {
    use corsguard::headers::MaxAgeSource;
    arr(v
        .cache
        .iter()
        .map(|c| {
            let why = match c.max_age.source {
                MaxAgeSource::Default => "no Access-Control-Max-Age: Chromium's default",
                MaxAgeSource::Unparsable => "Access-Control-Max-Age is not an integer: Chromium's default",
                MaxAgeSource::Negative => "negative Access-Control-Max-Age: not cached",
                MaxAgeSource::Capped => "capped at Chromium's 2-hour maximum",
                MaxAgeSource::Given => "Access-Control-Max-Age as given",
            };
            obj(vec![("hop", n(c.hop)), ("seconds", n(c.max_age.seconds as usize)), ("why", s(why))])
        })
        .collect())
}

fn finish(
    verdict: &str,
    summary_parts: Vec<String>,
    mut fields: Vec<(&'static str, Json)>,
    notes: Vec<String>,
) -> ToolResult {
    let mut summary = summary_parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ");
    for note in &notes {
        summary.push_str(" Note: ");
        summary.push_str(note);
        if !note.ends_with('.') {
            summary.push('.');
        }
    }
    fields.insert(0, ("verdict", s(verdict)));
    fields.push(("notes", strs(&notes)));
    ToolResult::ok(summary, obj(fields))
}

/// `sc` answered at its first URL with exactly the headers `fixes` set, and
/// the Local Network Access permission granted if a page fix asks for it:
/// the verdict, when it is readable. Its `network` is every request Chromium
/// sends once the server answers as required.
fn as_required(sc: &Scenario, fixes: &[Fix]) -> Option<Verdict> {
    let set = |on: &str| -> Vec<(String, String)> {
        fixes
            .iter()
            .filter(|f| f.on == on && fix_kind(f) == "set")
            .map(|f| (f.header.clone(), f.value.clone()))
            .collect()
    };
    let mut probe = sc.clone();
    probe.hops = vec![Hop {
        preflight: Some(Exchange { status: 204, headers: set("preflight") }),
        response: Some(Exchange { status: 200, headers: set("response") }),
    }];
    if fixes.iter().any(|f| f.on == "page") {
        probe.local_network = Permission::Granted;
    }
    let v = corsguard::evaluate(&probe);
    matches!(v.outcome, Outcome::Readable { .. }).then_some(v)
}

/// The server's answers this request needs, when none were given.
fn requirements_result(sc: &Scenario, mut notes: Vec<String>) -> ToolResult {
    // requirements() fails only for a request fetch() refuses: evaluate says why.
    let Ok((fixes, v)) = corsguard::requirements(sc) else {
        return decided_result(sc, &corsguard::evaluate(sc), notes);
    };
    let mut parts = Vec::new();
    if !v.cross_origin {
        parts.push(format!(
            "Same-origin request (the page's origin {} serves {}): no CORS check applies, so the server needs no CORS headers.",
            v.origin, sc.url
        ));
    } else {
        match sends_phrase(&v, 0) {
            Some(sends) => {
                parts.push(format!("Chromium sends a preflight first ({}): {sends}.", reasons_phrase(&v)));
            }
            None => parts.push(format!(
                "Chromium sends {} {} without a preflight (the method and headers are CORS-safelisted), with Origin: {}.",
                v.request.method, sc.url, v.origin
            )),
        }
        let mut need = Vec::new();
        for (on, what) in [("preflight", "the preflight"), ("response", "the response")] {
            let items = fix_items(&fixes, on, true);
            if !items.is_empty() {
                need.push(format!("{what} with {}", items.join(", ")));
            }
        }
        let page = fix_items(&fixes, "page", true);
        if !page.is_empty() {
            parts.push(format!("First, {}.", page.join("; ")));
        }
        if !need.is_empty() {
            parts.push(format!("For JavaScript to read the response, the server must answer {}.", need.join("; and ")));
        }
    }
    notes.extend(v.notes.iter().map(|x| x.text.clone()));
    // Show the request itself after the preflight, as it goes out once the
    // server answers as required.
    let mut shown = v.clone();
    if let Some(ok) = as_required(sc, &fixes) {
        shown.network = ok.network;
    }
    let mut fields = base_fields(&shown, sc);
    fields.extend([
        ("steps", arr(Vec::new())),
        ("failure", null()),
        ("console", null()),
        ("error", null()),
        ("readable", null()),
        ("needs", null()),
        ("fixes", arr(fixes.iter().map(fix_json).collect())),
        ("after_preflight", null()),
        ("preflight_cache", arr(Vec::new())),
    ]);
    finish("requirements", parts, fields, notes)
}

/// The verdict for a scenario with responses.
fn decided_result(sc: &Scenario, v: &Verdict, mut notes: Vec<String>) -> ToolResult {
    let mut parts = Vec::new();
    let mut fixes: Vec<Fix> = outcome_fixes(&v.outcome).to_vec();
    let mut needs = null();
    let mut after = null();
    let mut shown_network = None;
    match &v.outcome {
        Outcome::Incomplete { hop, needs: what } => {
            needs = obj(vec![("hop", n(*hop)), ("response", s(*what))]);
            let required =
                if *hop == 0 { corsguard::requirements(sc).map(|(f, _)| f).unwrap_or_default() } else { Vec::new() };
            // What the missing answer must contain.
            fixes = required.iter().filter(|f| f.on == *what).cloned().collect();
            if *hop == 0 && *what == "preflight" {
                let sends = sends_phrase(v, *hop).unwrap_or_default();
                parts.push(format!(
                    "Chromium sends a preflight first ({}): {sends}. No answer to it was given: pass preflight_response_headers (the curl command in network prints the live server's).",
                    reasons_phrase(v)
                ));
            }
            if *hop == 0 && *what == "preflight" {
                parts.push(format!("The answer must have {}.", fix_items(&fixes, "preflight", true).join(", ")));
                let given = sc.hops.first().and_then(|h| h.response.clone());
                if let Some(response) = given {
                    // The given response, once a preflight with the fixes passes.
                    let mut probe = sc.clone();
                    let headers: Vec<(String, String)> = fixes
                        .iter()
                        .filter(|f| fix_kind(f) == "set")
                        .map(|f| (f.header.clone(), f.value.clone()))
                        .collect();
                    probe.hops[0] =
                        Hop { preflight: Some(Exchange { status: 204, headers }), response: Some(response) };
                    let v2 = corsguard::evaluate(&probe);
                    let sentence = outcome_sentence(&v2.outcome, &v2, &probe, true);
                    parts.push(format!("With such a preflight, the response given {sentence}"));
                    after = obj(vec![
                        ("verdict", s(verdict_name(&v2.outcome))),
                        ("failure", v2.blocked().map_or(null(), |bl| failure_json(bl, &v2, &probe))),
                        ("console", opt_s(v2.console().map(String::from))),
                        ("readable", readable_json(&v2.outcome)),
                        ("fixes", arr(outcome_fixes(&v2.outcome).iter().map(fix_json).collect())),
                    ]);
                    shown_network = Some(v2.network);
                } else {
                    shown_network = as_required(sc, &required).map(|ok| ok.network);
                }
            } else if *hop == 0 {
                parts.push(format!(
                    "The preflight passes; no response was given: pass response_headers. For JavaScript to read it, the response must have {}.",
                    fix_items(&fixes, "response", true).join(", ")
                ));
            } else {
                let prev = sc.hops.get(hop - 1).and_then(|h| h.response.as_ref()).map_or(0, |e| e.status);
                parts.push(format!(
                    "The {prev} response at hop {} redirects to {}; give that URL's {what} as hops[{hop}].{what} to go on (the request's origin there is {}).",
                    hop - 1,
                    hop_url(v, sc, *hop),
                    hop_origin(v, *hop)
                ));
            }
        }
        o => parts.push(outcome_sentence(o, v, sc, false)),
    }
    notes.extend(v.notes.iter().map(|x| x.text.clone()));
    let verdict = verdict_name(&v.outcome);
    let mut shown = v.clone();
    if let Some(net) = shown_network {
        shown.network = net;
    }
    let mut fields = base_fields(&shown, sc);
    fields.extend([
        ("steps", steps_json(v)),
        ("failure", v.blocked().map_or(null(), |bl| failure_json(bl, v, sc))),
        ("console", opt_s(v.console().map(String::from))),
        (
            "error",
            match &v.outcome {
                Outcome::InvalidRequest(e) | Outcome::NetworkError(e) => s(e),
                _ => null(),
            },
        ),
        ("readable", readable_json(&v.outcome)),
        ("needs", needs),
        ("fixes", arr(fixes.iter().map(fix_json).collect())),
        ("after_preflight", after),
        ("preflight_cache", cache_json(v)),
    ]);
    finish(verdict, parts, fields, notes)
}

fn cors_handler(args: &Json) -> ToolResult {
    let (sc, notes) = match scenario(args) {
        Ok(x) => x,
        Err(e) => return ToolResult::error(e),
    };
    if sc.hops.is_empty() {
        requirements_result(&sc, notes)
    } else {
        decided_result(&sc, &corsguard::evaluate(&sc), notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lines() {
        assert_eq!(status_line("HTTP/1.1 204 No Content"), Some(204));
        assert_eq!(status_line("HTTP/2 200"), Some(200));
        assert_eq!(status_line(":status: 404"), Some(404));
        assert_eq!(status_line("HTTP/1.1 2040"), None);
        assert_eq!(status_line("Content-Type: x"), None);
        assert!(request_line("PUT /v1/items HTTP/1.1"));
        assert!(!request_line("Content-Type: text/plain"));
    }

    #[test]
    fn header_text() {
        let mut notes = Vec::new();
        let (h, st) = parse_header_text(
            "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nVary:Origin\r\n\r\nbody: no",
            "x",
            &mut notes,
        )
        .unwrap();
        assert_eq!(st, Some(204));
        assert_eq!(h, vec![("Access-Control-Allow-Origin".into(), "*".into()), ("Vary".into(), "Origin".into())]);
        assert!(parse_header_text("Foo bar", "x", &mut notes).unwrap_err().contains("line 1"));
        assert!(parse_header_text("A: b\n c", "x", &mut notes).unwrap_err().contains("folded"));
        assert!(
            parse_header_text("HTTP/1.1 200 OK\nA: b\nHTTP/1.1 200 OK\n", "x", &mut notes)
                .unwrap_err()
                .contains("second status")
        );
        let (h, _) =
            parse_header_text(":method: PUT\n:path: /x\ncontent-type: application/json\n", "r", &mut notes).unwrap();
        assert_eq!(h.len(), 1);
        assert!(notes.last().unwrap().contains(":method, :path"));
    }

    #[test]
    fn quoting() {
        assert_eq!(sh_quote("https://a.example/x"), "https://a.example/x");
        assert_eq!(sh_quote("https://a.example/x?y=1"), "'https://a.example/x?y=1'");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
        assert_eq!(sh_quote("a b"), "'a b'");
    }
}
