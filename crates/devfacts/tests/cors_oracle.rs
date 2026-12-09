//! cors_check against Chromium.
//!
//! corsguard's oracle corpus (crates/corsguard/tests/data/corpus.jsonl: 3,441
//! fetch() calls with the server's answers) was run through Chromium 158 by
//! research/corsguard/oracle/run.mjs, which recorded every request the servers
//! saw, the header values they received, the fetch() result with the header
//! names JavaScript could read, and the console message
//! (chromium.jsonl). Here every case goes through the cors_check tool as JSON
//! arguments, the way an MCP client sends them:
//!
//! - record: the requests in `network`, the request headers sent, the verdict,
//!   the status and readable header names, and the console message (byte for
//!   byte) must equal what Chromium did;
//! - requirements: the same request without responses; a server that sends
//!   exactly the `set` fixes the tool asks for makes it readable;
//! - repair: for every blocked case, applying the tool's `fixes` to the
//!   failing response and calling again ends readable (or in a failure no
//!   header can fix, which is counted and must be the insecure-page case).

mod common;
use common::*;
use mcpserve::json::{self, as_array, as_f64, as_str};
use std::collections::BTreeMap;

/// The oracle's servers (corsguard tests/common): E is 127.0.0.1 under the
/// name public.test, so its page is not a secure context.
const SERVERS: [(&str, &str, u16); 5] = [
    ("A", "127.0.0.1", 47801),
    ("B", "127.0.0.1", 47802),
    ("C", "127.0.0.1", 47803),
    ("D", "127.0.0.1", 47804),
    ("E", "public.test", 47805),
];

fn subst(text: &str) -> String {
    let mut out = text.to_string();
    for (k, h, p) in SERVERS {
        out = out.replace(&format!("{{{k}}}"), &format!("http://{h}:{p}"));
        out = out.replace(&format!("{{p{k}}}"), &p.to_string());
    }
    out
}

