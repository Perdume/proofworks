//! Scenarios in and verdicts out as JSON (the CLI's `--scenario` and
//! `--json`, the oracle corpus, devfacts).
//!
//! ```json
//! {"cache": "shared",
//!  "request": {"method": "GET", "url": "https://example.com/a", "headers": [["Accept-Encoding", "gzip"]]},
//!  "response": {"status": 200, "headers": [["Cache-Control", "max-age=60"]]},
//!  "request_time": 1767225600, "response_time": 1767225600,
//!  "after": 30,
//!  "next": {"headers": [["Accept-Encoding", "gzip"]]}}
//! ```
//!
//! Headers are `[name, value]` pairs (or an object). Times are Unix seconds:
//! `request_time` defaults to 2026-01-01T00:00:00Z, `response_time` to
//! `request_time`, `now` to `response_time + after` (`after` defaults to 0).
//! `next` defaults its method to the stored request's; `"next": true` repeats
//! the stored request. `validation` (status defaults to 304) is the origin's
//! answer to the revalidation sent at `now`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::json::{Json, obj, s};
use crate::{CacheKind, EPOCH, Headers, Request, Response, Scenario, Step, Verdict};

fn headers(v: Option<&Json>) -> Result<Headers, String> {
    match v {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(Json::Arr(a)) => a
            .iter()
            .map(|p| match p.as_arr() {
                Some([Json::Str(k), Json::Str(v)]) => Ok((k.clone(), v.clone())),
                _ => Err(String::from("each header is a [name, value] pair of strings")),
            })
            .collect(),
        Some(Json::Obj(o)) => o
            .iter()
            .map(|(k, v)| match v {
                Json::Str(v) => Ok((k.clone(), v.clone())),
                _ => Err(format!("header {k}: value is not a string")),
            })
            .collect(),
        _ => Err(String::from("headers: expected an array of [name, value] pairs")),
    }
}

fn int(v: Option<&Json>, name: &str) -> Result<Option<i64>, String> {
    match v {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Num(n)) if n.abs() < 1e15 && *n == (*n as i64) as f64 => Ok(Some(*n as i64)),
        _ => Err(format!("{name}: expected an integer (Unix seconds)")),
    }
}

fn request(v: &Json, default_method: &str) -> Result<Request, String> {
    let method = match v.get("method") {
        None | Some(Json::Null) => default_method.to_string(),
        Some(Json::Str(m)) => m.clone(),
        _ => return Err(String::from("method: expected a string")),
    };
    let url = v.get("url").and_then(Json::as_str).map(String::from);
    Ok(Request { method, url, headers: headers(v.get("headers"))? })
}

fn response(r: &Json, default_status: u16, what: &str) -> Result<Response, String> {
    let status = match r.get("status") {
        None | Some(Json::Null) => default_status,
        Some(Json::Num(n)) if (100.0..=999.0).contains(n) && *n == (*n as u16) as f64 => *n as u16,
        _ => return Err(format!("{what}.status: expected 100-999")),
    };
    Ok(Response { status, headers: headers(r.get("headers"))? })
}

/// Reads one scenario object.
pub fn scenario_from_json(v: &Json) -> Result<Scenario, String> {
    if !matches!(v, Json::Obj(_)) {
        return Err(String::from("a scenario is a JSON object"));
    }
    let cache = match v.get("cache").and_then(Json::as_str) {
        None => CacheKind::Private,
        Some(c) => CacheKind::parse(c).ok_or_else(|| format!("cache: '{c}' is not shared or private"))?,
    };
    let req = match v.get("request") {
        None | Some(Json::Null) => Request::default(),
        Some(r) => request(r, "GET")?,
    };
    let res = match v.get("response") {
        None | Some(Json::Null) => Response::default(),
        Some(r) => response(r, 200, "response")?,
    };
    let validation = match v.get("validation") {
        None | Some(Json::Null) => None,
        Some(r) => Some(response(r, 304, "validation")?),
    };
    let request_time = int(v.get("request_time"), "request_time")?.unwrap_or(EPOCH);
    let response_time = int(v.get("response_time"), "response_time")?.unwrap_or(request_time);
    let after = int(v.get("after"), "after")?.or(int(v.get("response_age_seconds"), "response_age_seconds")?).unwrap_or(0);
    let now = int(v.get("now"), "now")?.unwrap_or(response_time + after);
    let next = match v.get("next") {
        None | Some(Json::Null) | Some(Json::Bool(false)) => None,
        Some(Json::Bool(true)) => Some(req.clone()),
        Some(n) => Some(request(n, &req.method)?),
    };
    Ok(Scenario { cache, request: req, response: res, request_time, response_time, now, next, validation })
}

