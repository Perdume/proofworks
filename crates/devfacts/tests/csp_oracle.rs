//! csp_check against Chromium.
//!
//! cspguard's oracle corpus (crates/cspguard/tests/data/cases.jsonl: 6,670
//! pages with their policies and one thing to try) was run in Chromium 158 by
//! research/devfacts/csp/console.js, which recorded every console message of
//! a violation, the error the page's JavaScript got, whether the code ran and
//! which URLs were requested (tests/data/csp_console.jsonl). Here every case
//! goes through the csp_check tool as JSON arguments, the way an MCP client
//! sends them:
//!
//! - console: the tool's console messages (one per violating check) are the
//!   ones Chromium printed, byte for byte, and its `error` is the error
//!   JavaScript got;
//! - verdict: blocked exactly when Chromium blocked it (the request was not
//!   made, the code did not run);
//! - fixes: for every case that is blocked or reported, applying the tool's
//!   `fixes` (and, one at a time, each of its `alternatives`) to the
//!   arguments and calling again gives no violation at all;
//! - fixes in Chromium: the cases with the fixes applied
//!   (tests/data/csp_fixed.jsonl, regenerated here and compared byte for
//!   byte) were run in Chromium too (csp_fixed_chromium.jsonl): no
//!   violation message, the code ran, the request was made.

mod common;
use common::*;
use mcpserve::json::{self, as_array, as_str};
use std::collections::BTreeMap;

fn lines(path: &str) -> Vec<Json> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines().map(|l| json::parse(l).unwrap_or_else(|_| panic!("{path}: bad JSON line {l}"))).collect()
}

fn cspguard_data(name: &str) -> String {
    format!("{}/../cspguard/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn own_data(name: &str) -> String {
    format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// A record of Chromium's: tests/data, or the directory DEVFACTS_CSP_RECORDS
/// names (`make csp-live` records into one, from the browser run now).
fn record(name: &str) -> String {
    match std::env::var("DEVFACTS_CSP_RECORDS") {
        Ok(dir) if !dir.is_empty() => format!("{dir}/{name}"),
        _ => own_data(name),
    }
}

fn st<'a>(v: &'a Json, k: &str) -> &'a str {
    get(v, k).and_then(as_str).unwrap_or("")
}

fn strs(v: &Json, k: &str) -> Vec<String> {
    get(v, k).and_then(as_array).map(|a| a.iter().filter_map(as_str).map(String::from).collect()).unwrap_or_default()
}

fn flag(v: &Json, k: &str) -> bool {
    matches!(get(v, k), Some(Json::Bool(true)))
}

const REQUESTS: [&str; 11] =
    ["script", "img", "connect", "frame", "style", "font", "media", "object", "worker", "base", "form"];

/// The origin of a page URL (scheme://host[:port]).
fn origin(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap();
    format!("{scheme}://{}", rest.split('/').next().unwrap())
}

/// The arguments of the tool for an oracle case, as an MCP client would send
/// them.
fn case_args(case: &Json) -> Json {
    let load = get(case, "load").unwrap();
    let kind = st(load, "kind");
    let mut l: Vec<(&str, Json)> = vec![("type", s(kind))];
    if REQUESTS.contains(&kind) {
        let raw = st(load, "url");
        let url = if raw == "blob:" {
            format!("blob:{}/00000000-0000-4000-8000-000000000000", origin(st(case, "page")))
        } else {
            raw.to_string()
        };
        l.push(("url", s(url)));
        if let Some(r) = get(load, "redirect") {
            l.push(("redirect_to", r.clone()));
        }
        if !st(load, "nonce").is_empty() {
            l.push(("nonce", s(st(load, "nonce"))));
        }
        if !st(load, "integrity").is_empty() {
            l.push(("integrity", s(st(load, "integrity"))));
        }
        if flag(load, "dynamic") || raw == "blob:" && kind == "script" {
            l.push(("dynamic", b(true)));
        }
        if kind == "object" {
            // console.js writes <object type="image/png"> and serves a PNG
            // unless the case gives mime, the type attribute and the
            // Content-Type; mime "" leaves the attribute out, so a data: URL
            // shows what its own type says (and the server still sends a
            // PNG).
            match get(load, "mime").and_then(as_str) {
                None => l.push(("mime", s("image/png"))),
                Some("") if raw.starts_with("data:") => {}
                Some("") => l.push(("mime", s("image/png"))),
                Some(m) => l.push(("mime", s(m))),
            }
        }
        if !st(load, "via").is_empty() {
            l.push(("via", s(st(load, "via"))));
        }
    } else if kind == "framed" {
        l.push(("url", s(st(load, "parent"))));
    } else if kind != "eval" && kind != "wasm" {
        l.push(("content", s(st(load, "content"))));
        let nonce = st(load, "nonce");
        // A nonce on a <script> whose other attributes look like markup
        // injection does not count (Chromium's dangling-markup guard).
        let mut attrs: Vec<(String, String)> = Vec::new();
        for part in st(load, "attrs").split('"').collect::<Vec<_>>().chunks(2) {
            if part.len() == 2 {
                attrs.push((part[0].trim().trim_end_matches('=').to_string(), part[1].to_string()));
            }
        }
        let mut all: Vec<(&str, &str)> = attrs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        all.push(("nonce", nonce));
        let nonceable = kind != "inline-script" || flag(load, "dynamic") || cspguard::is_nonceable(&all, false);
        if !nonce.is_empty() && nonceable {
            l.push(("nonce", s(nonce)));
        }
        if flag(load, "dynamic") {
            l.push(("dynamic", b(true)));
        }
    }
    let mut args = vec![("page_url", s(st(case, "page")))];
    let (csp, ro, meta) = (strs(case, "csp"), strs(case, "ro"), strs(case, "meta"));
    if csp.is_empty() && ro.is_empty() && meta.is_empty() {
        args.push(("policy", s("")));
    }
    for (key, list) in [("policy", csp), ("report_only", ro), ("meta", meta)] {
        if !list.is_empty() {
            args.push((key, arr(list.into_iter().map(s).collect())));
        }
    }
    args.push(("loads", arr(vec![obj(l)])));
    obj(args)
}

