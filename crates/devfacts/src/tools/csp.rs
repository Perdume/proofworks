//! Content-Security-Policy: what Chromium does with a page's policy.
//!
//! - `csp_check`: for each thing the page does (load a script, stylesheet,
//!   image, font, `fetch()`, frame, worker, ...; run inline code, an event
//!   handler or a `javascript:` URL; `eval()`; WebAssembly; be framed), whether
//!   Chromium allows it under every policy, the directive that decided after
//!   fallback (`script-src-elem` → `script-src` → `default-src`) and why, the
//!   exact console message of each violation and the error JavaScript sees,
//!   and the smallest change that allows it (a source, a nonce, a hash),
//!   re-checked before it is offered; and the policies' lint.
//!
//! Engine: `cspguard` (Chromium 158's CSP checks, compared with Chromium itself
//! on 6,750 recorded cases on every gate run). The console messages and
//! JavaScript errors are compared with the ones Chromium printed for the same
//! cases (`tests/csp_oracle.rs`).

use crate::val::{arr, b, get, get_array, get_bool, get_str, n, null, obj, opt_s, plural, s};
use cspguard::hash::{Algorithm, source_expression};
use cspguard::lint::{self, Severity};
use cspguard::policy::{Delivery, Disposition, Policy};
use cspguard::source::{HostSource, PortPattern};
use cspguard::{
    Destination, DirectiveName, EvalKind, Inline, InlineKind, Page, PolicyVerdict, Reason, Request, Url, Verdict,
};
use mcpserve::{Json, Tool, ToolResult};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![csp_check()]
}

/// The browser whose behaviour the answers follow: the Chromium release
/// cspguard's oracle record was taken from.
pub const BROWSER: &str = "Chromium 158";
/// Most things to check in one call.
pub const MAX_LOADS: usize = 100;
/// Most policy strings (header values, `<meta>` contents) in one call.
pub const MAX_POLICIES: usize = 50;
/// Longest policy text (one string), in bytes.
pub const MAX_POLICY_TEXT: usize = 65_536;
/// Longest URL or inline code, in bytes.
pub const MAX_TEXT: usize = 65_536;
/// Most frame ancestors.
pub const MAX_ANCESTORS: usize = 20;
/// Most loads named in the summary sentence.
const MAX_NAMED: usize = 4;

/// The `type` names of the input, in the order the schema lists them.
pub const TYPES: [&str; 23] = [
    "script",
    "style",
    "img",
    "font",
    "connect",
    "media",
    "object",
    "frame",
    "fencedframe",
    "worker",
    "manifest",
    "base",
    "form",
    "inline-script",
    "inline-style",
    "script-attr",
    "style-attr",
    "javascript-url",
    "speculationrules",
    "eval",
    "wasm",
    "trusted-eval",
    "framed",
];

fn csp_check() -> Tool {
    let types = TYPES.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(",");
    let policy_value = |what: &str| {
        format!(
            r#"{{"description":"{what}","anyOf":[{{"type":"string","maxLength":{MAX_POLICY_TEXT}}},{{"type":"array","maxItems":{MAX_POLICIES},"items":{{"type":"string","maxLength":{MAX_POLICY_TEXT}}}}}]}}"#
        )
    };
    let policy = policy_value(
        "Content-Security-Policy header value(s), enforced: `default-src 'self'; script-src 'self' https://cdn.example`. A string may also be response header text (`Name: value` lines as curl -i or DevTools print them): then every Content-Security-Policy and Content-Security-Policy-Report-Only line in it is used and other headers are skipped. Several values, or commas inside one, are several policies; a load must pass all of them.",
    );
    let report_only =
        policy_value("Content-Security-Policy-Report-Only header value(s): checked and reported, never blocking.");
    let meta = policy_value(
        "The content of <meta http-equiv=Content-Security-Policy> element(s), or the whole element. Enforced; frame-ancestors, report-uri and sandbox are ignored there.",
    );
    let input = format!(
        r#"{{"type":"object","properties":{{
"page_url":{{"type":"string","minLength":1,"maxLength":{MAX_TEXT},"description":"The URL of the page the policy protects: 'self' is its origin, upgrade-insecure-requests applies to it, and relative load URLs resolve against it."}},
"policy":{policy},
"report_only":{report_only},
"meta":{meta},
"loads":{{"type":"array","maxItems":{MAX_LOADS},"description":"What the page does, each checked against every policy. Leave out to only parse and lint the policies.","items":{{"type":"object","properties":{{
"type":{{"type":"string","enum":[{types}],"description":"A request: script (<script src>, import), style (<link rel=stylesheet>, @import), img, font, connect (fetch, XMLHttpRequest, WebSocket, EventSource, sendBeacon), media (<audio>, <video>), object (<object>, <embed>), frame (<iframe>), fencedframe, worker (Worker, SharedWorker, service worker), manifest, base (<base href>), form (a form submission's action). Inline code: inline-script (<script>...</script>), inline-style (<style>), script-attr (an event handler attribute such as onclick), style-attr (a style=\"...\" attribute), javascript-url (a javascript: link), speculationrules. eval (eval, new Function, setTimeout with a string), wasm (WebAssembly.compile and instantiate), trusted-eval (eval of a Trusted Types TrustedScript). framed: this page inside another site's frame (frame-ancestors)."}},
"url":{{"type":"string","maxLength":{MAX_TEXT},"description":"Requests: the URL, absolute or relative to page_url. framed: the URL of the page that embeds this one."}},
"redirect_to":{{"type":"string","maxLength":{MAX_TEXT},"description":"Requests: the URL the response redirects to; Chromium checks it again, ignoring source paths."}},
"ancestors":{{"type":"array","maxItems":{MAX_ANCESTORS},"items":{{"type":"string","maxLength":{MAX_TEXT}}},"description":"framed: every embedding page, the parent first, then its parent, up to the top (instead of url)."}},
"content":{{"type":"string","maxLength":{MAX_TEXT},"description":"Inline code: the element's text, the attribute's value, or the javascript: URL. Hashes are computed from it, byte for byte (whitespace included)."}},
"nonce":{{"type":"string","maxLength":1024,"description":"The element's nonce attribute (<script>, <style>, <link rel=stylesheet>)."}},
"integrity":{{"type":"string","maxLength":4096,"description":"The script's integrity attribute (sha256-..., sha384-..., sha512-...)."}},
"dynamic":{{"type":"boolean","description":"Scripts: inserted by another script (document.createElement + append) instead of written in the HTML; 'strict-dynamic' trusts only these. Default false."}},
"via":{{"type":"string","enum":["fetch","xhr","eventsource","beacon"],"description":"connect to an http(s) URL: the API that makes the request. fetch() (the default) and sendBeacon() check the URL as written before upgrade-insecure-requests rewrites it, and again after; XMLHttpRequest and EventSource only after. A ws: or wss: URL is a WebSocket."}},
"mime":{{"type":"string","maxLength":256,"description":"object: its type attribute (or else the Content-Type the URL serves). Declared as an image (PNG, GIF, JPEG, WebP, AVIF, BMP, ICO), the element draws it; anything else but a plugin type such as application/pdf (HTML, SVG, text) is a document in a nested frame, which frame-src must allow too, and so is, in an <object>, a data: URL declared as an image that holds no image. Default: a data: URL's own type, else the type of the URL's file extension, else a document."}}
}},"required":["type"],"additionalProperties":false}}}}
}},"required":["page_url"],"additionalProperties":false}}"#
    );
    let check = r#"{"type":"object","properties":{"step":{"type":"string","enum":["main","as-written","redirect","nested-frame","nested-frame-redirect"],"description":"Which check: main (the request, or the one check of inline code, eval or framing; under upgrade-insecure-requests enforced policies check the upgraded URL and report-only ones the URL as written, and a frame that goes ahead is checked against report-only policies again with the upgraded URL); as-written (fetch() and sendBeacon() first check every policy against the URL as written, before upgrade-insecure-requests rewrites it, then main checks the enforced ones with the upgraded URL); redirect (the redirect target); nested-frame (an object's document loads in a nested frame, checked against frame-src) and nested-frame-redirect."},"url":{"type":["string","null"],"description":"The URL this check is for: as written, after upgrade-insecure-requests, or the redirect's."},"policy":{"type":"integer","description":"The policy, counted from 1 in the order of policies."},"disposition":{"type":"string","enum":["enforce","report"]},"directive":{"type":["string","null"],"description":"The directive of this policy that decided, after fallback; null when none applies."},"directive_text":{"type":["string","null"],"description":"That directive as written in the policy."},"fallback":{"type":"boolean","description":"The directive is a fallback for the effective directive, which the policy does not set."},"decision":{"type":"string","enum":["allowed","blocked","reported"],"description":"reported: a report-only policy's violation, which does not block."},"reason":{"type":"string","description":"cspguard's reason code: no-directive, star, self, source, nonce, hash, integrity, strict-dynamic, strict-dynamic-worker, unsafe-inline, unsafe-eval, trusted-types-eval, about-url, no-match, strict-dynamic-ignores-hosts, inline-blocked, eval-blocked, trusted-types-sink, wasm-blocked."},"explanation":{"type":"string"},"console":{"type":["string","null"],"description":"A violation: the message Chromium prints in the console, exactly (null where Chromium prints none, or where this tool does not know its wording)."}},"required":["step","url","policy","disposition","directive","directive_text","fallback","decision","reason","explanation","console"],"additionalProperties":false}"#;
    let fix = r#"{"type":"object","properties":{"policy":{"type":"integer"},"enforced":{"type":"boolean","description":"false: the policy is report-only; the change only stops the report."},"kind":{"type":"string","enum":["policy","markup","code"],"description":"policy: change the policy as shown; markup: change the element (a nonce attribute); code: change how the page's code does it."},"edits":{"type":"array","description":"The directives to change: a directive the policy has, or one it adds for the type (starting from the sources of the directive it fell back to, so that other types keep what they had).","items":{"type":"object","properties":{"directive":{"type":"string"},"add":{"type":"array","items":{"type":"string"},"description":"Source expressions to add."},"directive_after":{"type":"string","description":"The directive as it should read."}},"required":["directive","add","directive_after"],"additionalProperties":false}},"policy_after":{"type":["string","null"],"description":"The whole policy (this one policy of the header) with the change."},"markup":{"type":["string","null"]},"load_after":{"type":["object","null"],"description":"markup and code fixes: the load's arguments that change, to check it again.","properties":{"nonce":{"type":"string"},"dynamic":{"type":"boolean"},"type":{"type":"string"},"url":{"type":"string"}},"additionalProperties":false},"why":{"type":"string"}},"required":["policy","enforced","kind","edits","policy_after","markup","load_after","why"],"additionalProperties":false}"#;
    let output = format!(
        r#"{{"type":"object","properties":{{
"browser":{{"type":"string"}},
"page":{{"type":"object","properties":{{"url":{{"type":"string"}},"self":{{"type":"string","description":"The origin 'self' stands for."}}}},"required":["url","self"],"additionalProperties":false}},
"policies":{{"type":"array","description":"The policies as Chromium splits them (each comma-separated piece of a header is a policy of its own), with the directives it kept.","items":{{"type":"object","properties":{{"policy":{{"type":"integer"}},"disposition":{{"type":"string","enum":["enforce","report"]}},"delivery":{{"type":"string","enum":["header","meta"]}},"text":{{"type":"string"}},"directives":{{"type":"array","items":{{"type":"string"}}}}}},"required":["policy","disposition","delivery","text","directives"],"additionalProperties":false}}}},
"results":{{"type":"array","description":"One per load, in order.","items":{{"type":"object","properties":{{
"type":{{"type":"string"}},
"target":{{"type":"string","description":"The resolved URL, the code (shortened), the ancestors, or empty."}},
"allowed":{{"type":"boolean","description":"No enforced policy blocks it (redirect included)."}},
"verdict":{{"type":"string","enum":["allowed","reported","blocked"],"description":"reported: allowed, but a report-only policy reports it."}},
"effective_directive":{{"type":"string","description":"The directive the check is for (securitypolicyviolation's effectiveDirective)."}},
"upgraded_url":{{"type":["string","null"],"description":"The URL upgrade-insecure-requests turned http: or ws: into."}},
"hash":{{"type":["string","null"],"description":"Inline code: the sha256 hash-source of content."}},
"checks":{{"type":"array","items":{check}}},
"error":{{"type":["string","null"],"description":"What the page's JavaScript gets: eval()'s EvalError, WebAssembly's CompileError, or the message fetch() logs for a blocked http(s) connect."}},
"fixes":{{"type":"array","description":"Blocked or reported: one change per policy that does not allow it; with all of them it is allowed (each was re-checked).","items":{fix}}},
"alternatives":{{"type":"array","description":"Other changes that also work, each in place of the fix for the same policy (re-checked too).","items":{fix}}}
}},"required":["type","target","allowed","verdict","effective_directive","upgraded_url","hash","checks","error","fixes","alternatives"],"additionalProperties":false}}}},
"lint":{{"type":"array","description":"What the policies do not do as written: dropped directives and sources, ignored keywords, risky ones.","items":{{"type":"object","properties":{{"rule":{{"type":"string"}},"severity":{{"type":"string","enum":["low","medium"]}},"policy":{{"type":["integer","null"]}},"directive":{{"type":["string","null"]}},"message":{{"type":"string"}}}},"required":["rule","severity","policy","directive","message"],"additionalProperties":false}}}},
"notes":{{"type":"array","items":{{"type":"string"}}}}
}},"required":["browser","page","policies","results","lint","notes"],"additionalProperties":false}}"#
    );
    Tool::new(
        "csp_check",
        "Whether a Content-Security-Policy lets the page load or run something, and the fix",
        "Decides what Chrome does under a Content-Security-Policy, the way Chromium does it (checked against Chromium itself): for each script, stylesheet, image, font, fetch()/WebSocket, frame, worker, form, <base>, inline script or style, event handler, javascript: URL, eval(), WebAssembly or framing by another site, whether it is allowed, which directive decided after fallback and why, the exact console message (\"Loading the script '...' violates the following Content Security Policy directive...\"), and the smallest change that allows it: a source, a nonce, or the sha256 hash of the inline code, re-checked before it is offered. Also lints the policy (dropped directives, ignored keywords). Call it for \"Refused to load\"/\"violates the following Content Security Policy directive\" errors, before writing or tightening a CSP header, or to check that a policy allows a third-party widget, instead of reasoning it out: script-src-elem and worker-src fall back in non-obvious chains, 'unsafe-inline' is ignored once a nonce or hash is present, 'strict-dynamic' turns host-sources and 'self' off, * does not match data: or blob:, hashes do not cover event handlers without 'unsafe-hashes', default-src does not cover base-uri, form-action or frame-ancestors, and several policies must all allow a load. Nothing is fetched.",
        &input,
        csp_handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---------------------------------------------------------------------------
// arguments
// ---------------------------------------------------------------------------

/// What a load is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// A request.
    Request(Destination),
    /// Inline code.
    Inline(InlineKind),
    /// eval / WebAssembly.
    Eval(EvalKind),
    /// This page in a frame.
    Framed,
}

