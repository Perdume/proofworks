//! httpcache command line: what an HTTP cache does with a response.

#[path = "../cli_std.rs"]
mod cli;

use std::fmt::Write as _;

use httpcache::json::{self, Json};
use httpcache::{
    CacheKind, EPOCH, Model, Outcome, Request, Response, Scenario, Severity, Verdict, date, evaluate, evaluate_core, scenario_from_json, verdict_to_json,
};

const HELP: &str = "httpcache - what an HTTP cache does with a response (RFC 9111), from the headers alone

Usage:
  httpcache [options] [FILE]
  httpcache [options] -R 'Name: value' ...
  httpcache --scenario FILE [--json]

FILE (or standard input) is a response head: the status line and header
lines, as `curl -sI URL` prints them (with several heads, the last one).
For a shared cache (CDN, proxy) and a private cache (browser), httpcache says
whether the response may be stored, its freshness lifetime and age, and,
with --after, what the cache does with a repeat request: reuse it, serve it
stale, revalidate it (with which If-None-Match / If-Modified-Since) or
forward the request. Every decision names its RFC clause.

Response:
  -R, --response-header 'N: V'   a response header (repeatable)
  -s, --status N            status code (default: the status line, else 200)
  --received WHEN           when the response arrived: an HTTP-date or Unix
                            seconds (default: its Date, else 2026-01-01T00:00:00Z)
  --delay SECONDS           how long the request took (request to response)

Request that fetched it:
  -X, --method METHOD       default GET
  -H, --header 'N: V'       a request header (repeatable)
  --url URL                 the request URI (POST responses need it)

Repeat request:
  --after SECONDS           ask about a repeat request SECONDS after receipt
  -N, --next-header 'N: V'  a header of the repeat request (repeatable;
                            default: the same headers as the first request)
  --next-method METHOD      default: the first request's method
  --304-header 'N: V'       the origin answers the revalidation with a 304
                            carrying this header (repeatable): show the
                            updated stored response
  --validation-status N     answer with this status instead of 304

Cache:
  --cache KIND              shared, private or both (default both)
  --model MODEL             rfc9111 (default) or http-cache-semantics (npm
                            library 4.3.0, used by got and npm)
  --compare                 also say where http-cache-semantics decides
                            differently, and which of its quirks causes it
  --expect [KIND:]WHAT      exit 1 unless WHAT holds: stored, not-stored,
                            fresh, stale, hit (repeat answered from the cache),
                            miss (repeat goes to the origin); repeatable

Other:
  --scenario FILE           JSON scenarios, one per line; - is standard input
                            (format: crates/httpcache/README.md)
  --json                    one JSON line per response or scenario
  --fail-on LEVEL           exit 1 on findings at LEVEL or above: low, medium,
                            high (default), never
  -h, --help                this help
  -V, --version             version

Exit status: 0 no finding at the --fail-on level and every --expect holds;
1 otherwise (or a scenario that cannot be read); 2 usage or input error.
";

fn header(arg: &str, flag: &str) -> (String, String) {
    match arg.find(':') {
        Some(i) => (arg[..i].trim().to_string(), arg[i + 1..].trim_matches([' ', '\t']).to_string()),
        None => cli::usage_error(format_args!("{flag} takes 'Name: value'")),
    }
}

