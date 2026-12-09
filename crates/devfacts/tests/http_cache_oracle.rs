//! http_cache_check against the real programs, through the tool's own
//! arguments: httpcache's recorded corpus (6,036 scenarios, every answer of
//! npm http-cache-semantics 4.3.0 recorded from the library itself) and its
//! Chromium 158 record (59 exchanges replayed in the browser's HTTP cache).
//! Each scenario goes in as a client would write it (request, response,
//! cache, received_at, response_delay_seconds, response_age_seconds,
//! next_request, validation_response); the library's answers must come back
//! number for number in `http_cache_semantics`, the RFC 9111 answers must be
//! the engine's, and every timeline must hold at every second checked.

mod common;
use common::*;
use httpcache::json as hjson;
use httpcache::{CacheKind, EPOCH, Outcome, Profile, Scenario, date, evaluate, evaluate_core, scenario_from_json};

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../httpcache/tests/data");

fn pairs(h: &[(String, String)]) -> Json {
    arr(h.iter().map(|(k, v)| arr(vec![s(k.clone()), s(v.clone())])).collect())
}

/// The tool arguments that describe `sc` (and, with `next`, its repeat request).
fn args_for(sc: &Scenario, next: bool) -> Json {
    let mut a = vec![
        (
            "request",
            obj(vec![
                ("method", s(sc.request.method.clone())),
                ("url", sc.request.url.clone().map_or(null(), s)),
                ("headers", pairs(&sc.request.headers)),
            ]),
        ),
        ("response", obj(vec![("status", n(sc.response.status as usize)), ("headers", pairs(&sc.response.headers))])),
        ("cache", s(sc.cache.name())),
        ("received_at", n(sc.response_time as usize)),
        ("response_delay_seconds", n((sc.response_time - sc.request_time) as usize)),
        ("response_age_seconds", n((sc.now - sc.response_time) as usize)),
    ];
    if let (true, Some(x)) = (next, &sc.next) {
        a.push(("next_request", obj(vec![("method", s(x.method.clone())), ("headers", pairs(&x.headers))])));
    }
    if let Some(v) = &sc.validation {
        a.push(("validation_response", obj(vec![("status", n(v.status as usize)), ("headers", pairs(&v.headers))])));
    }
    obj(a)
}

fn num(v: &Json, key: &str) -> f64 {
    match get(v, key) {
        Some(Json::Number(x)) => *x,
        other => panic!("{key}: expected a number, got {other:?}"),
    }
}

fn opt_str(v: &Json, key: &str) -> Option<String> {
    match get(v, key) {
        Some(Json::String(t)) => Some(t.clone()),
        Some(Json::Null) | None => None,
        other => panic!("{key}: expected a string or null, got {other:?}"),
    }
}

fn hnum(r: &hjson::Json, k: &str) -> f64 {
    r.get(k).and_then(hjson::Json::as_f64).unwrap_or_else(|| panic!("record: {k}"))
}

fn hbool(r: &hjson::Json, k: &str) -> bool {
    r.get(k).and_then(hjson::Json::as_bool).unwrap_or_else(|| panic!("record: {k}"))
}

fn hstr(r: &hjson::Json, k: &str) -> Option<String> {
    r.get(k).and_then(hjson::Json::as_str).map(String::from)
}

fn ms(seconds: f64) -> f64 {
    (seconds * 1000.0).round()
}

