//! The engine against Chromium on the recorded oracle corpus.
//!
//! `tests/data/cases.jsonl` (research/cspguard/gen.py) holds 6,750 cases: a
//! document URL, its policies and one thing to try. `tests/data/chromium.jsonl`
//! (research/cspguard/oracle.js) is what Chromium did with each. For every case
//! the engine must give
//!
//! - the same `securitypolicyviolation` events: disposition, effective
//!   directive and policy text, as a multiset;
//! - the same operative directives as Chromium's violation console messages
//!   (which directive of the policy decided, after fallback);
//! - the same outcome where the page can see it: the request reached the
//!   network (after `upgrade-insecure-requests`, at the same URL), the inline
//!   code ran or the style applied, `<base>` took effect, the frame rendered;
//! - the same parse warnings: every console warning Chromium printed about
//!   the policies, and no other, rendered from the engine's diagnostics in
//!   Chromium's wording.
use std::collections::BTreeMap;

use cspguard::{
    Destination, Disposition, EvalKind, Inline, InlineKind, Page, PolicyVerdict, Reason, Request, Url, Verdict,
    is_nonceable,
    policy::{Diagnostic, DiagnosticKind},
};
use jcs::Json;

fn get<'a>(o: &'a Json, k: &str) -> Option<&'a Json> {
    match o {
        Json::Object(m) => m.iter().find(|(n, _)| n == k).map(|(_, v)| v),
        _ => None,
    }
}
fn s<'a>(o: &'a Json, k: &str) -> &'a str {
    match get(o, k) {
        Some(Json::String(x)) => x,
        _ => "",
    }
}
fn b(o: &Json, k: &str) -> Option<bool> {
    match get(o, k) {
        Some(Json::Bool(x)) => Some(*x),
        _ => None,
    }
}
fn strs(o: &Json, k: &str) -> Vec<String> {
    match get(o, k) {
        Some(Json::Array(a)) => a
            .iter()
            .map(|x| match x {
                Json::String(s) => s.clone(),
                _ => panic!("not a string"),
            })
            .collect(),
        _ => Vec::new(),
    }
}
fn arr<'a>(o: &'a Json, k: &str) -> &'a [Json] {
    match get(o, k) {
        Some(Json::Array(a)) => a,
        _ => &[],
    }
}

fn lines(path: &str) -> Vec<Json> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines().map(|l| jcs::parse(l).unwrap_or_else(|_| panic!("{path}: bad JSON line {l}"))).collect()
}

fn disp(d: Disposition) -> &'static str {
    match d {
        Disposition::Enforce => "enforce",
        Disposition::Report => "report",
    }
}

/// Chromium's console wording for a parse diagnostic (Chromium 158,
/// content_security_policy.cc and csp_directive_list.cc).
fn chromium_message(d: &Diagnostic) -> Option<String> {
    let dir = d.directive.as_deref().unwrap_or("");
    let t = &d.text;
    Some(match d.kind {
        DiagnosticKind::InvalidDirectiveName => format!(
            "The Content-Security-Policy directive name '{t}' contains one or more invalid characters. Only ASCII alphanumeric characters or dashes '-' are allowed in directive names."
        ),
        DiagnosticKind::UnknownDirective => format!("Unrecognized Content-Security-Policy directive '{t}'."),
        DiagnosticKind::DuplicateDirective => format!("Ignoring duplicate Content-Security-Policy directive '{t}'."),
        DiagnosticKind::InvalidValueCharacters => format!(
            "The value for the Content-Security-Policy directive '{dir}' contains one or more invalid characters. In a source expression, non-whitespace characters outside ASCII 0x21-0x7E must be Punycode-encoded, as described in RFC 3492 (https://tools.ietf.org/html/rfc3492), if part of the hostname and percent-encoded, as described in RFC 3986, section 2.1 (http://tools.ietf.org/html/rfc3986#section-2.1), if part of the path."
        ),
        DiagnosticKind::NotInReportOnly => {
            format!("The Content Security Policy directive '{t}' is ignored when delivered in a report-only policy.")
        }
        DiagnosticKind::NotInMeta => {
            format!("The Content Security Policy directive '{t}' is ignored when delivered via a <meta> element.")
        }
        DiagnosticKind::SourceLooksLikeDirective => format!(
            "The Content-Security-Policy directive '{dir}' contains '{t}' as a source expression. Did you want to add it as a directive and forget a semicolon?"
        ),
        DiagnosticKind::InvalidSource => format!(
            "The source list for the Content Security Policy directive '{dir}' contains an invalid source: '{t}'. It will be ignored."
        ),
        DiagnosticKind::PathQueryOrFragment => {
            let (what, ch) = match t.find(['?', '#']).map(|k| t.as_bytes()[k]) {
                Some(b'?') => ("query component", '?'),
                _ => ("fragment identifier", '#'),
            };
            format!(
                "The source list for Content Security Policy directive '{dir}' contains a source with an invalid path: '{t}'. The {what}, including the '{ch}', will be ignored."
            )
        }
        DiagnosticKind::NoneWithOthers => format!(
            "The Content-Security-Policy directive '{dir}' contains the keyword 'none' alongside with other source expressions. The keyword 'none' must be the only source expression in the directive value, otherwise it is ignored."
        ),
        DiagnosticKind::NotForFrameAncestors => {
            format!(
                "The Content-Security-Policy directive 'frame-ancestors' does not support the source expression '{t}'"
            )
        }
        // Silently ignored by Chromium.
        DiagnosticKind::KeywordNotHere | DiagnosticKind::ValueIgnored => return None,
    })
}