/// The last response head in `text`: an optional status line, then header
/// lines up to a blank line.
fn parse_head(text: &str) -> Result<Response, String> {
    let mut heads: Vec<Response> = Vec::new();
    let mut cur: Option<Response> = None;
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if line.trim().is_empty() {
            if let Some(r) = cur.take() {
                heads.push(r);
            }
            continue;
        }
        if line.starts_with("HTTP/") {
            if let Some(r) = cur.take() {
                heads.push(r);
            }
            let status = line
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u16>().ok())
                .filter(|s| (100..=999).contains(s))
                .ok_or_else(|| format!("not a status line: {line}"))?;
            cur = Some(Response { status, headers: Vec::new() });
            continue;
        }
        let r = cur.get_or_insert_with(|| Response { status: 200, headers: Vec::new() });
        if line.starts_with([' ', '\t']) {
            // obsolete line folding: continue the previous value
            if let Some((_, v)) = r.headers.last_mut() {
                v.push(' ');
                v.push_str(line.trim());
                continue;
            }
        }
        match line.find(':') {
            Some(i) if i > 0 => r.headers.push((line[..i].trim().to_string(), line[i + 1..].trim_matches([' ', '\t']).to_string())),
            _ => return Err(format!("not a header line: {line}")),
        }
    }
    if let Some(r) = cur.take() {
        heads.push(r);
    }
    heads.pop().ok_or_else(|| String::from("no response head (status line and headers)"))
}

fn when(v: &str) -> i64 {
    if let Ok(n) = v.parse::<i64>() {
        return n;
    }
    date::parse(v, EPOCH).unwrap_or_else(|| cli::usage_error(format_args!("--received takes an HTTP-date or Unix seconds, not '{v}'")))
}

struct Expect {
    kind: Option<CacheKind>,
    what: String,
}

fn kind_label(k: CacheKind) -> &'static str {
    match k {
        CacheKind::Shared => "shared cache (CDN, proxy)",
        CacheKind::Private => "private cache (browser)",
    }
}

fn secs(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 { format!("{}", x as i64) } else { format!("{x:.1}") }
}

fn check_expect(e: &Expect, v: &Verdict) -> Option<String> {
    if e.kind.is_some_and(|k| k != v.cache) {
        return None;
    }
    let served = v.reuse.as_ref().map(|r| r.outcome.served_from_cache());
    let ok = match e.what.as_str() {
        "stored" => v.storable,
        "not-stored" => !v.storable,
        "fresh" => v.storable && v.fresh,
        "stale" => !(v.storable && v.fresh),
        "hit" => served == Some(true),
        "miss" => served != Some(true),
        _ => unreachable!(),
    };
    (!ok).then(|| format!("{}: expected {}", v.cache.name(), e.what))
}