/// The `type` name.
pub fn what(t: &str) -> Option<What> {
    if t == "framed" {
        return Some(What::Framed);
    }
    if let Some(d) = Destination::ALL.iter().copied().find(|d| d.name() == t) {
        return Some(What::Request(d));
    }
    for k in [
        InlineKind::Script,
        InlineKind::Style,
        InlineKind::ScriptAttribute,
        InlineKind::StyleAttribute,
        InlineKind::Navigation,
        InlineKind::SpeculationRules,
    ] {
        if k.name() == t {
            return Some(What::Inline(k));
        }
    }
    Some(What::Eval(match t {
        "eval" => EvalKind::Eval,
        "wasm" => EvalKind::Wasm,
        "trusted-eval" => EvalKind::TrustedScript,
        _ => return None,
    }))
}

/// One thing the page does.
#[derive(Clone, Debug)]
pub struct Load {
    /// The `type` name.
    pub type_name: String,
    /// What it is.
    pub what: What,
    /// Requests: the resolved URL.
    pub url: Option<Url>,
    /// Requests: where the response redirects to.
    pub redirect: Option<Url>,
    /// framed: the embedding pages, parent first.
    pub ancestors: Vec<Url>,
    /// Inline code as the browser hashes it (a javascript: URL whole).
    pub content: String,
    /// Whether `content` was given.
    pub content_given: bool,
    /// The element's nonce.
    pub nonce: String,
    /// The script's integrity attribute.
    pub integrity: String,
    /// Inserted by script.
    pub dynamic: bool,
    /// object: the type of what it shows (empty: not given).
    pub mime: String,
    /// connect: the API that makes the request.
    pub via: Via,
}

/// The API a `connect` load uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    /// `fetch()`.
    Fetch,
    /// `XMLHttpRequest`.
    Xhr,
    /// `EventSource`.
    EventSource,
    /// `navigator.sendBeacon()`.
    Beacon,
}

impl Via {
    /// The `via` argument.
    pub fn parse(t: &str) -> Option<Via> {
        Some(match t {
            "fetch" => Via::Fetch,
            "xhr" => Via::Xhr,
            "eventsource" => Via::EventSource,
            "beacon" => Via::Beacon,
            _ => return None,
        })
    }
}

/// `<meta http-equiv="Content-Security-Policy" content="...">` -> the
/// content, with the five HTML entities decoded; anything else as given.
fn meta_content(text: &str) -> String {
    let t = text.trim();
    if !t.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("<meta")) {
        return text.to_string();
    }
    // The attribute named content (not the word in http-equiv's value): a
    // whitespace before it and `=` after it, outside quotes.
    let bytes = t.as_bytes();
    let lower = t.to_ascii_lowercase();
    let mut quote: Option<u8> = None;
    let mut found = None;
    for (k, &c) in bytes.iter().enumerate() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == b'"' || c == b'\'' => quote = Some(c),
            None if k > 0
                && bytes[k - 1].is_ascii_whitespace()
                && lower[k..].starts_with("content")
                && t[k + 7..].trim_start().starts_with('=') =>
            {
                found = Some(k);
                break;
            }
            None => {}
        }
    }
    let Some(k) = found else {
        return text.to_string();
    };
    let rest = t[k + 7..].trim_start()[1..].trim_start();
    let value = match rest.chars().next() {
        Some(q @ ('"' | '\'')) => rest[1..].split(q).next().unwrap_or(""),
        _ => rest.split(|c: char| c.is_ascii_whitespace() || c == '>').next().unwrap_or(""),
    };
    value
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The header lines of a policy argument: `None` when the text is a bare
/// policy value, else `(disposition, value)` per Content-Security-Policy line.
fn header_lines(text: &str) -> Option<Vec<(Disposition, String)>> {
    let mut out = Vec::new();
    let mut header_text = false;
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.eq_ignore_ascii_case("content-security-policy") {
            out.push((Disposition::Enforce, value.trim().to_string()));
            header_text = true;
        } else if name.eq_ignore_ascii_case("content-security-policy-report-only") {
            out.push((Disposition::Report, value.trim().to_string()));
            header_text = true;
        }
    }
    header_text.then_some(out)
}

fn strings_arg(args: &Json, key: &str) -> Vec<String> {
    match get(args, key) {
        Some(Json::String(t)) => vec![t.clone()],
        Some(Json::Array(items)) => {
            items.iter().filter_map(|v| if let Json::String(t) = v { Some(t.clone()) } else { None }).collect()
        }
        _ => Vec::new(),
    }
}

fn parse_url(text: &str, what: &str) -> Result<Url, String> {
    Url::parse(text.trim()).map_err(|e| format!("{what} {text:?}: {e} (an absolute URL such as https://shop.example/)"))
}

fn join(base: &Url, text: &str, what: &str) -> Result<Url, String> {
    Url::join(base, text.trim()).map_err(|e| format!("{what} {text:?}: {e}"))
}