struct Outcome {
    /// (disposition, effective directive, policy text)
    events: Vec<(String, String, String)>,
    /// "enforce:img-src"
    ops: Vec<String>,
    /// URLs that reach the network.
    net: Vec<String>,
    /// Whether the load ran (None: not observable for this kind).
    ran: Option<bool>,
    warn: Vec<String>,
}

/// Add the violations of `v` as Chromium reports them. `twice`: Chromium
/// makes this check a second time on the way and reports the report-only
/// violation again (fetch() and media elements: their own check, then the
/// resource fetcher's; frames: at request start and at response).
fn record(page: &Page, v: &Verdict, eval: bool, twice: &dyn Fn(&PolicyVerdict) -> bool, out: &mut Outcome) {
    for pv in v.violations() {
        let pol = &page.policies[pv.policy];
        let n = if pv.disposition == Disposition::Report && twice(pv) { 2 } else { 1 };
        for _ in 0..n {
            out.events.push((disp(pv.disposition).into(), pv.effective.as_str().into(), pol.text.clone()));
            // A blocked eval() logs nothing (the EvalError carries the
            // message), nor does a Trusted Types violation.
            if !(eval && pv.disposition == Disposition::Enforce) && pv.reason != Reason::TrustedTypesSink {
                let op = pv.directive.map(|d| d.as_str()).unwrap_or("?");
                out.ops.push(format!("{}:{op}", disp(pv.disposition)));
            }
        }
    }
}

const ONCE: &dyn Fn(&PolicyVerdict) -> bool = &|_| false;

/// Whether an `<object>`/`<embed>` case shows a document in a nested frame
/// (research/cspguard/oracle.js: the `type` attribute and the Content-Type
/// are `mime`, default `image/png`, `""` for no type attribute): HTML, SVG or
/// text. A `data:` URL whose type attribute agrees with it (or is absent) is
/// a document unless it is a raster image; under the default
/// `type="image/png"` an `<object>` still shows a non-image `data:` URL as a
/// document and an `<embed>` does not.
fn object_document(load: &Json) -> bool {
    let url = s(load, "url");
    if let Some(rest) = url.strip_prefix("data:") {
        let mime = rest.split([',', ';']).next().unwrap_or("");
        return match get(load, "mime") {
            Some(_) => !mime.starts_with("image/") || mime == "image/svg+xml",
            None => s(load, "tag") != "embed" && !mime.starts_with("image/"),
        };
    }
    matches!(s(load, "mime"), "text/html" | "image/svg+xml" | "text/plain")
}

fn destination(kind: &str) -> Option<Destination> {
    Some(match kind {
        "script" => Destination::Script,
        "img" => Destination::Image,
        "connect" => Destination::Connect,
        "frame" => Destination::Frame,
        "style" => Destination::Style,
        "font" => Destination::Font,
        "media" => Destination::Media,
        "object" => Destination::Object,
        "worker" => Destination::Worker,
        "base" => Destination::BaseUri,
        "form" => Destination::FormAction,
        _ => return None,
    })
}

/// Attributes of the `attrs` snippet (` name="value"` pairs).
fn attrs(snippet: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in snippet.split('"').collect::<Vec<_>>().chunks(2) {
        if part.len() == 2 {
            out.push((part[0].trim().trim_end_matches('=').to_string(), part[1].to_string()));
        }
    }
    out
}

fn network(url: &str) -> bool {
    url.starts_with("http:") || url.starts_with("https:") || url.starts_with("ws:") || url.starts_with("wss:")
}