fn data(name: &str) -> String {
    let path = format!("{}/../corsguard/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

struct Case {
    id: String,
    corpus: Json,
    record: Json,
}

/// (Chromium version, cases).
fn load() -> (String, Vec<Case>) {
    let corpus = data("corpus.jsonl");
    let record = data("chromium.jsonl");
    let mut rec = record.lines();
    let head = json::parse(rec.next().unwrap()).unwrap();
    let version = str_of(&head, "chromium").to_string();
    let mut cases = Vec::new();
    for (line, r) in corpus.lines().zip(rec) {
        let corpus = json::parse(line).unwrap();
        let record = json::parse(r).unwrap();
        let id = str_of(&corpus, "id").to_string();
        assert_eq!(str_of(&record, "id"), id, "record out of step with corpus");
        cases.push(Case { id, corpus, record });
    }
    assert_eq!(corpus.lines().count() + 1, record.lines().count());
    (version, cases)
}

/// `[[name, value], ...]` with placeholders replaced.
fn pairs(v: Option<&Json>) -> Json {
    let items = v.and_then(as_array).unwrap_or(&[]);
    arr(items
        .iter()
        .map(|p| {
            let p = as_array(p).unwrap();
            arr(vec![s(as_str(&p[0]).unwrap()), s(subst(as_str(&p[1]).unwrap()))])
        })
        .collect())
}

fn exchange(v: Option<&Json>) -> Json {
    match v {
        None | Some(Json::Null) => null(),
        Some(e) => obj(vec![
            ("status", n(as_f64(get(e, "status").unwrap()).unwrap() as usize)),
            ("headers", pairs(get(e, "headers"))),
        ]),
    }
}

/// The case as cors_check arguments (the first fetch of a repeat case).
fn args(c: &Case, with_hops: bool) -> Json {
    let j = &c.corpus;
    let page = str_of(j, "page");
    let origin = match page {
        "A" => subst("{A}"),
        "null" => "null".into(),
        "E" => subst("{E}"),
        _ => subst("{D}"),
    };
    let mut a = vec![
        ("origin", s(origin)),
        ("url", s(subst(str_of(j, "url")))),
        ("method", s(str_of(j, "method"))),
        ("request_headers", pairs(get(j, "headers"))),
        ("credentials", s(str_of(j, "credentials"))),
    ];
    if let Some(Json::String(body)) = get(j, "body") {
        a.push(("body", s(body)));
    }
    if with_hops {
        let hops: Vec<Json> = as_array(get(j, "hops").unwrap())
            .unwrap()
            .iter()
            .map(|h| {
                obj(vec![("preflight", exchange(get(h, "preflight"))), ("response", exchange(get(h, "response")))])
            })
            .collect();
        a.push(("hops", arr(hops)));
    }
    // The oracle runs Chromium with --ip-address-space-overrides for D and E.
    a.push((
        "address_spaces",
        arr(vec![
            obj(vec![("origin", s(subst("{D}"))), ("space", s("public"))]),
            obj(vec![("origin", s(subst("{E}"))), ("space", s("public"))]),
        ]),
    ));
    if page == "null" {
        a.push(("page_space", s("loopback"))); // the sandboxed page is served by A
    }
    if page.starts_with('D') || page == "E" {
        a.push(("page_space", s("public")));
        a.push(("local_network", s(if page == "D+" { "granted" } else { "denied" })));
    }
    obj(a)
}

/// One server for every call; each result is checked against the output schema.
struct Caller {
    server: mcpserve::Server,
    schema: Json,
}

impl Caller {
    fn new() -> Caller {
        let server = devfacts::server();
        let schema = server.tools().iter().find(|t| t.name == "cors_check").unwrap().output_schema.clone().unwrap();
        Caller { server, schema }
    }

    fn call(&self, args: &Json) -> Json {
        let r = match self.server.call("cors_check", args) {
            Ok(r) => r,
            Err(_) => panic!("cors_check is registered"),
        };
        assert!(!r.is_error, "cors_check failed: {}\n{:.400}", r.summary, json::to_string(args));
        let v = r.structured.unwrap();
        if let Err(e) = mcpserve::schema::validate(&self.schema, &v) {
            panic!("result does not match the output schema: {e}\n{}", json::to_string(&v));
        }
        assert!(!r.summary.is_empty());
        v
    }
}

fn opt_str(v: &Json, key: &str) -> Json {
    match get(v, key) {
        Some(Json::String(x)) => s(x),
        _ => null(),
    }
}

/// The tool's network as the record writes requests:
/// [method, hop, Origin, Access-Control-Request-Method, -Headers].
fn requests_of(v: &Json) -> Vec<String> {
    arr_of(v, "network")
        .iter()
        .map(|r| {
            json::to_string(&arr(vec![
                s(str_of(r, "method")),
                n(num_of(r, "hop")),
                opt_str(r, "origin"),
                opt_str(r, "access_control_request_method"),
                opt_str(r, "access_control_request_headers"),
            ]))
        })
        .collect()
}

fn check(c: &Case, v: &Json, errs: &mut Vec<String>) -> &'static str {
    let id = &c.id;
    let repeat = get(&c.corpus, "second").is_some();
    // requests
    let ours = requests_of(v);
    let want: Vec<String> = arr_of(&c.record, "requests").iter().map(|r| subst(&json::to_string(r))).collect();
    let same = if repeat { want.starts_with(&ours) } else { ours == want };
    if !same {
        errs.push(format!("{id}: requests\n    tool:     {ours:?}\n    chromium: {want:?}"));
    }
    // request header values as sent
    if let Some(Json::Object(sent)) = get(&c.record, "sent") {
        let headers = arr_of(get(v, "request").unwrap(), "headers");
        for (name, got) in sent {
            if name == "range" {
                continue; // Chromium's HTTP cache re-serializes Range after the CORS decision
            }
            let tool = headers.iter().find_map(|h| {
                let h = as_array(h).unwrap();
                as_str(&h[0]).unwrap().eq_ignore_ascii_case(name).then(|| as_str(&h[1]).unwrap().to_string())
            });
            let got = as_str(got).map(subst);
            let authored: Vec<String> = as_array(get(&c.corpus, "headers").unwrap())
                .unwrap()
                .iter()
                .filter_map(|p| {
                    let p = as_array(p).unwrap();
                    as_str(&p[0]).unwrap().eq_ignore_ascii_case(name).then(|| subst(as_str(&p[1]).unwrap()))
                })
                .collect();
            let ok = match (&tool, &got) {
                (Some(o), Some(g)) => o == g,
                (None, Some(g)) => !authored.iter().any(|a| a.trim() == g),
                (None, None) => true,
                (Some(_), None) => false,
            };
            if !ok {
                errs.push(format!("{id}: request header {name}: tool {tool:?}, server received {got:?}"));
            }
        }
    }
    // outcome
    let result = as_array(get(&c.record, "result").unwrap()).unwrap();
    let console = get(&c.record, "console").and_then(as_str).map(subst);
    let verdict = str_of(v, "verdict");
    let tool_console = get(v, "console").and_then(as_str).map(String::from);
    match (as_str(&result[0]).unwrap(), verdict) {
        ("ok", "readable" | "headers_hidden") => {
            let r = get(v, "readable").unwrap();
            let want_status = as_f64(&result[1]).unwrap() as usize;
            let want: Vec<&str> = as_array(&result[2]).unwrap().iter().map(|x| as_str(x).unwrap()).collect();
            let exposed: Vec<&str> = arr_of(r, "exposed").iter().map(|x| as_str(x).unwrap()).collect();
            if num_of(r, "status") != want_status || exposed != want {
                errs.push(format!(
                    "{id}: readable {} {exposed:?}, Chromium {want_status} {want:?}",
                    num_of(r, "status")
                ));
            }
            if console.is_some() {
                errs.push(format!("{id}: Chromium printed a CORS message, the tool none"));
            }
        }
        ("error", "blocked") if as_str(&result[1]) == Some("TypeError: Failed to fetch") => {
            let got = tool_console.clone().unwrap_or_default();
            let failure = get(v, "failure").unwrap();
            let disallowed: Vec<&str> =
                arr_of(failure, "disallowed_headers").iter().map(|x| as_str(x).unwrap()).collect();
            let ok = match &console {
                Some(c) if *c == got => true,
                // Chromium names one of several disallowed headers (hash order).
                Some(c) if disallowed.len() > 1 => disallowed
                    .iter()
                    .any(|h| *c == got.replacen(&format!("field {} is", disallowed[0]), &format!("field {h} is"), 1)),
                _ => false,
            };
            if !ok {
                errs.push(format!("{id}: blocked\n    tool:     {got}\n    chromium: {}", console.unwrap_or_default()));
            }
            if !got.ends_with(str_of(failure, "reason")) {
                errs.push(format!("{id}: failure.reason is not the end of the console message"));
            }
        }
        ("error", "network_error") if as_str(&result[1]) == Some("TypeError: Failed to fetch") => {
            if console.is_some() || tool_console.is_some() {
                errs.push(format!("{id}: network error with a console message"));
            }
        }
        ("error", "invalid_request") => {
            let msg = as_str(&result[1]).unwrap();
            let tail = msg.split_once("': ").map_or(msg, |x| x.1);
            let tail = tail.strip_prefix("TypeError: ").unwrap_or(tail);
            let e = str_of(v, "error");
            if e != tail && !(e.starts_with("Request cannot be constructed") && msg.contains("includes credentials")) {
                errs.push(format!("{id}: TypeError '{e}', Chromium '{msg}'"));
            }
        }
        (kind, verdict) => {
            errs.push(format!("{id}: tool {verdict}, Chromium {kind} {}", json::to_string(&arr(result.to_vec()))))
        }
    }
    match verdict {
        "readable" | "headers_hidden" => "readable",
        "blocked" => "blocked",
        "invalid_request" => "invalid",
        "network_error" => "network",
        _ => "other",
    }
}

fn report(errs: &[String]) {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for e in errs {
        let fam: String = e.split(':').nth(1).unwrap_or("").chars().take(20).collect();
        let k = seen.entry(fam).or_insert(0);
        *k += 1;
        if *k <= 5 {
            eprintln!("{e}");
        }
    }
}

#[test]
fn chromium_record() {
    let (version, cases) = load();
    // The tool names the browser its answers follow.
    let major = version.split('.').next().unwrap();
    assert_eq!(
        devfacts::tools::cors::BROWSER,
        format!("Chromium {major}"),
        "corsguard's record moved to another Chromium"
    );
    let caller = Caller::new();
    let mut errs = Vec::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &cases {
        let v = caller.call(&args(c, true));
        *counts.entry(check(c, &v, &mut errs)).or_default() += 1;
    }
    report(&errs);
    assert!(errs.is_empty(), "{} differences from Chromium", errs.len());
    assert_eq!(counts.get("other"), None, "a case ended incomplete: {counts:?}");
    println!(
        "oracle: {} cases through cors_check = Chromium {version} (requests, sent headers, outcome, readable headers, console message): {} readable, {} blocked, {} TypeError, {} network error",
        cases.len(),
        counts.get("readable").unwrap_or(&0),
        counts.get("blocked").unwrap_or(&0),
        counts.get("invalid").unwrap_or(&0),
        counts.get("network").unwrap_or(&0)
    );
}

/// The `set`, `remove` and `status` fixes written into a server answer.
fn apply_to(ex: &mut (usize, Vec<(String, String)>), fix: &Json) {
    let (kind, header, value) = (str_of(fix, "kind"), str_of(fix, "header"), str_of(fix, "value"));
    match kind {
        "status" => ex.0 = value.parse().unwrap(),
        "set" | "remove" => {
            if header == "Vary" {
                return;
            }
            ex.1.retain(|(k, _)| !k.eq_ignore_ascii_case(header));
            if kind == "set" {
                ex.1.push((header.to_string(), value.to_string()));
            }
        }
        _ => {}
    }
}

/// hops argument <-> (status, headers) per slot.
type Slot = Option<(usize, Vec<(String, String)>)>;

fn slots_of(args: &Json) -> Vec<(Slot, Slot)> {
    let slot = |e: Option<&Json>| -> Slot {
        match e {
            None | Some(Json::Null) => None,
            Some(e) => Some((
                num_of(e, "status"),
                arr_of(e, "headers")
                    .iter()
                    .map(|p| {
                        let p = as_array(p).unwrap();
                        (as_str(&p[0]).unwrap().to_string(), as_str(&p[1]).unwrap().to_string())
                    })
                    .collect(),
            )),
        }
    };
    get_array(args, "hops").iter().map(|h| (slot(get(h, "preflight")), slot(get(h, "response")))).collect()
}

fn get_array<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    get(v, key).and_then(as_array).unwrap_or(&[])
}