/// The page with its policies, the loads, and remarks about the arguments.
pub fn setup(args: &Json) -> Result<(Page, Vec<Load>, Vec<String>), String> {
    let mut notes = Vec::new();
    let page_text = get_str(args, "page_url").unwrap_or_default();
    let page_url = parse_url(page_text, "page_url")?;
    let mut page = Page::new(page_url.clone());
    let mut given = 0;
    for text in strings_arg(args, "policy") {
        given += 1;
        match header_lines(&text) {
            Some(lines) => {
                if lines.is_empty() {
                    notes.push("policy: the header text has no Content-Security-Policy line.".into());
                }
                for (d, v) in lines {
                    page = if d == Disposition::Enforce { page.header(&v) } else { page.report_only(&v) };
                }
            }
            None => page = page.header(&text),
        }
    }
    for text in strings_arg(args, "report_only") {
        given += 1;
        match header_lines(&text) {
            Some(lines) => {
                for (_, v) in lines {
                    page = page.report_only(&v);
                }
            }
            None => page = page.report_only(&text),
        }
    }
    for text in strings_arg(args, "meta") {
        given += 1;
        page = page.meta(&meta_content(&text));
    }
    if given == 0 {
        return Err("give the policy: policy (Content-Security-Policy header values), report_only or meta".into());
    }
    if given > MAX_POLICIES {
        return Err(format!("at most {MAX_POLICIES} policy strings"));
    }
    if page.policies.is_empty() {
        notes.push("No policy: nothing is restricted.".into());
    }
    let mut loads = Vec::new();
    for (i, item) in get_array(args, "loads").iter().enumerate() {
        let at = format!("loads[{i}]");
        let type_name = get_str(item, "type").unwrap_or_default();
        let w = what(type_name).ok_or_else(|| format!("{at}: unknown type {type_name:?}"))?;
        let url_arg = get_str(item, "url");
        let mut load = Load {
            type_name: type_name.to_string(),
            what: w,
            url: None,
            redirect: None,
            ancestors: Vec::new(),
            content: String::new(),
            content_given: false,
            nonce: get_str(item, "nonce").unwrap_or_default().to_string(),
            integrity: get_str(item, "integrity").unwrap_or_default().to_string(),
            dynamic: get_bool(item, "dynamic").unwrap_or(false),
            mime: get_str(item, "mime").unwrap_or_default().to_string(),
            via: Via::Fetch,
        };
        let mut unused: Vec<&str> = Vec::new();
        let has = |k: &str| get(item, k).is_some();
        match w {
            What::Request(d) => {
                let u = url_arg.ok_or_else(|| format!("{at}: {type_name} needs url"))?;
                load.url = Some(join(&page_url, u, &format!("{at}.url"))?);
                if let Some(r) = get_str(item, "redirect_to") {
                    if d == Destination::BaseUri {
                        return Err(format!("{at}: <base href> does not redirect; leave redirect_to out"));
                    }
                    load.redirect = Some(join(load.url.as_ref().unwrap(), r, &format!("{at}.redirect_to"))?);
                }
                for k in ["content", "ancestors"] {
                    if has(k) {
                        unused.push(k);
                    }
                }
                if !matches!(d, Destination::Script | Destination::Style) && has("nonce") {
                    unused.push("nonce");
                }
                if d != Destination::Script {
                    for k in ["integrity", "dynamic"] {
                        if has(k) {
                            unused.push(k);
                        }
                    }
                }
                if d != Destination::Object && has("mime") {
                    unused.push("mime");
                }
                if let Some(v) = get_str(item, "via") {
                    let u = load.url.as_ref().unwrap();
                    if d != Destination::Connect || !matches!(u.scheme(), "http" | "https") {
                        unused.push("via");
                    } else {
                        load.via = Via::parse(v)
                            .ok_or_else(|| format!("{at}.via: {v:?} is not fetch, xhr, eventsource or beacon"))?;
                    }
                }
            }
            What::Inline(k) => {
                if let Some(c) = get_str(item, "content") {
                    load.content_given = true;
                    load.content = if k == InlineKind::Navigation
                        && !c.get(..11).is_some_and(|p| p.eq_ignore_ascii_case("javascript:"))
                    {
                        format!("javascript:{c}")
                    } else {
                        c.to_string()
                    };
                }
                for key in ["url", "redirect_to", "ancestors", "integrity", "mime", "via"] {
                    if has(key) {
                        unused.push(key);
                    }
                }
                if !k.takes_nonce() && has("nonce") {
                    unused.push("nonce");
                }
                if !matches!(k, InlineKind::Script | InlineKind::SpeculationRules) && has("dynamic") {
                    unused.push("dynamic");
                }
            }
            What::Eval(_) => {
                for key in
                    ["url", "redirect_to", "ancestors", "content", "nonce", "integrity", "dynamic", "mime", "via"]
                {
                    if has(key) {
                        unused.push(key);
                    }
                }
            }
            What::Framed => {
                let list = get_array(item, "ancestors");
                if !list.is_empty() {
                    if url_arg.is_some() {
                        return Err(format!("{at}: give either url (the parent) or ancestors, not both"));
                    }
                    for (j, a) in list.iter().enumerate() {
                        if let Json::String(t) = a {
                            load.ancestors.push(parse_url(t, &format!("{at}.ancestors[{j}]"))?);
                        }
                    }
                } else {
                    let u =
                        url_arg.ok_or_else(|| format!("{at}: framed needs url (the embedding page) or ancestors"))?;
                    load.ancestors.push(parse_url(u, &format!("{at}.url"))?);
                }
                for key in ["redirect_to", "content", "nonce", "integrity", "dynamic", "mime", "via"] {
                    if has(key) {
                        unused.push(key);
                    }
                }
            }
        }
        if !unused.is_empty() {
            notes.push(format!("{at}: {type_name} does not use {}; ignored.", unused.join(", ")));
        }
        if matches!(w, What::Inline(_)) && !load.content_given {
            notes.push(format!(
                "{at}: no content, so hashes in the policy were compared with the hash of empty code; give content to check them and to get its hash."
            ));
        }
        loads.push(load);
    }
    Ok((page, loads, notes))
}

// ---------------------------------------------------------------------------
// checks
// ---------------------------------------------------------------------------

/// One check the browser makes for a load: the request, its redirect, or the
/// one check of inline code, eval or framing.
#[derive(Clone, Debug)]
pub struct Step {
    /// Which check it is.
    pub kind: StepKind,
    /// What the browser checks it as (an object's document is a frame).
    pub what: What,
    /// The URL checked (requests).
    pub url: Option<Url>,
    /// The decision.
    pub verdict: Verdict,
}

/// Which of a load's checks a step is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// The check of the URL as written, before upgrade-insecure-requests,
    /// that fetch(), sendBeacon() and media elements make first.
    AsWritten,
    /// The request (after any upgrade), or the one check of inline code,
    /// eval or framing.
    Main,
    /// The request after a redirect.
    Redirect,
    /// An object's document, which loads in a nested frame.
    Nested,
    /// That frame after a redirect.
    NestedRedirect,
}

impl StepKind {
    /// The name in the result.
    pub fn name(self) -> &'static str {
        match self {
            StepKind::AsWritten => "as-written",
            StepKind::Main => "main",
            StepKind::Redirect => "redirect",
            StepKind::Nested => "nested-frame",
            StepKind::NestedRedirect => "nested-frame-redirect",
        }
    }
}

/// Every check Chromium makes for `load` on `page`, in order. A redirect is
/// checked only when the request was allowed.
pub fn run(page: &Page, load: &Load) -> Vec<Step> {
    match load.what {
        What::Request(d) => {
            let url = load.url.as_ref().expect("requests have a URL");
            let req = Request {
                destination: d,
                url,
                nonce: &load.nonce,
                integrity: &load.integrity,
                parser_inserted: !load.dynamic,
                redirected: false,
            };
            // fetch(), sendBeacon() and <audio>/<video> check the URL as
            // written before upgrade-insecure-requests, then again after
            // (check_request does the same for media since cspguard #393);
            // an object that shows a document checks object-src, then its
            // nested frame against frame-src.
            let fetch = (d == Destination::Connect
                && matches!(url.scheme(), "http" | "https")
                && matches!(load.via, Via::Fetch | Via::Beacon))
                || d == Destination::Media;
            let document = d == Destination::Object && object_document(load);
            let check = |r: &Request| {
                if fetch {
                    page.check_fetch(r)
                } else if document {
                    page.check_object_document(r)
                } else {
                    page.check_request(r)
                }
            };
            let mut steps = steps_of(load.what, url, check(&req), false, fetch);
            if let (true, Some(target)) = (allowed(&steps), &load.redirect) {
                let r = Request { url: target, redirected: true, ..req };
                steps.extend(steps_of(load.what, target, check(&r), true, fetch));
            }
            steps
        }
        What::Inline(kind) => {
            let inline = Inline { kind, content: &load.content, nonce: &load.nonce, parser_inserted: !load.dynamic };
            vec![Step { kind: StepKind::Main, what: load.what, url: None, verdict: page.check_inline(&inline) }]
        }
        What::Eval(kind) => {
            vec![Step { kind: StepKind::Main, what: load.what, url: None, verdict: page.check_eval(kind) }]
        }
        What::Framed => vec![Step {
            kind: StepKind::Main,
            what: load.what,
            url: None,
            verdict: page.check_frame_ancestors(&load.ancestors),
        }],
    }
}

/// A request's verdict cut into its checks: the check of the URL as written
/// (fetch(), sendBeacon(), media), the request, an object's nested frame
/// (frame-src decisions).
fn steps_of(what: What, url: &Url, v: Verdict, redirected: bool, fetch: bool) -> Vec<Step> {
    let kind_of = |pv: &PolicyVerdict| -> (StepKind, What) {
        if pv.effective == DirectiveName::FrameSrc && what == What::Request(Destination::Object) {
            let k = if redirected { StepKind::NestedRedirect } else { StepKind::Nested };
            (k, What::Request(Destination::Frame))
        } else if redirected {
            (StepKind::Redirect, what)
        } else if fetch && v.upgraded_url.is_some() && !pv.upgraded {
            (StepKind::AsWritten, what)
        } else {
            (StepKind::Main, what)
        }
    };
    let main = if redirected { StepKind::Redirect } else { StepKind::Main };
    let mut steps: Vec<Step> = Vec::new();
    for pv in &v.policies {
        let (kind, w) = kind_of(pv);
        match steps.last_mut() {
            Some(st) if st.kind == kind => st.verdict.policies.push(pv.clone()),
            _ => steps.push(Step {
                kind,
                what: w,
                url: Some(url.clone()),
                verdict: Verdict { allowed: true, upgraded_url: v.upgraded_url.clone(), policies: vec![pv.clone()] },
            }),
        }
    }
    if steps.is_empty() {
        steps.push(Step { kind: main, what, url: Some(url.clone()), verdict: v.clone() });
    }
    for st in &mut steps {
        st.verdict.allowed = !st.verdict.policies.iter().any(PolicyVerdict::blocks);
    }
    steps
}

/// The URL policy decision `pv` of `step` is about: the upgraded one or the
/// one as written.
fn pv_url<'a>(step: &'a Step, pv: &PolicyVerdict) -> Option<&'a Url> {
    if pv.upgraded { step.verdict.upgraded_url.as_ref().or(step.url.as_ref()) } else { step.url.as_ref() }
}

/// The essence of a MIME type (`text/html` of `text/html; charset=utf-8`).
fn essence(mime: &str) -> String {
    mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase()
}

/// A data: URL's MIME type.
fn data_mime(url: &Url) -> String {
    let text = url.to_string();
    let head = text["data:".len()..].split(',').next().unwrap_or("");
    let m = essence(head);
    if m.is_empty() || m == "base64" { "text/plain".into() } else { m }
}

/// The MIME type Blink guesses from a URL's file extension (None: none).
fn extension_mime(url: &Url) -> Option<&'static str> {
    let last = url.path().rsplit('/').next().unwrap_or("");
    let ext = last.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "gif" => "image/gif",
        "jpg" | "jpeg" | "jpe" | "jfif" | "pjpeg" | "pjp" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "apng" => "image/apng",
        "svg" | "svgz" => "image/svg+xml",
        "pdf" => "application/pdf",
        "html" | "htm" | "shtml" | "shtm" => "text/html",
        "xhtml" | "xht" => "application/xhtml+xml",
        _ => "application/octet-stream",
    })
}

/// The image types an object draws itself (Blink's supported image types).
const OBJECT_IMAGES: [&str; 13] = [
    "image/png",
    "image/x-png",
    "image/apng",
    "image/gif",
    "image/jpeg",
    "image/jpg",
    "image/pjpeg",
    "image/webp",
    "image/avif",
    "image/bmp",
    "image/x-icon",
    "image/vnd.microsoft.icon",
    "image/x-xbitmap",
];