#[test]
fn http_cache_semantics_through_the_tool() {
    let corpus = std::fs::read_to_string(format!("{DATA}/corpus.jsonl")).unwrap();
    let record = std::fs::read_to_string(format!("{DATA}/hcs.jsonl")).unwrap();
    let mut rec = record.lines();
    let meta = hjson::parse(rec.next().unwrap()).unwrap();
    let version = hstr(&meta, "http-cache-semantics").unwrap();
    assert_eq!(format!("http-cache-semantics {version}"), devfacts::tools::cache::LIBRARY, "the record names another release");
    let (mut cases, mut stored, mut repeats, mut revalidations, mut differ, mut explained) = (0, 0, 0, 0, 0, 0);
    let mut bad = Vec::new();
    for (line, r) in corpus.lines().zip(rec.by_ref()) {
        let c = hjson::parse(line).unwrap();
        let r = hjson::parse(r).unwrap();
        let id = hstr(&c, "id").unwrap();
        assert_eq!(hstr(&r, "id").as_deref(), Some(id.as_str()), "record out of step with the corpus");
        let sc = scenario_from_json(&c).unwrap();
        let has_next = sc.next.is_some();
        let got = ok("http_cache_check", args_for(&sc, true));
        let caches = arr_of(&got, "caches");
        assert_eq!(caches.len(), 1, "{id}: one cache asked for");
        let entry = &caches[0];
        let h = get(entry, "http_cache_semantics").unwrap();
        cases += 1;
        let mut wrong = Vec::new();
        // storable(), maxAge(), age(), stale(), timeToLive()
        let storable = hbool(&r, "storable");
        if bool_of(h, "storable") != storable {
            wrong.push(format!("storable {} vs {storable}", bool_of(h, "storable")));
        }
        for (ours, theirs) in [("lifetime_seconds", "max_age"), ("current_age", "age")] {
            if num(h, ours) != hnum(&r, theirs) {
                wrong.push(format!("{ours} {} vs {theirs} {}", num(h, ours), hnum(&r, theirs)));
            }
        }
        if bool_of(h, "fresh") == hbool(&r, "stale") {
            wrong.push(format!("fresh {} vs stale {}", bool_of(h, "fresh"), hbool(&r, "stale")));
        }
        if ms(num(h, "ttl_seconds")) != hnum(&r, "ttl") {
            wrong.push(format!("ttl {} s vs {} ms", num(h, "ttl_seconds"), hnum(&r, "ttl")));
        }
        stored += storable as usize;
        // evaluateRequest(): served from the cache, and the revalidation it asks for
        if has_next && storable {
            repeats += 1;
            let outcome = str_of(h, "outcome");
            let (inm, ims) = (opt_str(h, "if_none_match"), opt_str(h, "if_modified_since"));
            let ours = match outcome {
                "fresh" | "stale" => (true, None),
                "stale-while-revalidate" => (true, Some((false, inm, ims))),
                "validate" | "forward" | "write-through" => (false, Some((true, inm, ims))),
                _ => (false, None),
            };
            let reval = match r.get("reval") {
                Some(hjson::Json::Null) | None => None,
                Some(x) => Some((hbool(x, "sync"), hstr(x, "inm"), hstr(x, "ims"))),
            };
            let theirs = (hbool(&r, "hit"), reval);
            if ours != theirs {
                wrong.push(format!("repeat {ours:?} vs {theirs:?}"));
            }
        }
        // revalidatedPolicy()
        if let (Some(x), true) = (r.get("revalidated"), storable) {
            revalidations += 1;
            let ours = get(h, "revalidated").filter(|v| **v != Json::Null).expect("revalidated");
            let (m, d) = (hbool(x, "matches"), hbool(x, "modified"));
            if (bool_of(ours, "selected"), bool_of(ours, "modified")) != (m, d) {
                wrong.push(format!("revalidated selected/modified vs {m}/{d}"));
            } else if m || d {
                let mine = (
                    bool_of(ours, "storable"),
                    num(ours, "lifetime_seconds"),
                    num(ours, "current_age"),
                    !bool_of(ours, "fresh"),
                    ms(num(ours, "ttl_seconds")),
                );
                let theirs =
                    (hbool(x, "storable"), hnum(x, "max_age"), hnum(x, "age"), hbool(x, "stale"), hnum(x, "ttl"));
                if mine != theirs {
                    wrong.push(format!("updated {mine:?} vs {theirs:?}"));
                }
            }
        }
        // The RFC 9111 side is the engine's answer for the same exchange.
        let v = evaluate(&sc, Profile::RFC9111);
        let rfc = (
            bool_of(entry, "storable"),
            num(entry, "lifetime_seconds"),
            num(get(entry, "age").unwrap(), "current_age"),
            get(entry, "reuse").filter(|x| **x != Json::Null).map(|x| {
                (str_of(x, "outcome").to_string(), opt_str(x, "if_none_match"), opt_str(x, "if_modified_since"))
            }),
        );
        let engine = (
            v.storable,
            v.lifetime,
            v.age.current_age,
            v.reuse
                .as_ref()
                .filter(|_| v.storable && has_next)
                .map(|x| (x.outcome.name().to_string(), x.if_none_match.clone(), x.if_modified_since.clone())),
        );
        let rfc = if has_next { rfc } else { (rfc.0, rfc.1, rfc.2, None) };
        if rfc != engine {
            wrong.push(format!("RFC 9111 {rfc:?} vs engine {engine:?}"));
        }
        if arr_of(&got, "findings").len() != v.findings.len() {
            wrong.push(String::from("findings differ from the engine's"));
        }
        let differs = arr_of(h, "differs");
        if !differs.is_empty() {
            differ += 1;
            explained += !arr_of(h, "quirks").is_empty() as usize;
        }
        if !wrong.is_empty() {
            bad.push(format!("{id}: {}", wrong.join("; ")));
        }
    }
    assert!(rec.next().is_none(), "record has more lines than the corpus");
    println!(
        "oracle: http_cache_check: {cases} recorded scenarios through the tool, {stored} storable, {repeats} repeat requests, {revalidations} revalidations: {} differ from http-cache-semantics {version}; {differ} where the library departs from RFC 9111, {explained} with the quirks that cause it",
        bad.len()
    );
    assert!(bad.is_empty(), "{} mismatches, first:\n{}", bad.len(), bad[..bad.len().min(8)].join("\n"));
    assert!(explained * 100 >= differ * 95, "too few departures name their quirks: {explained} of {differ}");
}