fn with_slots(args: &Json, slots: &[(Slot, Slot)], granted: bool) -> Json {
    let ex = |sl: &Slot| match sl {
        None => null(),
        Some((st, h)) => {
            obj(vec![("status", n(*st)), ("headers", arr(h.iter().map(|(k, x)| arr(vec![s(k), s(x)])).collect()))])
        }
    };
    let hops = arr(slots.iter().map(|(p, r)| obj(vec![("preflight", ex(p)), ("response", ex(r))])).collect());
    let Json::Object(pairs) = args else { panic!() };
    let mut out: Vec<(String, Json)> =
        pairs.iter().filter(|(k, _)| k != "hops" && !(granted && k == "local_network")).cloned().collect();
    out.push(("hops".into(), hops));
    if granted {
        out.push(("local_network".into(), s("granted")));
    }
    Json::Object(out)
}

/// Writes every fix of `fixes` into `slots`; true if a page fix asks for the
/// Local Network Access permission.
fn apply(slots: &mut Vec<(Slot, Slot)>, fixes: &[Json]) -> bool {
    let mut granted = false;
    for f in fixes {
        if str_of(f, "on") == "page" {
            granted |= str_of(f, "header") == "(permission)";
            continue;
        }
        let hop = num_of(f, "hop");
        while slots.len() <= hop {
            slots.push((None, None));
        }
        let pre = str_of(f, "on") == "preflight";
        let slot = if pre { &mut slots[hop].0 } else { &mut slots[hop].1 };
        let ex = slot.get_or_insert_with(|| {
            if pre {
                (204, vec![("Content-Length".into(), "0".into())])
            } else {
                (200, vec![("Content-Length".into(), "2".into())])
            }
        });
        apply_to(ex, f);
    }
    granted
}