/// Whether an object shows a document (in a nested frame) rather than an
/// image or a plugin's content. Blink decides from the declared type (`mime`,
/// else a data: URL's type, else the file extension; none: a document); an
/// object declared as an image whose data: URL holds something that is not
/// one falls back to a document too.
pub fn object_document(load: &Load) -> bool {
    let Some(url) = load.url.as_ref() else {
        return false;
    };
    let data = (url.scheme() == "data").then(|| data_mime(url));
    let declared = if !load.mime.trim().is_empty() {
        Some(essence(&load.mime))
    } else if let Some(d) = &data {
        Some(d.clone())
    } else {
        extension_mime(url).map(String::from)
    };
    match declared {
        None => true,
        Some(m) if OBJECT_IMAGES.contains(&m.as_str()) => {
            data.is_some_and(|d| !OBJECT_IMAGES.contains(&d.as_str()) && d != "image/svg+xml")
        }
        Some(m) => m != "application/pdf",
    }
}

/// Whether every step allowed it.
pub fn allowed(steps: &[Step]) -> bool {
    steps.iter().all(|st| st.verdict.allowed)
}

fn effective(load: &Load) -> DirectiveName {
    match load.what {
        What::Request(d) => d.effective_directive(),
        What::Inline(k) => k.effective_directive(),
        What::Eval(_) => DirectiveName::ScriptSrc,
        What::Framed => DirectiveName::FrameAncestors,
    }
}

// ---------------------------------------------------------------------------
// console messages (Chromium 158 wording)
// ---------------------------------------------------------------------------

const REPORT_ONLY_TAIL: &str =
    " The policy is report-only, so the violation has been logged but no further action has been taken.";
const BLOCKED_TAIL: &str = " The action has been blocked.";

/// What Chromium's renderer says it was doing.
fn request_phrase(d: Destination) -> Option<&'static str> {
    Some(match d {
        Destination::Script => "Loading the script",
        Destination::Style => "Loading the stylesheet",
        Destination::Image => "Loading the image",
        Destination::Font => "Loading the font",
        Destination::Connect => "Connecting to",
        // Chromium's own double space.
        Destination::Media => "Loading media from ",
        Destination::Object => "Loading plugin data from",
        Destination::Worker => "Creating a worker from",
        Destination::BaseUri => "Setting the document's base URI to",
        Destination::Frame => "Framing",
        Destination::FormAction => "Sending form data to",
        Destination::Manifest | Destination::FencedFrame => return None,
    })
}

fn inline_phrase(k: InlineKind) -> Option<&'static str> {
    Some(match k {
        InlineKind::Script => "Executing inline script",
        InlineKind::ScriptAttribute => "Executing inline event handler",
        InlineKind::Navigation => "Running the JavaScript URL",
        InlineKind::Style | InlineKind::StyleAttribute => "Applying inline style",
        InlineKind::SpeculationRules => return None,
    })
}

fn fallback_note(effective: DirectiveName, operative: DirectiveName) -> String {
    if effective == operative {
        String::new()
    } else {
        format!(
            " Note that '{}' was not explicitly set, so '{}' is used as a fallback.",
            effective.as_str(),
            operative.as_str()
        )
    }
}

/// The note on `*` when it is what failed to match `url`.
fn star_note(policy: &Policy, operative: DirectiveName, url: &Url) -> String {
    if policy.sources(operative).is_some_and(|l| l.allow_star) {
        format!(
            " Note that '*' matches only URLs with network schemes ('http', 'https', 'ws', 'wss'), or URLs whose scheme matches `self`'s scheme. The scheme '{}:' must be added explicitly.",
            url.scheme()
        )
    } else {
        String::new()
    }
}

fn is_network_scheme(scheme: &str) -> bool {
    matches!(scheme, "http" | "https" | "ws" | "wss")
}

/// The URL as the browser process prints it for a frame: cut to the origin
/// when it is cross-origin, and empty for data: and other local schemes.
fn browser_url(page: &Page, url: &Url) -> String {
    if !is_network_scheme(url.scheme()) {
        String::new()
    } else if url.origin() == page.url.origin() {
        url.to_string()
    } else {
        format!("{}/", url.origin())
    }
}

/// A directive as Blink prints it: name, a space, the value as written.
fn blink_text(policy: &Policy, d: DirectiveName) -> String {
    format!("{} {}", d.as_str(), policy.get(d).map(|x| x.raw_value.as_str()).unwrap_or(""))
}

/// A host-source or scheme-source as the network service serializes it.
fn network_source(src: &HostSource) -> String {
    let Some(host) = &src.host else {
        return format!("{}:", src.scheme.as_deref().unwrap_or(""));
    };
    let mut t = String::new();
    if let Some(scheme) = &src.scheme {
        t.push_str(scheme);
        t.push_str("://");
    }
    if host.wildcard {
        t.push('*');
        if !host.name.is_empty() {
            t.push('.');
        }
    }
    t.push_str(&host.name);
    match src.port {
        PortPattern::Any => t.push_str(":*"),
        PortPattern::Number(n) => t.push_str(&format!(":{n}")),
        PortPattern::Unspecified => {}
    }
    if let Some(path) = &src.path {
        t.push_str(path);
    }
    t
}

/// A directive as the browser process prints it (frames, forms,
/// frame-ancestors): re-serialized from what it parsed, so only `'self'`,
/// `*` and URL sources remain, lower-cased and percent-decoded.
fn network_text(policy: &Policy, d: DirectiveName) -> String {
    let value = match policy.sources(d) {
        None => String::new(),
        Some(list) if !list.allow_self && !list.allow_star && list.sources.is_empty() => "'none'".into(),
        Some(list) if list.allow_star => "*".into(),
        Some(list) => {
            let mut parts = Vec::new();
            if list.allow_self {
                parts.push("'self'".to_string());
            }
            parts.extend(list.sources.iter().map(network_source));
            parts.join(" ")
        }
    };
    format!("{} {value}", d.as_str())
}

/// The console message Chromium prints for the violation `pv` at `step`.
pub fn console_message(page: &Page, load: &Load, step: &Step, pv: &PolicyVerdict) -> Option<String> {
    if !pv.is_violation() {
        return None;
    }
    let policy = &page.policies[pv.policy];
    let report = pv.disposition == Disposition::Report;
    let operative = pv.directive?;
    let effective = pv.effective;
    let url = pv_url(step, pv);
    match step.what {
        What::Request(d @ (Destination::Frame | Destination::FormAction)) => {
            let url = url?;
            let what = request_phrase(d)?;
            let shown = if d == Destination::Frame { browser_url(page, url) } else { url.to_string() };
            let mut notes = fallback_note(effective, operative);
            notes.push_str(&star_note(policy, operative, url));
            Some(browser_message(what, &shown, &network_text(policy, operative), report, &notes))
        }
        What::Request(d) => {
            let url = url?;
            let what = request_phrase(d)?;
            let text = blink_text(policy, operative);
            let mut m = format!("{what} '{url}' violates the following Content Security Policy directive: \"{text}\".");
            if matches!(pv.reason, Reason::StrictDynamicIgnoresHosts(_)) {
                m.push_str(" Note that 'strict-dynamic' is present, so host-based allowlisting is disabled.");
            }
            m.push_str(&fallback_note(effective, operative));
            m.push_str(&star_note(policy, operative, url));
            m.push_str(if report { REPORT_ONLY_TAIL } else { BLOCKED_TAIL });
            Some(m)
        }
        What::Inline(k) => {
            let what = inline_phrase(k)?;
            let list = policy.sources(operative)?;
            let text = blink_text(policy, operative);
            let mut m = format!("{what} violates the following Content Security Policy directive '{text}'.");
            if list.allow_inline && list.has_nonce_or_hash() {
                m.push_str(
                    " Note that 'unsafe-inline' is ignored if either a hash or nonce value is present in the source list.",
                );
            } else {
                let hash = match k {
                    InlineKind::Script | InlineKind::Style | InlineKind::StyleAttribute => {
                        sha256_source(&load.content).trim_matches('\'').to_string()
                    }
                    _ => "sha256-...".to_string(),
                };
                m.push_str(&format!(
                    " Either the 'unsafe-inline' keyword, a hash ('{hash}'), or a nonce ('nonce-...') is required to enable inline execution."
                ));
                if matches!(k, InlineKind::ScriptAttribute | InlineKind::StyleAttribute | InlineKind::Navigation)
                    && !list.allow_unsafe_hashes
                {
                    m.push_str(" Note that hashes do not apply to event handlers, style attributes and javascript: navigations unless the 'unsafe-hashes' keyword is present.");
                }
                if operative == DirectiveName::DefaultSrc {
                    let base = if matches!(k, InlineKind::Style | InlineKind::StyleAttribute) {
                        "style-src"
                    } else {
                        "script-src"
                    };
                    m.push_str(&format!(
                        " Note also that '{base}' was not explicitly set, so 'default-src' is used as a fallback."
                    ));
                }
            }
            m.push_str(if report { REPORT_ONLY_TAIL } else { BLOCKED_TAIL });
            Some(m)
        }
        What::Eval(EvalKind::Wasm) => None,
        What::Eval(_) => {
            if pv.reason == Reason::TrustedTypesSink {
                return None;
            }
            let fallback = fallback_note(effective, operative);
            if report {
                Some(format!(
                    "Evaluating a string as JavaScript violates the following Content Security Policy directive because 'unsafe-eval' is not an allowed source of script: \"{}\".{fallback}\n{REPORT_ONLY_TAIL}",
                    blink_text(policy, operative)
                ))
            } else if fallback.is_empty() {
                None
            } else {
                Some(fallback)
            }
        }
        What::Framed => Some(browser_message(
            "Framing",
            &format!("{}/", page.url.origin()),
            &network_text(policy, operative),
            report,
            "",
        )),
    }
}

/// The message the browser process prints (frames, forms, frame-ancestors).
fn browser_message(what: &str, url: &str, text: &str, report: bool, notes: &str) -> String {
    if report {
        format!(
            "{what} '{url}' violates the following report-only Content Security Policy directive: \"{text}\". The violation has been logged, but no further action has been taken.{notes}\n"
        )
    } else {
        format!(
            "{what} '{url}' violates the following Content Security Policy directive: \"{text}\". The request has been blocked.{notes}\n"
        )
    }
}

/// The message of the EvalError or CompileError: Chromium sets it per page
/// from the first enforced policy whose script-src does not allow it, and
/// uses it whatever blocked the code (Trusted Types too).
fn eval_disabled(page: &Page, wasm: bool) -> Option<String> {
    page.policies.iter().filter(|p| p.disposition == Disposition::Enforce).find_map(|p| {
        let (d, list) = p.operative(DirectiveName::ScriptSrc)?;
        let ok = if wasm { list.allow_eval || list.allow_wasm_unsafe_eval } else { list.allow_eval };
        (!ok).then(|| blink_text(p, d))
    })
}