// ---------------------------------------------------------------------------
// Chromium
// ---------------------------------------------------------------------------

const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const LONG: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The date forms of httpcache's research/httpcache/chromium/run.mjs.
fn fmt(t: i64, kind: &str) -> String {
    let days = t.div_euclid(86400);
    let secs = t.rem_euclid(86400);
    let (y, m, d) = date::civil(days);
    let w = days.rem_euclid(7) as usize;
    let time = format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60);
    let imf = format!("{}, {:02} {} {} {}", DAYS[w], d, MONTHS[m as usize - 1], y, time);
    match kind {
        "imf" => format!("{imf} GMT"),
        "rfc850" => format!("{}, {:02}-{}-{:02} {} GMT", LONG[w], d, MONTHS[m as usize - 1], y % 100, time),
        "asctime" => format!("{} {} {:>2} {} {}", DAYS[w], MONTHS[m as usize - 1], d, time, y),
        "plus0000" => format!("{imf} +0000"),
        "utc" => format!("{imf} UTC"),
        "lower" => format!("{imf} GMT").to_lowercase(),
        "iso" => format!("{y}-{m:02}-{d:02}T{time}Z"),
        _ => panic!("unknown date format {kind}"),
    }
}

/// Fills `{date}`, `{date-120}`, `{date+600:rfc850}`.
fn fill(text: &str, now: i64) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("{date") {
        out.push_str(&rest[..i]);
        let end = i + rest[i..].find('}').expect("closing brace");
        let inner = &rest[i + 5..end];
        let (off, kind) = inner.split_once(':').unwrap_or((inner, "imf"));
        let off: i64 = if off.is_empty() { 0 } else { off.parse().expect("offset") };
        out.push_str(&fmt(now + off, kind));
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

#[test]
fn chromium_through_the_tool() {
    let cases = std::fs::read_to_string(format!("{DATA}/chromium-cases.jsonl")).unwrap();
    let record = std::fs::read_to_string(format!("{DATA}/chromium.jsonl")).unwrap();
    let mut rec = record.lines();
    let meta = hjson::parse(rec.next().unwrap()).unwrap();
    let version = hstr(&meta, "chromium").unwrap();
    assert!(version.starts_with("158."), "the record is from Chromium {version}, the notes name {}", devfacts::tools::cache::BROWSER);
    let (mut agree, mut noted) = (0, 0);
    let mut bad = Vec::new();
    for (line, r) in cases.lines().zip(rec.by_ref()) {
        let c = hjson::parse(&fill(line, EPOCH)).unwrap();
        let r = hjson::parse(r).unwrap();
        let id = hstr(&c, "id").unwrap();
        assert_eq!(hstr(&r, "id").as_deref(), Some(id.as_str()), "record out of order");
        let mut sc = scenario_from_json(&c).unwrap();
        sc.cache = CacheKind::Private;
        let got = ok("http_cache_check", args_for(&sc, true));
        let entry = &arr_of(&got, "caches")[0];
        let notes: Vec<String> = arr_of(entry, "chromium").iter().map(|x| str_of(x, "rule").to_string()).collect();
        if c.get("chromium").is_some() {
            noted += 1;
            if notes.is_empty() {
                bad.push(format!("{id}: Chromium departs here ({}), the tool says nothing", hstr(&c, "chromium").unwrap()));
            }
            continue;
        }
        if !notes.is_empty() {
            bad.push(format!("{id}: Chromium does what RFC 9111 says, the tool notes {notes:?}"));
        }
        // What Chromium did: the outcome, the validators, and the field.
        let header =
            |name: &str| sc.response.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
        let lm = header("last-modified");
        let field = hstr(&c, "field");
        let withheld: Vec<String> = arr_of(entry, "withheld")
            .iter()
            .map(|x| match x {
                Json::String(f) => f.clone(),
                other => panic!("withheld: {other:?}"),
            })
            .collect();
        let reuse = get(entry, "reuse").filter(|x| **x != Json::Null);
        let want = match reuse {
            None => ("forward".to_string(), None, None, field.as_deref().and_then(header)),
            Some(x) => {
                let inm = opt_str(x, "if_none_match");
                let ims = opt_str(x, "if_modified_since").map(|v| if Some(&v) == lm.as_ref() { "{last-modified}".into() } else { v });
                let cached = field.as_deref().and_then(|f| {
                    if withheld.iter().any(|w| w.eq_ignore_ascii_case(f)) { None } else { header(f) }
                });
                match str_of(x, "outcome") {
                    "fresh" | "stale" => ("fresh".to_string(), None, None, cached),
                    "stale-while-revalidate" => ("stale-while-revalidate".to_string(), inm, ims, cached),
                    "validate" if inm.is_some() || ims.is_some() => {
                        ("validate".to_string(), inm, ims, field.as_deref().and_then(header))
                    }
                    _ => ("forward".to_string(), None, None, field.as_deref().and_then(header)),
                }
            }
        };
        let seen_field = r.get("field").and_then(hjson::Json::as_arr).and_then(|f| f[1].as_str().map(String::from));
        let seen = (hstr(&r, "outcome").unwrap(), hstr(&r, "inm"), hstr(&r, "ims"), seen_field);
        if seen == want {
            agree += 1;
        } else {
            bad.push(format!("{id}: Chromium {seen:?}, the tool {want:?}"));
        }
    }
    assert!(rec.next().is_none(), "record has more lines than cases");
    println!(
        "oracle: http_cache_check (Chromium {version}): {agree} exchanges answered as Chromium did, {noted} departures each named in the chromium notes, {} wrong",
        bad.len()
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// ---------------------------------------------------------------------------
// timelines
// ---------------------------------------------------------------------------

/// Every timeline the tool returns for the corpus holds at every second up
/// to 400 s after receipt, at each boundary and two seconds around it, and
/// at 60 more random seconds up to twice the last boundary.
#[test]
fn timelines_hold_second_by_second() {
    let corpus = std::fs::read_to_string(format!("{DATA}/corpus.jsonl")).unwrap();
    let mut rng: u64 = 0x5eed_cafe;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let (mut lines, mut checked, mut changes) = (0, 0usize, 0);
    let mut bad = Vec::new();
    for line in corpus.lines() {
        let c = hjson::parse(line).unwrap();
        let mut sc = scenario_from_json(&c).unwrap();
        if sc.next.is_none() {
            sc.next = Some(sc.request.clone());
        }
        sc.validation = None;
        let got = ok("http_cache_check", args_for(&sc, true));
        let entry = &arr_of(&got, "caches")[0];
        let tl: Vec<(i64, String)> = arr_of(entry, "timeline")
            .iter()
            .map(|x| (num(x, "from_seconds") as i64, str_of(x, "outcome").to_string()))
            .collect();
        if !bool_of(entry, "storable") {
            assert!(tl.is_empty(), "a response that is not stored has no timeline");
            continue;
        }
        lines += 1;
        changes += tl.len() - 1;
        assert_eq!(tl[0].0, 0, "a timeline starts at receipt");
        let expect = |t: i64| tl.iter().rev().find(|(from, _)| *from <= t).map(|(_, o)| o.clone()).unwrap();
        let last = tl.last().unwrap().0;
        let mut ts: Vec<i64> = (0..=400).collect();
        for (from, _) in &tl {
            ts.extend((from - 2..=from + 2).filter(|t| *t >= 0));
        }
        for _ in 0..60 {
            ts.push((next() % (2 * last as u64 + 2)) as i64);
        }
        // the repeat request itself
        let at = sc.now - sc.response_time;
        ts.push(at);
        for t in ts {
            let probe = Scenario { now: sc.response_time + t, ..sc.clone() };
            let o = evaluate_core(&probe, Profile::RFC9111).reuse.map_or(Outcome::Forward, |r| r.outcome);
            checked += 1;
            if o.name() != expect(t) {
                bad.push(format!("{}: at +{t} s the engine says {}, the timeline {} ({tl:?})", hstr(&c, "id").unwrap(), o.name(), expect(t)));
                break;
            }
        }
        let reuse = get(entry, "reuse").unwrap();
        assert_eq!(str_of(reuse, "outcome"), expect(at), "the repeat request lies on the timeline");
    }
    println!("oracle: http_cache_check timelines: {lines} stored responses, {changes} changes of outcome, {checked} moments re-evaluated: {} wrong", bad.len());
    assert!(bad.is_empty(), "{}", bad[..bad.len().min(8)].join("\n"));
}