fn engine(case: &Json) -> Outcome {
    let page_url = Url::parse(s(case, "page")).expect("page URL");
    let mut page = Page::new(page_url.clone());
    for h in strs(case, "csp") {
        page = page.header(&h);
    }
    for h in strs(case, "ro") {
        page = page.report_only(&h);
    }
    for m in strs(case, "meta") {
        page = page.meta(&m);
    }
    let mut out = Outcome { events: Vec::new(), ops: Vec::new(), net: Vec::new(), ran: None, warn: Vec::new() };
    for p in &page.policies {
        out.warn.extend(p.diagnostics.iter().filter_map(chromium_message));
    }
    out.warn.sort();
    out.warn.dedup();

    let load = get(case, "load").expect("load");
    let kind = s(load, "kind");
    let nonce = s(load, "nonce");
    let dynamic = b(load, "dynamic").unwrap_or(false);
    let content = s(load, "content");
    if let Some(dest) = destination(kind) {
        let raw = s(load, "url");
        let url = if raw == "blob:" {
            Url::parse(&format!("blob:{}/00000000-0000-4000-8000-000000000000", page_url.origin())).unwrap()
        } else {
            Url::parse(raw).expect("load URL")
        };
        let parser_inserted = !(dynamic || raw == "blob:");
        let req = Request {
            destination: dest,
            url: &url,
            nonce,
            integrity: s(load, "integrity"),
            parser_inserted,
            redirected: false,
        };
        // fetch() and sendBeacon() (the oracle's default for http(s)
        // connect) are checked before and after the upgrade;
        // XMLHttpRequest, EventSource and WebSocket like any subresource.
        let via = s(load, "via");
        let fetch = dest == Destination::Connect
            && matches!(url.scheme(), "http" | "https")
            && matches!(via, "" | "fetch" | "beacon");
        // Media elements are checked the same way (check_request does it).
        let twice_checked = fetch || dest == Destination::Media;
        let document = dest == Destination::Object && object_document(load);
        let redirect = get(load, "redirect").map(|_| s(load, "redirect"));
        let check = |r: &Request| {
            if fetch {
                page.check_fetch(r)
            } else if document {
                page.check_object_document(r)
            } else {
                page.check_request(r)
            }
        };
        let v = check(&req);
        let frame_like = |pv: &PolicyVerdict| {
            dest == Destination::Frame || (document && pv.effective == cspguard::DirectiveName::FrameSrc)
        };
        let twice = |pv: &PolicyVerdict| {
            if twice_checked {
                // FetchManager's (the media element's) check of the URL as
                // written, then the resource fetcher's report-only check of
                // the same URL.
                !v.policies.iter().any(|p| !p.upgraded && p.blocks())
            } else if frame_like(pv) {
                // At request start and when the response arrives, unless
                // the URL changed in between (upgrade, redirect).
                v.allowed && v.upgraded_url.is_none() && redirect.is_none() && (document || network(raw))
            } else {
                false
            }
        };
        record(&page, &v, false, &twice, &mut out);
        let checked = v.upgraded_url.clone().unwrap_or_else(|| url.clone());
        if v.allowed && network(raw) && dest != Destination::BaseUri {
            out.net.push(checked.to_string());
            if let Some(target) = redirect {
                let turl = Url::parse(target).expect("redirect URL");
                let req2 = Request { url: &turl, redirected: true, ..req.clone() };
                let v2 = check(&req2);
                record(&page, &v2, false, ONCE, &mut out);
                if v2.allowed {
                    out.net.push(v2.upgraded_url.unwrap_or(turl).to_string());
                }
            }
        }
        if dest == Destination::BaseUri {
            out.ran = Some(v.allowed);
        }
    } else if kind == "framed" {
        let parent = Url::parse(s(load, "parent")).expect("parent URL");
        let v = page.check_frame_ancestors(&[parent]);
        record(&page, &v, false, ONCE, &mut out);
        out.ran = Some(v.allowed);
    } else if kind == "eval" || kind == "wasm" {
        let v = page.check_eval(if kind == "eval" { EvalKind::Eval } else { EvalKind::Wasm });
        record(&page, &v, true, ONCE, &mut out);
        out.ran = Some(v.allowed);
    } else {
        let ik = InlineKind::parse(kind).expect("inline kind");
        let js_url;
        let text = if ik == InlineKind::Navigation {
            js_url = format!("javascript:{content}");
            js_url.as_str()
        } else {
            content
        };
        let mut nonce_eff = nonce;
        if ik == InlineKind::Script && !dynamic {
            let extra = attrs(s(load, "attrs"));
            let mut all: Vec<(&str, &str)> = extra.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            all.push(("nonce", nonce));
            if !is_nonceable(&all, false) {
                nonce_eff = "";
            }
        }
        let inline = Inline { kind: ik, content: text, nonce: nonce_eff, parser_inserted: !dynamic };
        let v = page.check_inline(&inline);
        record(&page, &v, false, ONCE, &mut out);
        out.ran = Some(v.allowed);
    }
    out.events.sort();
    out.ops.sort();
    out.net.sort();
    out
}