fn result_of(out: &Json) -> &Json {
    &arr_of(out, "results")[0]
}

fn tool_console(r: &Json) -> Vec<String> {
    let mut v: Vec<String> =
        arr_of(r, "checks").iter().filter_map(|c| get(c, "console").and_then(as_str)).map(String::from).collect();
    v.sort();
    v.dedup();
    v
}

fn network(url: &str) -> bool {
    ["http:", "https:", "ws:", "wss:"].iter().any(|p| url.starts_with(p))
}

/// Whether Chromium's record says the thing happened: `None` when the record
/// cannot tell.
fn chromium_allowed(case: &Json, rec: &Json) -> Option<bool> {
    let load = get(case, "load").unwrap();
    let kind = st(load, "kind");
    match get(rec, "ran") {
        Some(Json::Bool(r)) => return Some(*r),
        _ => {}
    }
    if REQUESTS.contains(&kind) && kind != "base" && network(st(load, "url")) {
        let net = strs(rec, "net");
        if get(load, "redirect").is_some() {
            // Allowed means both the request and the redirect went out.
            return Some(net.len() >= 2);
        }
        return Some(!net.is_empty());
    }
    None
}

struct Mismatches(BTreeMap<&'static str, Vec<String>>);

impl Mismatches {
    fn add(&mut self, what: &'static str, line: String) {
        self.0.entry(what).or_default().push(line);
    }
    fn finish(self, label: &str) {
        let total: usize = self.0.values().map(Vec::len).sum();
        if total == 0 {
            return;
        }
        let show = std::env::var("ORACLE_SHOW").ok().and_then(|v| v.parse().ok()).unwrap_or(8);
        for (what, list) in &self.0 {
            eprintln!("{what}: {} cases differ", list.len());
            for l in list.iter().take(show) {
                eprintln!("  {l}");
            }
        }
        panic!("{label}: {total} disagreements with Chromium");
    }
}

/// Compares the tool with Chromium's record of each case; gives the number
/// of messages, errors, cases with a visible outcome and blocked ones.
fn compare(label: &str, cases: &[Json], recs: &[Json]) -> (usize, usize, usize, usize) {
    assert_eq!(cases.len(), recs.len(), "{label}: cases and records differ in length");
    let mut bad = Mismatches(BTreeMap::new());
    let (mut messages, mut errors, mut blocked, mut decided) = (0usize, 0usize, 0usize, 0usize);
    for (case, rec) in cases.iter().zip(recs) {
        assert_eq!(get(case, "id"), get(rec, "id"), "{label}: records out of order");
        let id = get(case, "id").map(|v| json::to_string(v)).unwrap_or_default();
        let out = ok("csp_check", case_args(case));
        let r = result_of(&out);
        let mut want = strs(rec, "console");
        want.sort();
        want.dedup();
        let got = tool_console(r);
        messages += want.len();
        if got != want {
            let only_t: Vec<_> = got.iter().filter(|m| !want.contains(m)).collect();
            let only_c: Vec<_> = want.iter().filter(|m| !got.contains(m)).collect();
            bad.add("console", format!("#{id}: tool only {only_t:?}\n      chromium only {only_c:?}"));
        }
        let mut want_err = strs(rec, "errors");
        want_err.dedup();
        let got_err: Vec<String> = get(r, "error").and_then(as_str).map(|e| vec![e.to_string()]).unwrap_or_default();
        errors += want_err.len();
        if got_err != want_err {
            bad.add("error", format!("#{id}: tool {got_err:?}\n      chromium {want_err:?}"));
        }
        if let Some(c) = chromium_allowed(case, rec) {
            decided += 1;
            blocked += usize::from(!c);
            if bool_of(r, "allowed") != c {
                bad.add("verdict", format!("#{id}: tool allowed={} chromium {c}", bool_of(r, "allowed")));
            }
        }
    }
    bad.finish(label);
    (messages, errors, decided, blocked)
}

#[test]
fn console_messages_and_verdicts() {
    let cases = lines(&cspguard_data("cases.jsonl"));
    let recs = lines(&record("csp_console.jsonl"));
    let (messages, errors, decided, blocked) = compare("console", &cases, &recs);
    println!(
        "oracle: csp_check console messages agree with Chromium on all {} cases ({messages} distinct violation messages, {errors} JavaScript errors); verdicts on the {decided} cases where Chromium shows it ({blocked} blocked)",
        cases.len()
    );
}

/// More Chromium behaviour, recorded the same way (tests/data/csp_extra.jsonl,
/// csp_extra_chromium.jsonl): fetch(), sendBeacon() and <audio>/<video>
/// check the URL before upgrade-insecure-requests rewrites it, while
/// XMLHttpRequest, EventSource and images are checked after it; an <object>
/// that shows a document loads it in a nested frame, which frame-src must
/// allow too; and frame messages carry the note on `*` and data: URLs.
#[test]
fn extra_cases() {
    let cases = lines(&own_data("csp_extra.jsonl"));
    let recs = lines(&record("csp_extra_chromium.jsonl"));
    let (messages, errors, decided, blocked) = compare("extra", &cases, &recs);
    println!(
        "oracle: csp_check agrees with Chromium on all {} extra cases ({messages} violation messages, {errors} JavaScript errors; {decided} visible outcomes, {blocked} blocked)",
        cases.len()
    );
}

/// The arguments with every fix applied: policies rebuilt from the result's
/// `policies` (each its own string), `policy_after` in place, the load
/// changed by `load_after`.
fn fixed_args(args: &Json, out: &Json, fixes: &[&Json]) -> Json {
    let mut texts: Vec<(String, String, String)> = arr_of(out, "policies")
        .iter()
        .map(|p| {
            (str_of(p, "disposition").to_string(), str_of(p, "delivery").to_string(), str_of(p, "text").to_string())
        })
        .collect();
    let mut load = arr_of(args, "loads")[0].clone();
    for f in fixes {
        if let Some(Json::String(after)) = get(f, "policy_after") {
            texts[num_of(f, "policy") - 1].2 = after.clone();
        }
        if let Some(Json::Object(change)) = get(f, "load_after") {
            if let Json::Object(fields) = &mut load {
                for (k, v) in change {
                    fields.retain(|(name, _)| name != k);
                    fields.push((k.clone(), v.clone()));
                }
            }
        }
    }
    let pick =
        |d: &str, del: &str| arr(texts.iter().filter(|t| t.0 == d && t.1 == del).map(|t| s(t.2.clone())).collect());
    let mut a = vec![
        ("page_url", get(args, "page_url").unwrap().clone()),
        ("policy", pick("enforce", "header")),
        ("report_only", pick("report", "header")),
        ("meta", pick("enforce", "meta")),
    ];
    if texts.is_empty() {
        a[1].1 = s("");
    }
    a.push(("loads", arr(vec![load])));
    obj(a)
}

/// The oracle case for fixed arguments (cspguard's case format).
fn fixed_case(case: &Json, fixed: &Json) -> Option<Json> {
    let load = &arr_of(fixed, "loads")[0];
    if str_of(load, "type") == "trusted-eval" {
        return None; // console.js has no TrustedScript
    }
    let mut l = match get(case, "load") {
        Some(Json::Object(p)) => p.clone(),
        _ => unreachable!(),
    };
    // The arguments as case_args wrote them (a blob: URL made concrete).
    let args = case_args(case);
    let before = &arr_of(&args, "loads")[0];
    for key in ["nonce", "dynamic", "url"] {
        if let Some(v) = get(load, key) {
            let was = if key == "url" { get(before, key) } else { get(get(case, "load").unwrap(), key) };
            if was != Some(v) {
                l.retain(|(k, _)| k != key);
                l.push((key.to_string(), v.clone()));
                if key == "nonce" {
                    // The fix's markup is the element as it should read,
                    // without attributes that make Chromium ignore a nonce.
                    l.retain(|(k, _)| k != "attrs");
                }
            }
        }
    }
    l.sort_by(|a, b| a.0.cmp(&b.0));
    let list = |k: &str| match get(fixed, k) {
        Some(Json::Array(a)) => Json::Array(a.iter().filter(|v| as_str(v) != Some("")).cloned().collect()),
        _ => arr(vec![]),
    };
    Some(obj(vec![
        ("csp", list("policy")),
        ("group", get(case, "group").unwrap().clone()),
        ("id", get(case, "id").unwrap().clone()),
        ("load", Json::Object(l)),
        ("meta", list("meta")),
        ("page", get(case, "page").unwrap().clone()),
        ("ro", list("report_only")),
    ]))
}

fn violations(r: &Json) -> usize {
    arr_of(r, "checks").iter().filter(|c| str_of(c, "decision") != "allowed").count()
}

#[test]
fn fixes_allow_it() {
    let mut cases = lines(&cspguard_data("cases.jsonl"));
    cases.extend(lines(&own_data("csp_extra.jsonl")));
    let mut bad = Mismatches(BTreeMap::new());
    let (mut fixed, mut alts, mut unfixed) = (0usize, 0usize, Vec::new());
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut for_chromium = Vec::new();
    for case in &cases {
        let id = get(case, "id").map(|v| json::to_string(v)).unwrap_or_default();
        let args = case_args(case);
        let out = ok("csp_check", args.clone());
        let r = result_of(&out);
        if violations(r) == 0 {
            continue;
        }
        let fixes: Vec<&Json> = arr_of(r, "fixes").iter().collect();
        if fixes.is_empty() {
            unfixed.push(format!("#{id} {}", str_of(r, "type")));
            continue;
        }
        let new_args = fixed_args(&args, &out, &fixes);
        let again = ok("csp_check", new_args.clone());
        if violations(result_of(&again)) != 0 {
            bad.add(
                "fixes",
                format!("#{id}: still {} after {}", str_of(result_of(&again), "verdict"), json::to_string(&new_args)),
            );
            continue;
        }
        fixed += 1;
        for f in &fixes {
            *kinds.entry(str_of(f, "kind").to_string()).or_default() += 1;
        }
        for_chromium.extend(fixed_case(case, &new_args));
        for alt in arr_of(r, "alternatives") {
            let p = num_of(alt, "policy");
            let set: Vec<&Json> = fixes.iter().copied().filter(|f| num_of(f, "policy") != p).chain([alt]).collect();
            let again = ok("csp_check", fixed_args(&args, &out, &set));
            alts += 1;
            if violations(result_of(&again)) != 0 {
                bad.add("alternatives", format!("#{id}: {} does not fix it", json::to_string(alt)));
            }
        }
    }
    bad.finish("fixes");
    assert!(unfixed.is_empty(), "no fix offered for {} cases: {:?}", unfixed.len(), &unfixed[..unfixed.len().min(20)]);
    let text: String = for_chromium.iter().map(|c| json::to_string(c) + "\n").collect();
    let path = own_data("csp_fixed.jsonl");
    if std::env::var_os("DEVFACTS_CSP_WRITE_FIXED").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == text,
        "{path} is not what the tool's fixes give now; rewrite it (DEVFACTS_CSP_WRITE_FIXED=1) and run research/devfacts/csp/console.js on it"
    );
    // What Chromium did with the fixed cases.
    let recs = lines(&record("csp_fixed_chromium.jsonl"));
    assert_eq!(recs.len(), for_chromium.len(), "csp_fixed_chromium.jsonl does not cover csp_fixed.jsonl");
    let mut bad = Mismatches(BTreeMap::new());
    let mut ran = 0usize;
    for (case, rec) in for_chromium.iter().zip(&recs) {
        let id = get(case, "id").map(|v| json::to_string(v)).unwrap_or_default();
        assert_eq!(get(case, "id"), get(rec, "id"));
        let msgs = strs(rec, "console");
        if !msgs.is_empty() {
            bad.add("console", format!("#{id}: {msgs:?}"));
        }
        match chromium_allowed(case, rec) {
            Some(false) => bad.add("blocked", format!("#{id}: Chromium still blocks it")),
            Some(true) => ran += 1,
            None => {}
        }
    }
    bad.finish("fixes in Chromium");
    let k: Vec<String> = kinds.iter().map(|(k, v)| format!("{v} {k}")).collect();
    println!(
        "oracle: csp_check fixes clear every violation of {fixed} blocked or reported cases ({}), {alts} alternatives too; in Chromium {} fixed cases log no violation and {ran} of them visibly load or run",
        k.join(", "),
        recs.len()
    );
}