fn report(out: &mut String, s: &Scenario, v: &Verdict, compare: Option<&Verdict>) {
    let _ = writeln!(out, "{}", kind_label(v.cache));
    let first = |steps: &[httpcache::Step]| steps.first().map(|x| format!("{} [{}]", x.text, x.clause)).unwrap_or_default();
    if v.storable {
        let _ = writeln!(out, "  store:     yes, {}", first(&v.store));
    } else {
        let _ = writeln!(out, "  store:     no, {}", first(&v.store));
        for x in v.store.iter().skip(1) {
            let _ = writeln!(out, "             also: {} [{}]", x.text, x.clause);
        }
    }
    if !v.withheld.is_empty() {
        let _ = writeln!(out, "  withhold:  {} (sent only after revalidation, or never stored by a shared cache)", v.withheld.join(", "));
    }
    if v.storable {
        let why = v.freshness.iter().map(|x| format!("{} [{}]", x.text, x.clause)).collect::<Vec<_>>().join("; ");
        let _ = writeln!(out, "  lifetime:  {} s: {}", secs(v.lifetime), why);
        let a = &v.age;
        let at = s.now - s.response_time;
        let left = v.lifetime - a.current_age;
        let state = if v.fresh { format!("fresh for {} s more", secs(left)) } else { format!("stale by {} s", secs(-left)) };
        let mut parts = Vec::new();
        if a.apparent_age > 0.0 {
            parts.push(format!("Date {} s before receipt", secs(a.apparent_age)));
        }
        if a.age_value > 0.0 {
            parts.push(format!("Age {}", secs(a.age_value)));
        }
        if a.corrected_age_value > a.age_value {
            parts.push(format!("{} s in transit", secs(a.corrected_age_value - a.age_value)));
        }
        let detail = if parts.is_empty() { String::new() } else { format!(" ({})", parts.join(", ")) };
        let _ = writeln!(out, "  age:       {} s at +{} s{}: {}", secs(a.current_age), at, detail, state);
    }
    if let Some(r) = &v.reuse {
        let at = s.now - s.response_time;
        let label = match r.outcome {
            Outcome::Fresh => "served from cache (fresh)",
            Outcome::Stale => "served from cache, stale (max-stale)",
            Outcome::StaleWhileRevalidate => "served from cache, stale; revalidated in the background",
            Outcome::Validate => "revalidated with the origin before use",
            Outcome::Forward => "forwarded to the origin (stored response unusable)",
            Outcome::WriteThrough => "written through to the origin (not a safe method)",
            Outcome::GatewayTimeout => "504 Gateway Timeout (only-if-cached)",
        };
        let _ = writeln!(out, "  repeat:    at +{at} s: {label}");
        for x in &r.steps {
            let _ = writeln!(out, "             {} [{}]", x.text, x.clause);
        }
        if let Some(t) = &r.if_none_match {
            let _ = writeln!(out, "             sends If-None-Match: {t}");
        }
        if let Some(t) = &r.if_modified_since {
            let _ = writeln!(out, "             sends If-Modified-Since: {t}");
        }
        if matches!(r.outcome, Outcome::Validate) && r.if_none_match.is_none() && r.if_modified_since.is_none() {
            let _ = writeln!(out, "             no ETag or Last-Modified: the origin must send the full response");
        }
    }
    if let Some(r) = &v.revalidated {
        let what = if r.modified {
            "replaced by the full response"
        } else if r.selected {
            "updated"
        } else {
            "not updated (the 304 does not match it)"
        };
        let _ = writeln!(out, "  after 304: stored response {what}");
        for x in &r.steps {
            let _ = writeln!(out, "             {} [{}]", x.text, x.clause);
        }
        if let Some(u) = &r.verdict {
            let _ = writeln!(out, "             now: lifetime {} s ({}), age {} s, {}", secs(u.lifetime), u.source.name(), secs(u.age.current_age), if u.fresh { "fresh" } else { "stale" });
        }
    }
    if let Some(h) = compare {
        let diffs = differences(v, h);
        if !diffs.is_empty() {
            let _ = writeln!(out, "  http-cache-semantics 4.3.0 differs: {}", diffs.join("; "));
            for q in blame(s, h) {
                let _ = writeln!(out, "             because of {} [{}]", q.id(), q.clause());
            }
        }
    }
}

fn differences(v: &Verdict, h: &Verdict) -> Vec<String> {
    let mut d = Vec::new();
    if v.storable != h.storable {
        d.push(format!("store {}", if h.storable { "yes" } else { "no" }));
    }
    if h.storable && v.lifetime != h.lifetime {
        d.push(format!("lifetime {} s", secs(h.lifetime)));
    }
    if h.storable && v.age.current_age != h.age.current_age {
        d.push(format!("age {} s", secs(h.age.current_age)));
    }
    let o = |x: &Verdict| x.reuse.as_ref().map(|r| (r.outcome, r.if_none_match.clone(), r.if_modified_since.clone()));
    if let (Some(a), Some(b)) = (o(v), o(h)) {
        if a.0 != b.0 {
            d.push(format!("repeat: {}", b.0.name()));
        } else if a != b {
            d.push(format!("validators: If-None-Match {:?}, If-Modified-Since {:?}", b.1, b.2));
        }
    }
    if let (Some(a), Some(b)) = (&v.revalidated, &h.revalidated) {
        let k = |r: &httpcache::Revalidated| (r.selected, r.modified, r.verdict.as_ref().map(|u| (u.storable, u.lifetime, u.age.current_age)));
        if k(a) != k(b) {
            match &b.verdict {
                Some(u) if b.selected || b.modified => d.push(format!("after 304: lifetime {} s, age {} s", secs(u.lifetime), secs(u.age.current_age))),
                _ => d.push(String::from("after 304: not updated")),
            }
        }
    }
    d
}

