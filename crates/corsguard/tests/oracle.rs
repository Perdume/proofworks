//! corsguard against Chromium: every case of `tests/data/corpus.jsonl` was run
//! through Chromium 158 (`research/corsguard/oracle/run.mjs`, record in
//! `tests/data/chromium.jsonl`). For each case corsguard must predict
//!
//! - every request the servers saw, in order (preflight or not, method, hop,
//!   `Origin`, `Access-Control-Request-Method`, `Access-Control-Request-Headers`),
//! - the request header values `fetch()` sent (forbidden ones dropped, repeats
//!   combined, `Content-Type` from the body),
//! - the outcome: readable (status and the exact list of header names
//!   `response.headers` shows), blocked, `TypeError` before sending, or a
//!   network error,
//! - Chromium's console message, byte for byte,
//! - for "repeat" cases, the same for a second fetch that may hit the
//!   preflight cache.

mod common;

use common::{Case, case_scenario, load, subst};
use corsguard::json::Json;
use corsguard::{Outcome, Session, Verdict};

fn requests_of(v: &Verdict) -> Vec<Json> {
    v.network
        .iter()
        .map(|n| {
            let o = |x: &Option<String>| x.as_ref().map_or(Json::Null, |s| Json::Str(s.clone()));
            Json::Arr(vec![Json::Str(n.method.clone()), Json::Num(n.hop as f64), o(&n.origin), o(&n.request_method), o(&n.request_headers)])
        })
        .collect()
}

fn check_result(id: &str, which: &str, v: &Verdict, result: &Json, console: &Json, errs: &mut Vec<String>) {
    let r = result.as_arr().unwrap();
    let kind = r[0].as_str().unwrap();
    let console = console.as_str().map(subst);
    match (&v.outcome, kind) {
        (Outcome::Readable { status, exposed, .. }, "ok") => {
            let want_status = r[1].as_f64().unwrap() as u16;
            let want: Vec<String> = r[2].as_arr().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
            if *status != want_status || *exposed != want {
                errs.push(format!("{id} {which}: readable {status} {exposed:?}, Chromium {want_status} {want:?}"));
            }
        }
        (Outcome::Blocked(b), "error") if r[1].as_str() == Some("TypeError: Failed to fetch") => {
            let got = &b.message;
            let ok = match &console {
                Some(c) if c == got => true,
                Some(c) if b.disallowed_headers.len() > 1 => {
                    // Chromium names one of the disallowed headers (hash order).
                    b.disallowed_headers.iter().any(|h| *c == got.replacen(&format!("field {} is", b.hint), &format!("field {h} is"), 1))
                }
                _ => false,
            };
            if !ok {
                errs.push(format!("{id} {which}: blocked\n    ours:     {got}\n    chromium: {}", console.unwrap_or_default()));
            }
            return;
        }
        (Outcome::NetworkError(_), "error") if r[1].as_str() == Some("TypeError: Failed to fetch") => {}
        (Outcome::InvalidRequest(e), "error") => {
            let msg = r[1].as_str().unwrap();
            let tail = msg.split_once("': ").map_or(msg, |x| x.1);
            let tail = tail.strip_prefix("TypeError: ").unwrap_or(tail);
            if e != tail && !(e.starts_with("Request cannot be constructed") && msg.contains("includes credentials")) {
                errs.push(format!("{id} {which}: TypeError '{e}', Chromium '{msg}'"));
            }
        }
        (o, _) => errs.push(format!("{id} {which}: corsguard {}, Chromium {}", short(o), Json::Arr(r.to_vec()).dump())),
    }
    if console.is_some() {
        errs.push(format!("{id} {which}: Chromium printed a CORS message, corsguard none: {}", console.unwrap()));
    }
}