/// What the page's JavaScript gets when the load is blocked.
pub fn js_error(page: &Page, load: &Load, steps: &[Step]) -> Option<String> {
    let blocked = steps.iter().find(|st| !st.verdict.allowed)?;
    match load.what {
        What::Request(Destination::Connect) => {
            // fetch() logs this when its own check of the URL as written
            // refuses it; a refusal after the upgrade or a redirect logs
            // nothing.
            let url = blocked.url.as_ref()?;
            let early = matches!(blocked.kind, StepKind::Main | StepKind::AsWritten)
                && blocked.verdict.policies.iter().any(|pv| pv.blocks() && !pv.upgraded);
            (load.via == Via::Fetch && matches!(url.scheme(), "http" | "https") && early).then(|| {
                format!(
                    "Fetch API cannot load {url}. Refused to connect because it violates the document's Content Security Policy."
                )
            })
        }
        What::Eval(EvalKind::Wasm) => eval_disabled(page, true).map(|text| {
            format!(
                "CompileError: WebAssembly.compile(): Compiling or instantiating WebAssembly module violates the following Content Security policy directive because 'unsafe-eval' is not an allowed source of script in the following Content Security Policy directive: \"{text}\"."
            )
        }),
        What::Eval(_) => Some(match eval_disabled(page, false) {
            // Chromium's message drops the opening quote.
            Some(text) => format!(
                "EvalError: Evaluating a string as JavaScript violates the following Content Security Policy directive because 'unsafe-eval' is not an allowed source of script: {text}\".\n"
            ),
            None => "EvalError: Evaluating a string as JavaScript violates this document's Trusted Type assignment requirements.".into(),
        }),
        _ => None,
    }
}

/// `'sha256-...'` of inline code.
pub fn sha256_source(content: &str) -> String {
    source_expression(Algorithm::Sha256, content).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// fixes
// ---------------------------------------------------------------------------

/// A change that makes one policy allow a load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    /// Index of the policy.
    pub policy: usize,
    /// The policy is enforced.
    pub enforced: bool,
    /// policy, markup or code.
    pub kind: &'static str,
    /// The directives changed.
    pub edits: Vec<Edit>,
    /// The policy after the change.
    pub policy_after: Option<String>,
    /// The element after the change.
    pub markup: Option<String>,
    /// Why.
    pub why: String,
    /// How the load changes (markup and code fixes).
    pub load_change: Option<LoadChange>,
}

/// One directive a fix changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// The directive.
    pub directive: DirectiveName,
    /// The directive whose sources it starts from (itself, or the one it
    /// fell back to).
    pub from: DirectiveName,
    /// Expressions added.
    pub add: Vec<String>,
    /// The directive as it reads after the change.
    pub after: String,
}

/// Sources a policy must add for one effective directive.
#[derive(Clone, Debug)]
struct Want {
    /// The effective directive of the check.
    eff: DirectiveName,
    /// The directive that decided it.
    operative: DirectiveName,
    /// What to add.
    add: Vec<String>,
}

/// A change to the load itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadChange {
    /// Give the element this nonce.
    Nonce(String),
    /// Insert it from a script.
    Dynamic,
    /// Pass a TrustedScript.
    TrustedScript,
    /// Request this URL instead (the https one the request would have been
    /// upgraded to).
    Url(Url),
}

/// The directive a new source list should go in for `effective`: the
/// general one (`script-src` for `script-src-elem`) that pages usually set.
fn natural(effective: DirectiveName) -> DirectiveName {
    match effective {
        DirectiveName::ScriptSrcElem | DirectiveName::ScriptSrcAttr => DirectiveName::ScriptSrc,
        DirectiveName::StyleSrcElem | DirectiveName::StyleSrcAttr => DirectiveName::StyleSrc,
        d => d,
    }
}

/// The policy text with directive `name` set to `value` (replacing the first
/// directive of that name, or appended).
pub fn edit_policy(text: &str, name: DirectiveName, value: &str) -> String {
    let new = if value.is_empty() { name.as_str().to_string() } else { format!("{} {value}", name.as_str()) };
    let mut parts: Vec<String> = text.split(';').map(|p| p.to_string()).collect();
    let pos = parts.iter().position(|p| {
        let t = p.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c'));
        let first = t.split(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')).next().unwrap_or("");
        first.eq_ignore_ascii_case(name.as_str())
    });
    match pos {
        Some(i) => {
            let lead = if i == 0 { "" } else { " " };
            parts[i] = format!("{lead}{new}");
            parts.join(";")
        }
        None => {
            let base = text.trim_end_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c' | ';'));
            if base.trim().is_empty() { new } else { format!("{base}; {new}") }
        }
    }
}

/// The value of directive `name` after adding `add`: its tokens without
/// `'none'`, then the additions not already there.
fn value_with(raw: &str, add: &[String]) -> String {
    let mut tokens: Vec<String> = raw
        .split(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c'))
        .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("'none'"))
        .map(String::from)
        .collect();
    for a in add {
        if !tokens.iter().any(|t| t.eq_ignore_ascii_case(a)) {
            tokens.push(a.clone());
        }
    }
    tokens.join(" ")
}

/// The page with policy `i` replaced by `text`.
fn with_policy(page: &Page, i: usize, text: &str) -> Page {
    let mut p = page.clone();
    let old = &page.policies[i];
    p.policies[i] = Policy::parse(text, old.disposition, old.delivery);
    p
}

/// Whether policy `i` has no violation for `load` on `page`.
fn policy_allows(page: &Page, load: &Load, i: usize) -> bool {
    run(page, load).iter().all(|st| st.verdict.policies.iter().filter(|pv| pv.policy == i).all(|pv| !pv.is_violation()))
}

/// Policy `i` with every want added, in order. A want goes to its operative
/// directive when that is the natural one for the type or more specific;
/// otherwise the type gets a directive of its own, starting from the
/// fallback's value, so that the other types keep what they had.
fn edit_wants(page: &Page, i: usize, wants: &[Want]) -> (Vec<Edit>, String) {
    let orig = &page.policies[i];
    let mut text = orig.text.clone();
    let mut edits = Vec::new();
    for w in wants {
        let cur = Policy::parse(&text, orig.disposition, orig.delivery);
        let target = natural(w.eff);
        let chain: Vec<DirectiveName> = w.eff.fallback_chain().collect();
        let pos = |d: DirectiveName| chain.iter().position(|x| *x == d);
        let directive = match (pos(w.operative), pos(target)) {
            (Some(o), Some(t)) if o <= t => w.operative,
            _ if w.operative == w.eff => w.operative,
            _ => target,
        };
        let base = cur.get(directive).or_else(|| cur.get(w.operative)).map(|d| d.raw_value.clone()).unwrap_or_default();
        let value = value_with(&base, &w.add);
        text = edit_policy(&text, directive, &value);
        edits.push(Edit {
            directive,
            from: w.operative,
            add: w.add.clone(),
            after: format!("{} {value}", directive.as_str()).trim_end().to_string(),
        });
    }
    (edits, text)
}

/// The fix's text about a directive created for the type.
fn own_directive_note(i: usize, e: &Edit) -> String {
    format!(
        " {} has no {} of its own and falls back to {}; a {} with {}'s sources plus the new ones leaves the other types that fall back to {} as they are.",
        sentence_label(i),
        e.directive.as_str(),
        e.from.as_str(),
        e.directive.as_str(),
        e.from.as_str(),
        e.from.as_str()
    )
}

/// A policy fix adding the wants, and `change` to the load if given;
/// None unless policy `i` then allows the load.
fn wants_fix(
    page: &Page,
    load: &Load,
    i: usize,
    wants: Vec<Want>,
    change: Option<LoadChange>,
    why: String,
) -> Option<Fix> {
    let policy = &page.policies[i];
    let (edits, after) = edit_wants(page, i, &wants);
    let fixed = with_policy(page, i, &after);
    let changed = change.as_ref().map(|c| with_load(load, c)).unwrap_or_else(|| load.clone());
    if !policy_allows(&fixed, &changed, i) {
        return None;
    }
    let mut why = why;
    for e in edits.iter().filter(|e| e.directive != e.from) {
        why.push_str(&own_directive_note(i, e));
    }
    Some(Fix {
        policy: i,
        enforced: policy.disposition == Disposition::Enforce,
        kind: if change.is_some() { "code" } else { "policy" },
        edits,
        policy_after: Some(after),
        markup: None,
        why,
        load_change: change,
    })
}

/// A policy fix adding `add` for the load's own check, whose operative
/// directive is `operative`.
fn source_fix(
    page: &Page,
    load: &Load,
    i: usize,
    operative: DirectiveName,
    add: Vec<String>,
    why: String,
) -> Option<Fix> {
    wants_fix(page, load, i, vec![Want { eff: effective(load), operative, add }], None, why)
}

/// The first check of policy `i` that is a violation.
fn first_violation(steps: &[Step], i: usize) -> Option<(&Step, &PolicyVerdict)> {
    steps
        .iter()
        .find_map(|st| st.verdict.policies.iter().find(|pv| pv.policy == i && pv.is_violation()).map(|pv| (st, pv)))
}

/// Who checks a URL as written before the upgrade.
fn as_written_checker(what: What) -> &'static str {
    if what == What::Request(Destination::Media) { "an <audio> or <video> element" } else { "fetch() or sendBeacon()" }
}

/// What a source is added for, in a fix's text.
fn role(st: &Step, pv: &PolicyVerdict, url: &Url) -> String {
    let upgrade = st.verdict.upgraded_url.is_some();
    match st.kind {
        StepKind::AsWritten => format!(
            "{url} as written ({} checks it before upgrade-insecure-requests makes it https)",
            as_written_checker(st.what)
        ),
        StepKind::Main if upgrade && pv.upgraded => format!("{url} (the URL after upgrade-insecure-requests)"),
        StepKind::Main if upgrade => format!("{url} as written (report-only policies check it before the upgrade)"),
        StepKind::Main => String::new(),
        StepKind::Redirect => {
            format!("{url}, where the request redirects (after a redirect only the origin counts)")
        }
        StepKind::Nested => {
            format!("{url}: the object shows a document, which loads in a nested frame")
        }
        StepKind::NestedRedirect => format!("{url}, where the object's document redirects"),
    }
}