/// The library quirks whose removal alone changes the library's verdict.
fn blame(s: &Scenario, h: &Verdict) -> Vec<httpcache::Quirk> {
    let hp = Model::HttpCacheSemantics.profile();
    let key = |v: &Verdict| {
        (
            v.storable,
            v.lifetime,
            v.age.current_age,
            v.reuse.as_ref().map(|r| (r.outcome, r.if_none_match.clone(), r.if_modified_since.clone())),
            v.revalidated.as_ref().map(|r| (r.selected, r.modified, r.verdict.as_ref().map(|u| (u.storable, u.lifetime, u.age.current_age)))),
        )
    };
    let base = key(h);
    hp.quirks().filter(|q| key(&evaluate_core(s, hp.without(*q))) != base).collect()
}

fn verdict_json_line(input: &str, s: &Scenario, vs: &[Verdict], model: &str, compare: bool, fail_on: Option<Severity>, expects: &[Expect]) -> (String, bool) {
    let findings = &vs[0].findings;
    let mut ok = true;
    let mut fs = Vec::new();
    for f in findings {
        if fail_on.is_some_and(|l| f.severity >= l) {
            ok = false;
        }
        fs.push(cli::finding_json(f.rule, f.severity.name(), &f.message));
    }
    let mut failed = Vec::new();
    for v in vs {
        for e in expects {
            if let Some(m) = check_expect(e, v) {
                failed.push(m);
            }
        }
    }
    if !failed.is_empty() {
        ok = false;
    }
    let mut arr = Vec::new();
    for v in vs {
        let mut j = verdict_to_json(v, model);
        if compare {
            let h = evaluate_core(&scenario_for(s, v.cache), Model::HttpCacheSemantics.profile());
            if let Json::Obj(o) = &mut j {
                o.push((
                    "http_cache_semantics".into(),
                    json::obj(vec![
                        ("differs", Json::Arr(differences(v, &h).into_iter().map(json::s).collect())),
                        ("quirks", Json::Arr(blame(&scenario_for(s, v.cache), &h).iter().map(|q| json::s(q.id())).collect())),
                    ]),
                ));
            }
        }
        arr.push(j);
    }
    let report = json::obj(vec![
        ("expect_failed", Json::Arr(failed.into_iter().map(json::s).collect())),
        ("verdicts", Json::Arr(arr)),
    ])
    .dump();
    (cli::json_line(input, ok, &fs, &report), ok)
}

fn scenario_for(s: &Scenario, k: CacheKind) -> Scenario {
    let mut s = s.clone();
    s.cache = k;
    s
}

#[allow(clippy::too_many_arguments)]
fn run_one(input: &str, s: &Scenario, kinds: &[CacheKind], model: Model, compare: bool, json_out: bool, fail_on: Option<Severity>, expects: &[Expect]) -> bool {
    let p = model.profile();
    let vs: Vec<Verdict> = kinds.iter().map(|k| evaluate(&scenario_for(s, *k), p)).collect();
    if json_out {
        let (line, ok) = verdict_json_line(input, s, &vs, model.name(), compare, fail_on, expects);
        println!("{line}");
        return ok;
    }
    let mut out = String::new();
    let r = &s.response;
    let date_note = if s.response_time == EPOCH && !r.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("date")) {
        String::from(" (no Date: times are relative)")
    } else {
        String::new()
    };
    let _ = writeln!(out, "response {} to {}, received {}{}{}", r.status, s.request.method, date::format(s.response_time), date_note, if model == Model::Rfc9111 { "" } else { " [model: http-cache-semantics 4.3.0]" });
    for v in &vs {
        let h = compare.then(|| evaluate_core(&scenario_for(s, v.cache), Model::HttpCacheSemantics.profile()));
        report(&mut out, &scenario_for(s, v.cache), v, h.as_ref());
    }
    let mut ok = true;
    let findings = &vs[0].findings;
    if !findings.is_empty() {
        let _ = writeln!(out, "findings");
        for f in findings {
            let _ = writeln!(out, "  {:<6} {}: {}", f.severity.name(), f.rule, f.message);
            if fail_on.is_some_and(|l| f.severity >= l) {
                ok = false;
            }
        }
    }
    for v in &vs {
        for e in expects {
            if let Some(m) = check_expect(e, v) {
                let _ = writeln!(out, "FAILED {m}");
                ok = false;
            }
        }
    }
    print!("{out}");
    ok
}