fn short(o: &Outcome) -> String {
    match o {
        Outcome::Blocked(b) => format!("blocked {} ({})", b.error.name(), b.message),
        Outcome::Readable { status, exposed, .. } => format!("readable {status} {exposed:?}"),
        Outcome::InvalidRequest(e) => format!("invalid: {e}"),
        Outcome::NetworkError(e) => format!("network error: {e}"),
        Outcome::Incomplete { hop, needs } => format!("incomplete: hop {hop} {needs}"),
    }
}

fn check_sent(id: &str, c: &Case, v: &Verdict, sent: &Json, errs: &mut Vec<String>) {
    let Json::Obj(sent) = sent else { return };
    for (name, got) in sent {
        if name == "range" {
            // Chromium's HTTP cache re-serializes a Range header it can parse
            // ("Bytes= 0-1" goes out as "bytes=0-1"), after the CORS decision.
            continue;
        }
        let ours = v.request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
        let got = got.as_str().map(subst);
        let author: Vec<String> = c.headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| subst(v)).collect();
        let ok = match (&ours, &got) {
            (Some(o), Some(g)) => o == g,
            // Dropped (or never set): whatever arrived is not the page's value.
            (None, Some(g)) => !author.iter().any(|a| a.trim() == g),
            (None, None) => true,
            (Some(_), None) => false,
        };
        if !ok {
            errs.push(format!("{id}: request header {name}: corsguard {ours:?}, server received {got:?}"));
        }
    }
}

#[test]
fn chromium_record() {
    let (version, cases) = load();
    let mut errs = Vec::new();
    let mut counts = [0usize; 5];
    for c in &cases {
        let (sc, second) = case_scenario(c);
        let mut session = Session::new();
        let v = session.fetch(&sc);
        let mut net = requests_of(&v);
        let v2 = second.as_ref().map(|s2| session.fetch(s2));
        if let Some(v2) = &v2 {
            net.extend(requests_of(v2));
        }
        let want: Vec<Json> = c.record.get("requests").unwrap().as_arr().unwrap().to_vec();
        let want = Json::Arr(want).dump();
        let want = subst(&want);
        if Json::Arr(net.clone()).dump() != want {
            errs.push(format!("{}: requests\n    ours:     {}\n    chromium: {}", c.id, Json::Arr(net).dump(), want));
        }
        check_result(&c.id, "fetch", &v, c.record.get("result").unwrap(), c.record.get("console").unwrap_or(&Json::Null), &mut errs);
        if let (Some(v2), Some(sec)) = (&v2, c.record.get("second")) {
            check_result(&c.id, "second fetch", v2, sec.get("result").unwrap(), sec.get("console").unwrap_or(&Json::Null), &mut errs);
        }
        if let Some(sent) = c.record.get("sent") {
            check_sent(&c.id, c, &v, sent, &mut errs);
        }
        if c.record.get("extra_console").is_some() {
            errs.push(format!("{}: Chromium printed more CORS messages than fetches", c.id));
        }
        counts[match v.outcome {
            Outcome::Readable { .. } => 0,
            Outcome::Blocked(_) => 1,
            Outcome::InvalidRequest(_) => 2,
            Outcome::NetworkError(_) => 3,
            Outcome::Incomplete { .. } => 4,
        }] += 1;
    }
    let mut seen = std::collections::BTreeMap::new();
    for e in &errs {
        let fam: String = e.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let n = seen.entry(fam).or_insert(0);
        *n += 1;
        if *n <= 6 {
            eprintln!("{e}");
        }
    }
    eprintln!("mismatches per family: {seen:?}");
    assert!(errs.is_empty(), "{} mismatches with Chromium", errs.len());
    println!(
        "oracle: {} cases = Chromium {version} (requests, sent headers, outcome, readable headers, console message): {} readable, {} blocked, {} TypeError, {} network error",
        cases.len(),
        counts[0],
        counts[1],
        counts[2],
        counts[3]
    );
    assert_eq!(counts[4], 0, "a case ran out of responses");
}