/// Sources, per effective directive, that let policy `i` allow every check
/// of a request (the URL as written, the upgraded URL, the redirect target,
/// an object's nested frame), each with what it is for; None when some
/// check fails for another reason than a missing source.
fn request_sources(page: &Page, load: &Load, i: usize) -> Option<Vec<(Want, Vec<String>)>> {
    let mut groups: Vec<(Want, Vec<String>)> = Vec::new();
    let steps_with = |g: &[(Want, Vec<String>)]| {
        if g.is_empty() {
            run(page, load)
        } else {
            let wants: Vec<Want> = g.iter().map(|x| x.0.clone()).collect();
            run(&with_policy(page, i, &edit_wants(page, i, &wants).1), load)
        }
    };
    for _ in 0..8 {
        let steps = steps_with(&groups);
        let Some((st, pv)) = first_violation(&steps, i) else {
            return (!groups.is_empty()).then_some(groups);
        };
        if pv.reason != Reason::NoMatch {
            return None;
        }
        let operative = pv.directive?;
        let gi = match groups.iter().position(|g| g.0.eff == pv.effective) {
            Some(g) => g,
            None => {
                groups.push((Want { eff: pv.effective, operative, add: Vec::new() }, Vec::new()));
                groups.len() - 1
            }
        };
        let url = pv_url(st, pv)?.clone();
        let here = (st.kind, url.to_string());
        let what = role(st, pv, &url);
        let mut moved = false;
        for x in sources_for(page, &url) {
            if groups[gi].0.add.contains(&x) {
                continue;
            }
            let mut trial = groups.clone();
            trial[gi].0.add.push(x.clone());
            trial[gi].1.push(what.clone());
            let after = steps_with(&trial);
            let still =
                first_violation(&after, i).and_then(|(s2, p2)| pv_url(s2, p2).map(|u| (s2.kind, u.to_string())));
            if still.as_ref() != Some(&here) {
                groups = trial;
                moved = true;
                break;
            }
        }
        if !moved {
            return None;
        }
    }
    None
}

fn sentence_label(i: usize) -> String {
    format!("Policy {}", i + 1)
}

/// The source expression that allows `url`: `'self'` for the page's own
/// origin, the origin for other network URLs, the scheme otherwise.
fn sources_for(page: &Page, url: &Url) -> Vec<String> {
    let mut out = Vec::new();
    let scheme = url.scheme();
    if is_network_scheme(scheme) {
        if url.origin() == page.url.origin() {
            out.push("'self'".to_string());
        }
        let host = url.host().unwrap_or("");
        let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
        out.push(format!("{scheme}://{host}{port}"));
    } else {
        out.push(format!("{scheme}:"));
    }
    out
}

fn with_load(load: &Load, change: &LoadChange) -> Load {
    let mut l = load.clone();
    match change {
        LoadChange::Nonce(n) => l.nonce = n.clone(),
        LoadChange::Dynamic => l.dynamic = true,
        LoadChange::TrustedScript => l.what = What::Eval(EvalKind::TrustedScript),
        LoadChange::Url(u) => l.url = Some(u.clone()),
    }
    l
}

fn markup_fix(
    page: &Page,
    load: &Load,
    i: usize,
    change: LoadChange,
    markup: Option<String>,
    why: String,
) -> Option<Fix> {
    let changed = with_load(load, &change);
    if !policy_allows(page, &changed, i) {
        return None;
    }
    let nonce = matches!(change, LoadChange::Nonce(_));
    let why = if nonce {
        format!(
            "{why} Chromium ignores the nonce of an element with an attribute whose name or value contains \"<script\" or \"<style\" (a sign of injected markup)."
        )
    } else {
        why
    };
    Some(Fix {
        policy: i,
        enforced: page.policies[i].disposition == Disposition::Enforce,
        kind: if nonce { "markup" } else { "code" },
        edits: Vec::new(),
        policy_after: None,
        markup,
        why,
        load_change: Some(change),
    })
}

fn html_attr(v: &str) -> String {
    v.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

fn nonce_markup(load: &Load, nonce: &str) -> Option<String> {
    let n = html_attr(nonce);
    match load.what {
        What::Request(Destination::Script) => {
            Some(format!("<script src=\"{}\" nonce=\"{n}\"></script>", html_attr(&load.url.as_ref()?.to_string())))
        }
        What::Request(Destination::Style) => Some(format!(
            "<link rel=\"stylesheet\" href=\"{}\" nonce=\"{n}\">",
            html_attr(&load.url.as_ref()?.to_string())
        )),
        What::Inline(InlineKind::Script) => Some(format!("<script nonce=\"{n}\">...</script>")),
        What::Inline(InlineKind::Style) => Some(format!("<style nonce=\"{n}\">...</style>")),
        What::Inline(InlineKind::SpeculationRules) => {
            Some(format!("<script type=\"speculationrules\" nonce=\"{n}\">...</script>"))
        }
        _ => None,
    }
}

/// A script with an integrity attribute is allowed when every hash in it is
/// listed: add them.
fn integrity_fix(page: &Page, load: &Load, i: usize, operative: DirectiveName) -> Option<Fix> {
    let hashes: Vec<String> = load
        .integrity
        .split(|c: char| c.is_ascii_whitespace())
        .filter(|t| ["sha256-", "sha384-", "sha512-"].iter().any(|p| t.starts_with(p)))
        .map(|t| format!("'{}'", t.split('?').next().unwrap_or(t)))
        .collect();
    if hashes.is_empty() {
        return None;
    }
    let why = format!(
        "{} allows a script whose integrity attribute lists only hashes it has; add {} (the browser still checks the file against them).",
        operative.as_str(),
        hashes.join(" ")
    );
    source_fix(page, load, i, operative, hashes, why)
}

/// The policy's first nonce in the operative directive.
fn policy_nonce(page: &Page, i: usize, operative: DirectiveName) -> Option<String> {
    page.policies[i].sources(operative)?.nonces.first().cloned()
}

/// Ways to make policy `i` allow `load`, best first; each re-checked.
pub fn fixes_for(page: &Page, load: &Load, steps: &[Step], i: usize) -> Vec<Fix> {
    let mut out: Vec<Fix> = Vec::new();
    let Some((_, pv)) = first_violation(steps, i) else {
        return out;
    };
    let Some(operative) = pv.directive else {
        return out;
    };
    let dname = operative.as_str();
    let policy = &page.policies[i];
    match (&load.what, &pv.reason) {
        (What::Request(_), Reason::StrictDynamicIgnoresHosts(_)) => {
            out.extend(integrity_fix(page, load, i, operative));
            if let Some(nonce) = policy_nonce(page, i, operative) {
                let why = format!(
                    "{dname} has 'strict-dynamic', which turns host-sources and 'self' off for scripts in the HTML; give the element the policy's nonce."
                );
                out.extend(markup_fix(
                    page,
                    load,
                    i,
                    LoadChange::Nonce(nonce.clone()),
                    nonce_markup(load, &nonce),
                    why,
                ));
            }
            let why = format!(
                "{dname} has 'strict-dynamic': a script that the policy already allows may insert this one (document.createElement('script'), then append it), and Chromium trusts it."
            );
            out.extend(markup_fix(page, load, i, LoadChange::Dynamic, None, why));
        }
        (What::Request(d), Reason::NoMatch) => {
            if let (Some((st, _)), Some(url)) = (first_violation(steps, i), load.url.as_ref()) {
                if st.kind == StepKind::AsWritten {
                    let req = Request {
                        destination: *d,
                        url,
                        nonce: &load.nonce,
                        integrity: &load.integrity,
                        parser_inserted: !load.dynamic,
                        redirected: false,
                    };
                    if let Some(https) = page.check_request(&req).upgraded_url {
                        let (who, place) = if *d == Destination::Media {
                            ("the media element", "markup")
                        } else {
                            (as_written_checker(load.what), "code")
                        };
                        let why = format!(
                            "{who} checks the URL as written, before upgrade-insecure-requests makes it https, so the upgrade does not help it; write the https URL in the {place}: {https}."
                        );
                        out.extend(markup_fix(page, load, i, LoadChange::Url(https), None, why));
                    }
                }
            }
            if let Some(groups) = request_sources(page, load, i) {
                let mut why = Vec::new();
                for (w, roles) in &groups {
                    let listed: Vec<String> = w
                        .add
                        .iter()
                        .zip(roles)
                        .map(|(x, role)| {
                            let name = if x == "'self'" { "the page's own origin".to_string() } else { x.to_string() };
                            if role.is_empty() { name } else { format!("{name} for {role}") }
                        })
                        .collect();
                    let op = w.operative.as_str();
                    let add = w.add.join(" ");
                    why.push(match listed.len() {
                        1 => format!("{op} does not list {}; add {add}.", listed[0]),
                        2 => format!("{op} lists neither {} nor {}; add {add}.", listed[0], listed[1]),
                        _ => format!("{op} lists none of {}; add {add}.", listed.join("; ")),
                    });
                }
                let mut why = why.join(" ");
                let risky =
                    groups.iter().flat_map(|g| g.0.add.iter()).find(|x| matches!(x.as_str(), "data:" | "blob:"));
                if let (Some(x), Destination::Script | Destination::Worker | Destination::Object) = (risky, d) {
                    why.push_str(&format!(
                        " {x} in a script directive lets injected code run; prefer serving the code from a URL."
                    ));
                }
                out.extend(wants_fix(page, load, i, groups.into_iter().map(|g| g.0).collect(), None, why));
            }
            if matches!(d, Destination::Script | Destination::Style) {
                if let Some(nonce) = policy_nonce(page, i, operative) {
                    let why = format!(
                        "{dname} has a nonce; giving the element that nonce allows it without listing its origin."
                    );
                    out.extend(markup_fix(
                        page,
                        load,
                        i,
                        LoadChange::Nonce(nonce.clone()),
                        nonce_markup(load, &nonce),
                        why,
                    ));
                }
            }
            if *d == Destination::Script {
                out.extend(integrity_fix(page, load, i, operative));
                let dynamic = policy.sources(operative).is_some_and(|l| l.allow_dynamic);
                if dynamic {
                    let why = format!(
                        "{dname} has 'strict-dynamic', so no host-source helps scripts in the HTML: a script that the policy already allows may insert this one (document.createElement('script'), then append it), and Chromium trusts it."
                    );
                    out.extend(markup_fix(page, load, i, LoadChange::Dynamic, None, why));
                }
            }
        }
        (What::Inline(k), Reason::InlineBlocked { unsafe_inline_ignored, .. }) => {
            let nonce_fix = if k.takes_nonce() {
                policy_nonce(page, i, operative).and_then(|nonce| {
                    let why = format!("{dname} allows elements that carry its nonce; add it to the element (a new random nonce per response).");
                    markup_fix(page, load, i, LoadChange::Nonce(nonce.clone()), nonce_markup(load, &nonce), why)
                })
            } else {
                None
            };
            let hash_fix = if load.content_given {
                let h = sha256_source(&load.content);
                let mut add = vec![h.clone()];
                let mut why = format!(
                    "{dname} allows inline code whose hash it lists; add {h}, the sha256 of this exact code (any change to it, whitespace included, needs a new hash)."
                );
                if matches!(k, InlineKind::ScriptAttribute | InlineKind::StyleAttribute | InlineKind::Navigation) {
                    add.push("'unsafe-hashes'".into());
                    why = format!(
                        "{dname} allows {} only with 'unsafe-hashes' and its hash: add {h} and 'unsafe-hashes'. Better: move the code to a script file (addEventListener instead of the attribute).",
                        match k {
                            InlineKind::ScriptAttribute => "event handler attributes",
                            InlineKind::StyleAttribute => "style attributes",
                            _ => "javascript: URLs",
                        }
                    );
                }
                if *unsafe_inline_ignored {
                    why.push_str(
                        " Its 'unsafe-inline' does nothing here (a nonce or hash is listed, or 'strict-dynamic').",
                    );
                }
                source_fix(page, load, i, operative, add, why)
            } else {
                None
            };
            out.extend(nonce_fix);
            out.extend(hash_fix);
        }
        (What::Eval(EvalKind::Wasm), Reason::WasmBlocked) => {
            let why = format!(
                "{dname} needs 'wasm-unsafe-eval' to compile WebAssembly; unlike 'unsafe-eval' it does not allow eval() of strings."
            );
            out.extend(source_fix(page, load, i, operative, vec!["'wasm-unsafe-eval'".into()], why));
        }
        (What::Eval(_), Reason::EvalBlocked) => {
            let why = format!(
                "{dname} needs 'unsafe-eval' for eval(), new Function() and setTimeout with a string; it lets every script on the page run strings as code, so removing the eval is better."
            );
            out.extend(source_fix(page, load, i, operative, vec!["'unsafe-eval'".into()], why));
        }
        (What::Eval(EvalKind::Eval), Reason::TrustedTypesSink) => {
            let why = "require-trusted-types-for 'script' rejects a plain string: pass a TrustedScript made by a Trusted Types policy (trustedTypes.createPolicy(...).createScript(...)).";
            match markup_fix(page, load, i, LoadChange::TrustedScript, None, why.to_string()) {
                Some(f) => out.push(f),
                None => {
                    // script-src must also let the TrustedScript through.
                    if let Some((script, _)) = policy.operative(DirectiveName::ScriptSrc) {
                        for kw in ["'trusted-types-eval'", "'unsafe-eval'"] {
                            let more = if kw == "'trusted-types-eval'" {
                                format!(
                                    " {} also needs 'trusted-types-eval', which lets eval() run TrustedScripts only (a plain string is still refused).",
                                    script.as_str()
                                )
                            } else {
                                format!(
                                    " {} also needs 'unsafe-eval' to run it ('trusted-types-eval' would be narrower, but only works while Trusted Types are enforced).",
                                    script.as_str()
                                )
                            };
                            let w = Want { eff: DirectiveName::ScriptSrc, operative: script, add: vec![kw.into()] };
                            out.extend(wants_fix(
                                page,
                                load,
                                i,
                                vec![w],
                                Some(LoadChange::TrustedScript),
                                format!("{why}{more}"),
                            ));
                        }
                    }
                }
            }
        }
        (What::Framed, Reason::NoMatch) => {
            let mut add = Vec::new();
            for a in &load.ancestors {
                let single = Load { ancestors: vec![a.clone()], ..load.clone() };
                if !policy_allows(page, &single, i) {
                    for x in sources_for(page, a) {
                        if x != "'self'" && !add.contains(&x) {
                            add.push(x);
                            break;
                        }
                    }
                }
            }
            if !add.is_empty() {
                let why = format!(
                    "frame-ancestors does not list {}; add {}.",
                    add.join(", "),
                    if add.len() == 1 { "it" } else { "them" }
                );
                out.extend(source_fix(page, load, i, operative, add, why));
            }
        }
        _ => {}
    }
    out
}

/// One fix per violating policy, and the alternatives. An enforced policy
/// that blocks a request hides the checks after it (the redirect, the
/// upgraded URL, an object's frame) from the others, so each policy's fix is
/// worked out again with the other policies' fixes applied, until together
/// they leave nothing.
pub fn all_fixes(page: &Page, load: &Load, steps: &[Step]) -> (Vec<Fix>, Vec<Fix>) {
    let violating = |steps: &[Step]| {
        let mut v: Vec<usize> = steps
            .iter()
            .flat_map(|st| st.verdict.policies.iter().filter(|pv| pv.is_violation()).map(|pv| pv.policy))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let mut chosen: Vec<(Fix, Vec<Fix>)> = Vec::new();
    for i in violating(steps) {
        let mut options = fixes_for(page, load, steps, i);
        if !options.is_empty() {
            let first = options.remove(0);
            chosen.push((first, options));
        }
    }
    let primaries = |chosen: &[(Fix, Vec<Fix>)], skip: Option<usize>| -> Vec<Fix> {
        chosen.iter().map(|c| c.0.clone()).filter(|f| Some(f.policy) != skip).collect()
    };
    for _ in 0..4 {
        let (p, l) = apply(page, load, &primaries(&chosen, None));
        let still = violating(&run(&p, &l));
        let mut changed = false;
        for i in still {
            let (p, l) = apply(page, load, &primaries(&chosen, Some(i)));
            let steps = run(&p, &l);
            let mut options = fixes_for(&p, &l, &steps, i);
            if options.is_empty() {
                continue;
            }
            let first = options.remove(0);
            match chosen.iter().position(|c| c.0.policy == i) {
                Some(k) if chosen[k].0 == first => continue,
                Some(k) => chosen[k] = (first, options),
                None => chosen.push((first, options)),
            }
            changed = true;
        }
        if !changed {
            break;
        }
    }
    chosen.sort_by_key(|c| c.0.policy);
    let fixes = primaries(&chosen, None);
    // An alternative stands in for its policy's fix: keep those that, with
    // the other fixes, still leave that policy nothing to report.
    let mut alternatives = Vec::new();
    for (f, options) in &chosen {
        let others = primaries(&chosen, Some(f.policy));
        for alt in options {
            let mut set = others.clone();
            set.push(alt.clone());
            let (p, l) = apply(page, load, &set);
            if !violating(&run(&p, &l)).contains(&f.policy) {
                alternatives.push(alt.clone());
            }
        }
    }
    (fixes, alternatives)
}

/// The page and load after applying every fix.
pub fn apply(page: &Page, load: &Load, fixes: &[Fix]) -> (Page, Load) {
    let mut p = page.clone();
    let mut l = load.clone();
    for f in fixes {
        if let Some(text) = &f.policy_after {
            p = with_policy(&p, f.policy, text);
        }
        if let Some(c) = &f.load_change {
            l = with_load(&l, c);
        }
    }
    (p, l)
}

// ---------------------------------------------------------------------------
// result
// ---------------------------------------------------------------------------

fn disposition(d: Disposition) -> &'static str {
    match d {
        Disposition::Enforce => "enforce",
        Disposition::Report => "report",
    }
}

fn delivery(d: Delivery) -> &'static str {
    match d {
        Delivery::Header => "header",
        Delivery::Meta => "meta",
    }
}