fn main() {
    cli::std_flags(HELP);
    let mut s = Scenario::new(CacheKind::Private);
    let (mut res_h, mut req_h, mut next_h, mut val_h) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut status, mut received, mut delay, mut after) = (None, None, 0i64, None);
    let (mut next_method, mut val_status) = (None, None);
    let (mut kinds, mut model, mut compare, mut json_out) = (vec![CacheKind::Shared, CacheKind::Private], Model::Rfc9111, false, false);
    let mut fail_on = Some(Severity::High);
    let mut expects = Vec::new();
    let mut scenario_file = None;
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        let mut val = || inline.clone().or_else(|| args.next()).unwrap_or_else(|| cli::usage_error(format_args!("option '{flag}' needs a value")));
        let int = |v: String, f: &str| v.parse::<i64>().unwrap_or_else(|_| cli::usage_error(format_args!("{f} takes a whole number of seconds")));
        match flag.as_str() {
            "-R" | "--response-header" => res_h.push(header(&val(), "--response-header")),
            "-H" | "--header" => req_h.push(header(&val(), "--header")),
            "-N" | "--next-header" => next_h.push(header(&val(), "--next-header")),
            "--304-header" => val_h.push(header(&val(), "--304-header")),
            "-s" | "--status" => status = Some(val().parse::<u16>().ok().filter(|s| (100..=999).contains(s)).unwrap_or_else(|| cli::usage_error("--status takes 100-999"))),
            "--validation-status" => {
                val_status = Some(val().parse::<u16>().ok().filter(|s| (100..=999).contains(s)).unwrap_or_else(|| cli::usage_error("--validation-status takes 100-999")))
            }
            "--received" => received = Some(when(&val())),
            "--delay" => delay = int(val(), "--delay"),
            "--after" => after = Some(int(val(), "--after")),
            "-X" | "--method" => s.request.method = val(),
            "--next-method" => next_method = Some(val()),
            "--url" => s.request.url = Some(val()),
            "--cache" => {
                kinds = match val().as_str() {
                    "shared" => vec![CacheKind::Shared],
                    "private" => vec![CacheKind::Private],
                    "both" => vec![CacheKind::Shared, CacheKind::Private],
                    _ => cli::usage_error("--cache takes shared, private or both"),
                }
            }
            "--model" => model = Model::parse(&val()).unwrap_or_else(|| cli::usage_error("--model takes rfc9111 or http-cache-semantics")),
            "--compare" => compare = true,
            "--json" => json_out = true,
            "--fail-on" => {
                fail_on = match val().as_str() {
                    "never" => None,
                    l => Some(Severity::parse(l).unwrap_or_else(|| cli::usage_error("--fail-on takes low, medium, high or never"))),
                }
            }
            "--expect" => {
                let v = val();
                let (kind, what) = match v.split_once(':') {
                    Some((k, w)) => (Some(CacheKind::parse(k).unwrap_or_else(|| cli::usage_error("--expect KIND is shared or private"))), w.to_string()),
                    None => (None, v),
                };
                if !["stored", "not-stored", "fresh", "stale", "hit", "miss"].contains(&what.as_str()) {
                    cli::usage_error("--expect takes stored, not-stored, fresh, stale, hit or miss");
                }
                expects.push(Expect { kind, what });
            }
            "--scenario" => scenario_file = Some(val()),
            "--" => files.extend(args.by_ref()),
            _ => {
                cli::reject_option(&a);
                if a.starts_with('-') && a.len() > 1 {
                    cli::usage_error(format_args!("unknown option '{a}'"));
                }
                files.push(a);
            }
        }
    }
    let mut all_ok = true;
    if let Some(f) = scenario_file {
        let text = if f == "-" {
            cli::read_stdin_text(HELP)
        } else {
            std::fs::read_to_string(&f).unwrap_or_else(|e| cli::fatal(format_args!("{f}: {e}")))
        };
        for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
            let input = format!("{f}:{}", i + 1);
            let parsed = json::parse(line).and_then(|j| {
                let id = j.get("id").and_then(Json::as_str).map(String::from);
                let ks = match j.get("cache").and_then(Json::as_str) {
                    Some("shared") => vec![CacheKind::Shared],
                    Some("private") => vec![CacheKind::Private],
                    _ => kinds.clone(),
                };
                scenario_from_json(&j).map(|s| (id, s, ks))
            });
            match parsed {
                Ok((id, sc, ks)) => {
                    let input = id.unwrap_or(input);
                    all_ok &= run_one(&input, &sc, &ks, model, compare, json_out, fail_on, &expects);
                }
                Err(e) => {
                    all_ok = false;
                    if json_out {
                        println!("{{\"input\":{},\"ok\":false,\"error\":{},\"findings\":[]}}", cli::json_str(&input), cli::json_str(&e));
                    } else {
                        eprintln!("httpcache: {input}: {e}");
                    }
                }
            }
        }
        std::process::exit(if all_ok { cli::EXIT_OK } else { cli::EXIT_FAIL });
    }
    let mut input = String::from("-");
    if res_h.is_empty() || !files.is_empty() {
        if files.len() > 1 {
            cli::usage_error("one response head at a time (use --scenario for many)");
        }
        let text = match files.first() {
            Some(f) if f != "-" => {
                input = f.clone();
                std::fs::read_to_string(f).unwrap_or_else(|e| cli::fatal(format_args!("{f}: {e}")))
            }
            _ => cli::read_stdin_text(HELP),
        };
        if text.trim().is_empty() && res_h.is_empty() {
            cli::usage_error("no response: give a response head on standard input or in FILE, or -R 'Name: value'");
        }
        if !text.trim().is_empty() {
            match parse_head(&text) {
                Ok(r) => s.response = r,
                Err(e) => cli::fatal(format_args!("{input}: {e}")),
            }
        }
    }
    s.response.headers.extend(res_h);
    if let Some(st) = status {
        s.response.status = st;
    }
    s.request.headers = req_h;
    let date_hdr = s.response.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("date")).and_then(|(_, v)| date::parse(v, EPOCH));
    s.response_time = received.or(date_hdr).unwrap_or(EPOCH);
    s.request_time = s.response_time - delay;
    s.now = s.response_time + after.unwrap_or(0);
    let wants_next = after.is_some() || !next_h.is_empty() || next_method.is_some() || !val_h.is_empty() || val_status.is_some();
    if wants_next {
        let mut n = Request { method: next_method.unwrap_or_else(|| s.request.method.clone()), url: s.request.url.clone(), headers: s.request.headers.clone() };
        if !next_h.is_empty() {
            n.headers = next_h;
        }
        s.next = Some(n);
    }
    if !val_h.is_empty() || val_status.is_some() {
        s.validation = Some(Response { status: val_status.unwrap_or(304), headers: val_h });
    }
    let ok = run_one(&input, &s, &kinds, model, compare, json_out, fail_on, &expects);
    std::process::exit(if ok { cli::EXIT_OK } else { cli::EXIT_FAIL });
}