fn chromium(rec: &Json, case: &Json) -> Outcome {
    let load = get(case, "load").unwrap();
    let kind = s(load, "kind");
    let mut events: Vec<(String, String, String)> =
        arr(rec, "v").iter().map(|e| (s(e, "d").into(), s(e, "e").into(), s(e, "p").into())).collect();
    events.sort();
    let mut ran = b(rec, "ran");
    if kind == "frame" {
        // Frames to data: and about: make no request; whether they rendered
        // shows in the frame's URL.
        ran = get(rec, "fu").map(|f| !matches!(f, Json::String(u) if u.starts_with("chrome-error:")));
        if network(s(load, "url")) {
            ran = None;
        }
    }
    Outcome { events, ops: strs(rec, "ops"), net: strs(rec, "net"), ran, warn: strs(rec, "warn") }
}

#[test]
fn chromium_oracle() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
    let cases = lines(&format!("{dir}/cases.jsonl"));
    let recs = lines(&format!("{dir}/chromium.jsonl"));
    assert_eq!(cases.len(), recs.len(), "cases.jsonl and chromium.jsonl differ in length");
    let mut bad: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    let (mut events, mut blocked, mut warned) = (0usize, 0usize, 0usize);
    for (case, rec) in cases.iter().zip(&recs) {
        let id = match get(case, "id") {
            Some(Json::Number(n)) => *n as usize,
            _ => panic!("case without id"),
        };
        assert_eq!(get(rec, "id"), get(case, "id"), "records out of order");
        *groups.entry(s(case, "group").to_string()).or_default() += 1;
        let e = engine(case);
        let c = chromium(rec, case);
        let kind = s(get(case, "load").unwrap(), "kind");
        events += c.events.len();
        warned += usize::from(!c.warn.is_empty());
        if kind != "framed" && e.events != c.events {
            bad.entry("events")
                .or_default()
                .push(format!("#{id}: engine {:?}\n      chromium {:?}", e.events, c.events));
        }
        if e.ops != c.ops {
            bad.entry("operative").or_default().push(format!("#{id}: engine {:?} chromium {:?}", e.ops, c.ops));
        }
        let observable_net = destination(kind).is_some_and(|d| d != Destination::BaseUri)
            && network(s(get(case, "load").unwrap(), "url"));
        if observable_net {
            blocked += usize::from(c.net.is_empty());
            if e.net != c.net {
                bad.entry("network").or_default().push(format!("#{id}: engine {:?} chromium {:?}", e.net, c.net));
            }
        }
        if let (Some(er), Some(cr)) = (e.ran, c.ran) {
            blocked += usize::from(!cr);
            if er != cr {
                bad.entry("ran").or_default().push(format!("#{id}: engine {er} chromium {cr}"));
            }
        }
        // A framed document that frame-ancestors blocked never commits, so
        // nothing logs its parse warnings.
        let committed = !(kind == "framed" && c.ran == Some(false));
        if committed && e.warn != c.warn {
            let only_e: Vec<_> = e.warn.iter().filter(|w| !c.warn.contains(w)).collect();
            let only_c: Vec<_> = c.warn.iter().filter(|w| !e.warn.contains(w)).collect();
            bad.entry("warnings")
                .or_default()
                .push(format!("#{id}: engine only {only_e:?}\n      chromium only {only_c:?}"));
        }
    }
    let total: usize = bad.values().map(Vec::len).sum();
    if total > 0 {
        for (what, list) in &bad {
            eprintln!("{what}: {} cases differ", list.len());
            for l in list.iter().take(std::env::var("ORACLE_SHOW").ok().and_then(|v| v.parse().ok()).unwrap_or(12)) {
                eprintln!("  {l}");
            }
        }
        panic!("{total} disagreements with Chromium");
    }
    let g: Vec<String> = groups.iter().map(|(k, v)| format!("{k} {v}")).collect();
    println!(
        "oracle: {} cases agree with Chromium ({}): {events} violation events, {blocked} blocked loads, {warned} with parse warnings",
        cases.len(),
        g.join(", ")
    );
}