fn shorten(text: &str, max: usize) -> String {
    let one_line: String = text.chars().map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c }).collect();
    if one_line.chars().count() > max {
        format!("{}…", one_line.chars().take(max).collect::<String>())
    } else {
        one_line
    }
}

fn target(load: &Load) -> String {
    match load.what {
        What::Request(_) => load.url.as_ref().map(|u| u.to_string()).unwrap_or_default(),
        What::Inline(_) => shorten(&load.content, 80),
        What::Eval(_) => String::new(),
        What::Framed => load.ancestors.iter().map(|u| u.to_string()).collect::<Vec<_>>().join(" "),
    }
}

fn decision(pv: &PolicyVerdict) -> &'static str {
    if !pv.is_violation() {
        "allowed"
    } else if pv.disposition == Disposition::Enforce {
        "blocked"
    } else {
        "reported"
    }
}

fn fix_json(f: &Fix) -> Json {
    obj(vec![
        ("policy", n(f.policy + 1)),
        ("enforced", b(f.enforced)),
        ("kind", s(f.kind)),
        (
            "edits",
            arr(f
                .edits
                .iter()
                .map(|e| {
                    obj(vec![
                        ("directive", s(e.directive.as_str())),
                        ("add", arr(e.add.iter().map(|a| s(a.clone())).collect())),
                        ("directive_after", s(e.after.clone())),
                    ])
                })
                .collect()),
        ),
        ("policy_after", opt_s(f.policy_after.clone())),
        ("markup", opt_s(f.markup.clone())),
        (
            "load_after",
            match &f.load_change {
                None => null(),
                Some(LoadChange::Nonce(x)) => obj(vec![("nonce", s(x.clone()))]),
                Some(LoadChange::Dynamic) => obj(vec![("dynamic", b(true))]),
                Some(LoadChange::TrustedScript) => obj(vec![("type", s("trusted-eval"))]),
                Some(LoadChange::Url(u)) => obj(vec![("url", s(u.to_string()))]),
            },
        ),
        ("why", s(f.why.clone())),
    ])
}

/// A short phrase for a fix, for the summary.
fn fix_phrase(f: &Fix) -> String {
    let edits = || {
        f.edits
            .iter()
            .map(|e| format!("add {} to {}", e.add.join(" "), e.directive.as_str()))
            .collect::<Vec<_>>()
            .join(" and ")
    };
    match f.kind {
        "policy" => edits(),
        "markup" => "give the element the policy's nonce".into(),
        _ => match f.load_change {
            Some(LoadChange::Dynamic) => "insert it from an allowed script".into(),
            Some(LoadChange::TrustedScript) if f.edits.is_empty() => "pass a TrustedScript".into(),
            Some(LoadChange::TrustedScript) => format!("pass a TrustedScript and {}", edits()),
            Some(LoadChange::Url(ref u)) => format!("request {u} instead"),
            _ => "change the code".into(),
        },
    }
}

/// The full result of one load.
pub struct Outcome {
    /// The checks.
    pub steps: Vec<Step>,
    /// The structured result.
    pub json: Json,
    /// Allowed.
    pub allowed: bool,
    /// A report-only policy reports it.
    pub reported: bool,
    /// The fixes.
    pub fixes: Vec<Fix>,
}

/// Check one load and describe it.
pub fn evaluate(page: &Page, load: &Load) -> Outcome {
    let steps = run(page, load);
    let ok = allowed(&steps);
    let reported = steps
        .iter()
        .any(|st| st.verdict.policies.iter().any(|pv| pv.is_violation() && pv.disposition == Disposition::Report));
    let mut checks = Vec::new();
    for st in &steps {
        for pv in &st.verdict.policies {
            let policy = &page.policies[pv.policy];
            let explanation = match pv.directive {
                Some(d) if d != pv.effective => {
                    format!("{}: {} (no {}, so {} applies)", d.as_str(), pv.reason, pv.effective.as_str(), d.as_str())
                }
                Some(d) => format!("{}: {}", d.as_str(), pv.reason),
                None => format!("no {} and nothing it falls back to: not restricted", pv.effective.as_str()),
            };
            checks.push(obj(vec![
                ("step", s(st.kind.name())),
                ("url", opt_s(pv_url(st, pv).map(|u| u.to_string()))),
                ("policy", n(pv.policy + 1)),
                ("disposition", s(disposition(pv.disposition))),
                ("directive", opt_s(pv.directive.map(|d| d.as_str()))),
                ("directive_text", opt_s(pv.directive.map(|d| policy.directive_text(d)))),
                ("fallback", b(pv.directive.is_some_and(|d| d != pv.effective))),
                ("decision", s(decision(pv))),
                ("reason", s(pv.reason.code())),
                ("explanation", s(explanation)),
                ("console", opt_s(console_message(page, load, st, pv))),
            ]));
        }
    }
    let (fixes, alternatives) = if ok && !reported { (Vec::new(), Vec::new()) } else { all_fixes(page, load, &steps) };
    let upgraded = steps.iter().find_map(|st| st.verdict.upgraded_url.as_ref()).map(|u| u.to_string());
    let hash =
        matches!(load.what, What::Inline(_)).then(|| sha256_source(&load.content)).filter(|_| load.content_given);
    let json = obj(vec![
        ("type", s(load.type_name.clone())),
        ("target", s(target(load))),
        ("allowed", b(ok)),
        (
            "verdict",
            s(if !ok {
                "blocked"
            } else if reported {
                "reported"
            } else {
                "allowed"
            }),
        ),
        ("effective_directive", s(effective(load).as_str())),
        ("upgraded_url", opt_s(upgraded)),
        ("hash", opt_s(hash)),
        ("checks", arr(checks)),
        ("error", opt_s(js_error(page, load, &steps))),
        ("fixes", arr(fixes.iter().map(fix_json).collect())),
        ("alternatives", arr(alternatives.iter().map(fix_json).collect())),
    ]);
    Outcome { steps, json, allowed: ok, reported, fixes }
}

