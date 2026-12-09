//! The Chromium oracle (research/httpcache/chromium): representative cases
//! (tests/data/chromium-cases.jsonl) that Chromium's HTTP cache ran
//! (tests/data/chromium.jsonl), each evaluated here as a private cache under
//! RFC 9111.
//!
//! A case without a `chromium` note must come out the same as the browser:
//! fresh / stale-while-revalidate / validate (with the same If-None-Match and
//! If-Modified-Since) / forward, and for a case that names a `field`, that
//! field present or withheld on the reused response. A case with a note must
//! differ, so a note never
//! outlives the difference it explains. `"latitude": true` marks a difference
//! where RFC 9111 allows both answers (the note says which clause); the others
//! are places where Chromium does not do what RFC 9111 asks.

use std::fs;

use httpcache::json::{self, Json};
use httpcache::{CacheKind, EPOCH, Outcome, Profile, date, evaluate, scenario_from_json};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const LONG: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The same formats as run.mjs `fmt`.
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

/// Fills `{date}`, `{date-120}`, `{date+600:rfc850}` with `now` as the date.
fn fill(text: &str, now: i64) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("{date") {
        out.push_str(&rest[..i]);
        let end = i + rest[i..].find('}').expect("closing brace");
        let inner = &rest[i + 5..end];
        let (off, kind) = match inner.split_once(':') {
            Some((o, k)) => (o, k),
            None => (inner, "imf"),
        };
        let off: i64 = if off.is_empty() { 0 } else { off.parse().expect("offset") };
        out.push_str(&fmt(now + off, kind));
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

type Seen = (String, Option<String>, Option<String>, Option<String>);

/// What the browser would observe if its cache followed RFC 9111: the
/// outcome, the validators sent, and the case's `field` on the second response.
fn predicted(c: &Json) -> Seen {
    let s = scenario_from_json(c).expect("scenario");
    assert_eq!(s.cache, CacheKind::Private);
    let v = evaluate(&s, Profile::RFC9111);
    let header = |name: &str| s.response.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
    let field = c.get("field").and_then(Json::as_str);
    let lm = header("last-modified");
    let r = match (&v.reuse, v.storable) {
        (Some(r), true) => r,
        _ => return ("forward".into(), None, None, field.and_then(header)),
    };
    let ims = r.if_modified_since.clone().map(|x| if Some(&x) == lm.as_ref() { "{last-modified}".into() } else { x });
    let from_cache = field.and_then(|f| if v.withheld.iter().any(|w| w.eq_ignore_ascii_case(f)) { None } else { header(f) });
    match r.outcome {
        Outcome::Fresh | Outcome::Stale => ("fresh".into(), None, None, from_cache),
        Outcome::StaleWhileRevalidate => ("stale-while-revalidate".into(), r.if_none_match.clone(), ims, from_cache),
        Outcome::Validate if r.if_none_match.is_some() || ims.is_some() => ("validate".into(), r.if_none_match.clone(), ims, field.and_then(header)),
        _ => ("forward".into(), None, None, field.and_then(header)),
    }
}

#[test]
fn chromium_agrees_with_rfc_9111_or_the_difference_is_explained() {
    let cases = fs::read_to_string(format!("{DIR}/chromium-cases.jsonl")).unwrap();
    let record = fs::read_to_string(format!("{DIR}/chromium.jsonl")).unwrap();
    let mut rec = record.lines();
    let version = json::parse(rec.next().unwrap()).unwrap();
    let version = version.get("chromium").and_then(Json::as_str).unwrap().to_string();
    let (mut agree, mut deviate, mut latitude, mut bad) = (0, 0, 0, Vec::new());
    for (line, r) in cases.lines().zip(rec.by_ref()) {
        let c = json::parse(&fill(line, EPOCH)).unwrap();
        let r = json::parse(r).unwrap();
        let id = c.get("id").and_then(Json::as_str).unwrap();
        assert_eq!(Some(id), r.get("id").and_then(Json::as_str), "record out of order");
        let opt = |k: &str| r.get(k).and_then(Json::as_str).map(String::from);
        let field = r.get("field").and_then(Json::as_arr).map(|f| {
            let first = f[0].as_str().map(String::from);
            assert!(first.is_some(), "{id}: the first response did not carry the field");
            f[1].as_str().map(String::from)
        });
        let seen = (opt("outcome").unwrap(), opt("inm"), opt("ims"), field.flatten());
        let want = predicted(&c);
        let note = c.get("chromium").and_then(Json::as_str);
        let lat = c.get("latitude").and_then(Json::as_bool).unwrap_or(false);
        match (seen == want, note) {
            (true, None) => agree += 1,
            (false, Some(_)) if lat => latitude += 1,
            (false, Some(_)) => deviate += 1,
            (true, Some(_)) => bad.push(format!("{id}: Chromium now agrees with RFC 9111 ({want:?}); drop the note")),
            (false, None) => bad.push(format!("{id}: Chromium {seen:?}, RFC 9111 {want:?}")),
        }
    }
    assert!(rec.next().is_none(), "record has more lines than cases");
    println!(
        "chromium: {} cases in Chromium {version}: {agree} as RFC 9111 says, {latitude} where RFC 9111 allows Chromium's answer too, {deviate} where Chromium deviates (each explained in chromium-cases.jsonl)",
        agree + latitude + deviate + bad.len()
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn date_formats_round_trip() {
    let t = EPOCH + 86400 * 40 + 3723;
    assert_eq!(fmt(t, "imf"), "Tue, 10 Feb 2026 01:02:03 GMT");
    assert_eq!(fmt(t, "imf"), httpcache::http_date(t));
    for k in ["imf", "rfc850", "asctime", "lower"] {
        assert_eq!(date::parse(&fmt(t, k), t), Some(t), "{k}");
    }
    for k in ["plus0000", "utc", "iso"] {
        assert_eq!(date::parse(&fmt(t, k), t), None, "{k}");
    }
    assert_eq!(fill("a {date-60} b {date+1:asctime}", t), format!("a {} b {}", fmt(t - 60, "imf"), fmt(t + 1, "asctime")));
}