#[test]
fn requirements_make_the_request_readable() {
    let (_, cases) = load();
    let caller = Caller::new();
    let (mut checked, mut same_origin, mut invalid, mut insecure) = (0, 0, 0, 0);
    let mut bad = Vec::new();
    for c in &cases {
        let a = args(c, false);
        let v = caller.call(&a);
        match str_of(&v, "verdict") {
            "invalid_request" => {
                invalid += 1;
                continue;
            }
            "requirements" => {}
            other => panic!("{}: requirements mode gave {other}", c.id),
        }
        if !bool_of(get(&v, "request").unwrap(), "cross_origin") {
            same_origin += 1;
            assert!(arr_of(&v, "fixes").is_empty(), "{}: same-origin request with fixes", c.id);
            continue;
        }
        // network ends with the request itself, after the preflight if any
        let net = arr_of(&v, "network");
        let preflight = bool_of(get(&v, "preflight").unwrap(), "needed");
        let kinds: Vec<bool> = net.iter().map(|r| bool_of(r, "preflight")).collect();
        let want_kinds = if preflight { vec![true, false] } else { vec![false] };
        if kinds != want_kinds && !arr_of(&v, "fixes").iter().any(|f| str_of(f, "header") == "(secure context)") {
            bad.push(format!("{}: requirements network {kinds:?}", c.id));
        }
        let mut slots = vec![(None, Some((200, vec![("Content-Length".to_string(), "2".to_string())])))];
        let granted = apply(&mut slots, arr_of(&v, "fixes"));
        let got = caller.call(&with_slots(&a, &slots, granted));
        if str_of(&got, "verdict") == "blocked"
            && str_of(get(&got, "failure").unwrap(), "error") == "InsecureLocalNetwork"
        {
            insecure += 1;
            continue;
        }
        checked += 1;
        if !matches!(str_of(&got, "verdict"), "readable" | "headers_hidden") {
            bad.push(format!(
                "{}: {} {}",
                c.id,
                str_of(&got, "verdict"),
                json::to_string(get(&got, "failure").unwrap())
            ));
        }
        // read headers are listed in Expose-Headers; the answers in the corpus
        // do not carry them, so headers_hidden is the most this proves.
    }
    for b in bad.iter().take(10) {
        eprintln!("{b}");
    }
    assert!(bad.is_empty(), "{} cases not readable with the required headers", bad.len());
    println!(
        "oracle: requirements of {checked} cross-origin requests through cors_check make them readable ({same_origin} same-origin, {invalid} invalid, {insecure} from an insecure public page to a more private address space, which no header fixes)"
    );
}