fn steps(v: &[Step]) -> Json {
    Json::Arr(v.iter().map(|x| obj(vec![("rule", s(x.rule)), ("clause", s(x.clause)), ("text", s(x.text.clone()))])).collect())
}

fn opt(v: &Option<String>) -> Json {
    v.as_ref().map_or(Json::Null, |x| s(x.clone()))
}

/// The verdict as one JSON object (the README documents the fields).
pub fn verdict_to_json(v: &Verdict, model: &str) -> Json {
    let a = &v.age;
    let reuse = match &v.reuse {
        None => Json::Null,
        Some(r) => obj(vec![
            ("outcome", s(r.outcome.name())),
            ("served_from_cache", Json::Bool(r.outcome.served_from_cache())),
            ("if_none_match", opt(&r.if_none_match)),
            ("if_modified_since", opt(&r.if_modified_since)),
            ("steps", steps(&r.steps)),
        ]),
    };
    obj(vec![
        ("model", s(model)),
        ("cache", s(v.cache.name())),
        ("storable", Json::Bool(v.storable)),
        ("store", steps(&v.store)),
        ("lifetime", Json::Num(v.lifetime)),
        ("source", s(v.source.name())),
        ("freshness", steps(&v.freshness)),
        (
            "age",
            obj(vec![
                ("age_value", Json::Num(a.age_value)),
                ("apparent_age", Json::Num(a.apparent_age)),
                ("corrected_age_value", Json::Num(a.corrected_age_value)),
                ("corrected_initial_age", Json::Num(a.corrected_initial_age)),
                ("resident_time", Json::Num(a.resident_time)),
                ("current_age", Json::Num(a.current_age)),
            ]),
        ),
        ("fresh", Json::Bool(v.fresh)),
        ("ttl_ms", Json::Num(v.ttl_ms)),
        ("reuse", reuse),
        ("withheld", Json::Arr(v.withheld.iter().map(|f| s(f.clone())).collect())),
        ("revalidated", match &v.revalidated {
            None => Json::Null,
            Some(r) => obj(vec![
                ("selected", Json::Bool(r.selected)),
                ("modified", Json::Bool(r.modified)),
                ("steps", steps(&r.steps)),
                ("headers", r.updated.as_ref().map_or(Json::Null, |u| Json::Arr(u.response.headers.iter().map(|(k, x)| Json::Arr(vec![s(k.clone()), s(x.clone())])).collect()))),
                ("storable", r.verdict.as_ref().map_or(Json::Null, |x| Json::Bool(x.storable))),
                ("lifetime", r.verdict.as_ref().map_or(Json::Null, |x| Json::Num(x.lifetime))),
                ("source", r.verdict.as_ref().map_or(Json::Null, |x| s(x.source.name()))),
                ("current_age", r.verdict.as_ref().map_or(Json::Null, |x| Json::Num(x.age.current_age))),
                ("ttl_ms", r.verdict.as_ref().map_or(Json::Null, |x| Json::Num(x.ttl_ms))),
            ]),
        }),
        ("quirks", Json::Arr(v.profile.quirks().map(|q| s(q.id())).collect())),
    ])
}

use alloc::vec;