fn lint_json(page: &Page) -> Json {
    arr(lint::lint(&page.policies)
        .into_iter()
        .map(|f| {
            obj(vec![
                ("rule", s(f.code)),
                ("severity", s(if f.severity == Severity::Warning { "medium" } else { "low" })),
                ("policy", if f.code == "several-policies" { null() } else { n(f.policy + 1) }),
                ("directive", opt_s(f.directive)),
                ("message", s(f.message)),
            ])
        })
        .collect())
}

fn load_label(load: &Load) -> String {
    let t = target(load);
    if t.is_empty() { load.type_name.clone() } else { format!("{} {}", load.type_name, shorten(&t, 60)) }
}

/// Which directive blocked it, for the summary: `script-src (policy 1)`.
fn blocked_by(page: &Page, out: &Outcome) -> String {
    let mut by: Vec<String> = Vec::new();
    for st in &out.steps {
        for pv in st.verdict.policies.iter().filter(|pv| pv.blocks()) {
            let d = pv.directive.map(|d| d.as_str()).unwrap_or("?");
            let label = if page.policies.len() > 1 { format!("{d} (policy {})", pv.policy + 1) } else { d.to_string() };
            if !by.contains(&label) {
                by.push(label);
            }
        }
    }
    by.join(", ")
}

fn csp_handler(args: &Json) -> ToolResult {
    let (page, loads, mut notes) = match setup(args) {
        Ok(x) => x,
        Err(e) => return ToolResult::error(e),
    };
    let outcomes: Vec<Outcome> = loads.iter().map(|l| evaluate(&page, l)).collect();
    for (k, (load, out)) in loads.iter().zip(&outcomes).enumerate() {
        if matches!(
            load.what,
            What::Request(Destination::Manifest | Destination::FencedFrame)
                | What::Inline(InlineKind::SpeculationRules)
        ) && (!out.allowed || out.reported)
        {
            notes.push(format!(
                "loads[{k}]: the decision is Chromium's; its console message for {} is not given (not recorded).",
                load.type_name
            ));
        }
    }
    let policies = arr(page
        .policies
        .iter()
        .enumerate()
        .map(|(i, p)| {
            obj(vec![
                ("policy", n(i + 1)),
                ("disposition", s(disposition(p.disposition))),
                ("delivery", s(delivery(p.delivery))),
                ("text", s(p.text.clone())),
                ("directives", arr(p.directives.iter().map(|d| s(d.name.as_str())).collect())),
            ])
        })
        .collect());
    let lint = lint_json(&page);
    let warnings = match &lint {
        Json::Array(items) => items.iter().filter(|f| get_str(f, "severity") == Some("medium")).count(),
        _ => 0,
    };
    let blocked: Vec<(&Load, &Outcome)> = loads.iter().zip(&outcomes).filter(|(_, o)| !o.allowed).collect();
    let reported = outcomes.iter().filter(|o| o.allowed && o.reported).count();
    let mut summary = if loads.is_empty() {
        format!("{} parsed.", plural(page.policies.len(), "policy", "policies"))
    } else if blocked.is_empty() {
        let mut t = if loads.len() == 1 {
            format!("Allowed: {}.", load_label(&loads[0]))
        } else {
            format!("All {} loads allowed.", loads.len())
        };
        if reported > 0 {
            t.push_str(&format!(" {} reported by a report-only policy.", plural(reported, "is", "are")));
            t = t.replace(" 1 is reported", " It is reported").replace(" is reported", " is reported");
        }
        t
    } else {
        let named: Vec<String> = blocked
            .iter()
            .take(MAX_NAMED)
            .map(|(l, o)| {
                let fix = if o.fixes.is_empty() {
                    String::new()
                } else {
                    format!("; fix: {}", o.fixes.iter().map(fix_phrase).collect::<Vec<_>>().join(", "))
                };
                format!("{} by {}{fix}", load_label(l), blocked_by(&page, o))
            })
            .collect();
        let more =
            if blocked.len() > MAX_NAMED { format!(" and {} more", blocked.len() - MAX_NAMED) } else { String::new() };
        if loads.len() == 1 {
            format!("Blocked: {}.", named[0])
        } else {
            format!("{} of {} blocked: {}{more}.", blocked.len(), loads.len(), named.join("; "))
        }
    };
    if warnings > 0 {
        summary.push_str(&format!(" Lint: {}.", plural(warnings, "warning", "warnings")));
    }
    let self_origin = if page.url.scheme() == "file" { "file:".to_string() } else { page.url.origin() };
    let fields = obj(vec![
        ("browser", s(BROWSER)),
        ("page", obj(vec![("url", s(page.url.to_string())), ("self", s(self_origin))])),
        ("policies", policies),
        ("results", arr(outcomes.into_iter().map(|o| o.json).collect())),
        ("lint", lint),
        ("notes", arr(notes.into_iter().map(s).collect())),
    ]);
    ToolResult::ok(summary, fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_tags() {
        assert_eq!(
            meta_content(
                r#"<meta http-equiv="Content-Security-Policy" content="default-src 'self'; img-src &quot;x&quot;">"#
            ),
            "default-src 'self'; img-src \"x\""
        );
        assert_eq!(meta_content("default-src 'self'"), "default-src 'self'");
        assert_eq!(meta_content("<META CONTENT='a b'>"), "a b");
        assert_eq!(
            meta_content(
                r#"<meta http-equiv="Content-Security-Policy" content="default-src *; frame-ancestors 'none'">"#
            ),
            "default-src *; frame-ancestors 'none'"
        );
        assert_eq!(meta_content(r#"<meta data-x="a content=b" content="img-src 'self'">"#), "img-src 'self'");
    }

    #[test]
    fn headers() {
        assert_eq!(header_lines("default-src 'self'"), None);
        let h =
            header_lines("HTTP/2 200\r\ncontent-security-policy: a\r\nContent-Security-Policy-Report-Only: b\r\nx: y")
                .unwrap();
        assert_eq!(h, vec![(Disposition::Enforce, "a".into()), (Disposition::Report, "b".into())]);
    }

    #[test]
    fn editing() {
        assert_eq!(
            edit_policy("default-src 'self'", DirectiveName::ScriptSrc, "x"),
            "default-src 'self'; script-src x"
        );
        assert_eq!(
            edit_policy("default-src 'self'; Script-Src y; img-src z", DirectiveName::ScriptSrc, "y x"),
            "default-src 'self'; script-src y x; img-src z"
        );
        assert_eq!(edit_policy("", DirectiveName::ScriptSrc, "x"), "script-src x");
        assert_eq!(edit_policy("img-src a;", DirectiveName::ScriptSrc, "x"), "img-src a; script-src x");
        assert_eq!(value_with("'none'", &["https://a".into()]), "https://a");
        assert_eq!(value_with("'self' https://a", &["https://A".into()]), "'self' https://a");
    }

    fn verdicts(policy: &str, load: Json) -> (bool, Vec<(String, String, String)>) {
        let args = obj(vec![("page_url", s("http://a.test/p")), ("policy", s(policy)), ("loads", arr(vec![load]))]);
        let (page, loads, _) = setup(&args).unwrap();
        let steps = run(&page, &loads[0]);
        let checks = steps
            .iter()
            .flat_map(|st| {
                st.verdict.policies.iter().map(move |pv| {
                    (st.kind.name().to_string(), pv_url(st, pv).unwrap().to_string(), decision(pv).to_string())
                })
            })
            .collect();
        (allowed(&steps), checks)
    }

    #[test]
    fn checked_before_the_upgrade() {
        let policy = "connect-src https://b.test; media-src https://b.test; upgrade-insecure-requests";
        let load = |t: &str, via: Option<&str>| {
            let mut l = vec![("type", s(t)), ("url", s("http://b.test/x"))];
            l.extend(via.map(|v| ("via", s(v))));
            obj(l)
        };
        // fetch(), sendBeacon() and media check the URL as written and stop.
        for (t, via) in [("connect", None), ("connect", Some("beacon")), ("media", None)] {
            let (ok, checks) = verdicts(policy, load(t, via));
            assert!(!ok, "{t} {via:?}");
            assert_eq!(checks, vec![("as-written".into(), "http://b.test/x".into(), "blocked".into())]);
        }
        // XMLHttpRequest and EventSource are checked after it.
        for via in ["xhr", "eventsource"] {
            let (ok, checks) = verdicts(policy, load("connect", Some(via)));
            assert!(ok, "{via}");
            assert_eq!(checks, vec![("main".into(), "https://b.test/x".into(), "allowed".into())]);
        }
        let args = obj(vec![
            ("page_url", s("http://a.test/p")),
            ("policy", s("")),
            ("loads", arr(vec![obj(vec![("type", s("connect")), ("url", s("x")), ("via", s("ajax"))])])),
        ]);
        assert!(setup(&args).unwrap_err().contains("via"));
    }

    #[test]
    fn object_documents() {
        let policy = "object-src http://b.test; frame-src 'none'";
        let load = |url: &str, mime: Option<&str>| {
            let mut l = vec![("type", s("object")), ("url", s(url))];
            l.extend(mime.map(|m| ("mime", s(m))));
            obj(l)
        };
        // An image is the object's own; a document loads in a frame.
        assert!(verdicts(policy, load("http://b.test/a.png", None)).0);
        assert!(verdicts(policy, load("http://b.test/a", Some("image/png"))).0);
        assert!(verdicts(policy, load("http://b.test/a.pdf", None)).0);
        let (ok, checks) = verdicts(policy, load("http://b.test/a.svg", None));
        assert!(!ok);
        let steps: Vec<&str> = checks.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(steps, ["main", "nested-frame"]);
        assert!(!verdicts(policy, load("http://b.test/a", Some("text/html"))).0);
    }
}