#[test]
fn fixes_repair_blocked_responses() {
    let (_, cases) = load();
    let caller = Caller::new();
    let (mut blocked, mut repaired) = (0, 0);
    let mut unfixable: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad = Vec::new();
    for c in &cases {
        let a = args(c, true);
        let mut v = caller.call(&a);
        if str_of(&v, "verdict") != "blocked" {
            continue;
        }
        blocked += 1;
        let mut slots = slots_of(&a);
        let mut granted = false;
        let mut rounds = 0;
        while str_of(&v, "verdict") == "blocked" {
            let failure = get(&v, "failure").unwrap().clone();
            let fixes = arr_of(&v, "fixes").to_vec();
            if fixes.is_empty() || fixes.iter().all(|f| str_of(f, "header") == "(secure context)") {
                *unfixable.entry(str_of(&failure, "error").to_string()).or_default() += 1;
                break;
            }
            rounds += 1;
            if rounds > 8 {
                bad.push(format!("{}: still blocked after 8 rounds", c.id));
                break;
            }
            granted |= apply(&mut slots, &fixes);
            let next = caller.call(&with_slots(&a, &slots, granted));
            if str_of(&next, "verdict") == "blocked" {
                let nf = get(&next, "failure").unwrap();
                if (num_of(nf, "hop"), str_of(nf, "stage"), str_of(nf, "error"))
                    == (num_of(&failure, "hop"), str_of(&failure, "stage"), str_of(&failure, "error"))
                {
                    bad.push(format!("{}: the fixes did not move the failure {}", c.id, str_of(&failure, "error")));
                    break;
                }
            }
            v = next;
        }
        match str_of(&v, "verdict") {
            "readable" | "headers_hidden" => repaired += 1,
            "blocked" => {}
            other => bad.push(format!("{}: repair ended {other}", c.id)),
        }
    }
    for b in bad.iter().take(10) {
        eprintln!("{b}");
    }
    assert!(bad.is_empty(), "{} repairs went wrong", bad.len());
    let unfixed: usize = unfixable.values().sum();
    assert_eq!(repaired + unfixed, blocked);
    assert!(unfixable.keys().all(|k| k == "InsecureLocalNetwork"), "unfixable: {unfixable:?}");
    println!(
        "oracle: {repaired} of {blocked} blocked cases readable after applying cors_check's fixes ({unfixed} from an insecure public page to a more private address space, which no header fixes)"
    );
}
