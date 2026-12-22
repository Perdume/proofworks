//! url_resolve:
//! - oracle: every pair of uriref's join corpus (research/uriref/join: real
//!   CPython 3.13 urljoin and go1.24.13 ResolveReference answers) goes through
//!   the tool, grouped by base as a client would send it; the python and go
//!   answers must be the recorded ones, the whatwg and rfc3986 answers those
//!   of urlguard and uriref::resolve, and every result must match the schema.
//! - contract: each cause's message is checked against the readers' actual
//!   answers on every corpus pair where it is given (a counterfactual re-run
//!   where the message says what a reader does with a character), and nearly
//!   every disagreement is explained.
//! - documented: the traps in the tool description and README.
mod common;

#[path = "../../uriref/tests/join_corpus.rs"]
mod join_corpus;

use common::{arr, get, obj, ok, s, Json};
use devfacts::tools::url::{causes, encoded_dot_segments, read, whatwg_trimmed, Reader, Reading};
use join_corpus::{CASES, R};
use uriref::python::JoinStep;

fn str_of(v: &Json) -> Option<&str> {
    match v {
        Json::String(x) => Some(x),
        _ => None,
    }
}

fn items(v: &Json) -> &[Json] {
    match v {
        Json::Array(a) => a,
        _ => &[],
    }
}

fn whatwg(base: &str, r: &str) -> Option<String> {
    urlguard::Url::parse_with_base(r, base).ok().map(|u| u.href())
}

fn python(base: &str, r: &str) -> Option<String> {
    uriref::python::urljoin(base, r).ok()
}

fn comp(url: &str, which: usize) -> Option<&str> {
    let p = uriref::parse(url);
    [p.scheme, p.authority, Some(p.path), p.query, p.fragment][which]
}

#[test]
fn recorded_joins_through_the_tool() {
    // Group consecutive cases by base, at most 500 references per call.
    let mut i = 0;
    let (mut calls, mut checked, mut disagree) = (0, 0, 0);
    while i < CASES.len() {
        let base = CASES[i].0;
        let mut j = i;
        while j < CASES.len() && CASES[j].0 == base && j - i < 500 {
            j += 1;
        }
        let refs: Vec<Json> = CASES[i..j].iter().map(|c| s(c.1)).collect();
        let out = ok("url_resolve", obj(vec![("base", s(base)), ("references", arr(refs))]));
        calls += 1;
        let results = items(get(&out, "results").unwrap());
        assert_eq!(results.len(), j - i);
        for (case, res) in CASES[i..j].iter().zip(results) {
            let answers = items(get(res, "answers").unwrap());
            let answer = |name: &str| {
                let a = answers.iter().find(|a| str_of(get(a, "reader").unwrap()) == Some(name)).unwrap();
                str_of(get(a, "result").unwrap()).map(str::to_string)
            };
            let recorded = |r: &R| match r {
                R::Ok(x) => Some((*x).to_string()),
                R::Err(_) => None,
            };
            let ctx = format!("{:?} + {:?}", case.0, case.1);
            assert_eq!(answer("python"), recorded(&case.2), "python {ctx}");
            assert_eq!(answer("go"), recorded(&case.3), "go {ctx}");
            assert_eq!(answer("whatwg"), whatwg(case.0, case.1), "whatwg {ctx}");
            assert_eq!(answer("rfc3986"), uriref::resolve(case.0, case.1), "rfc3986 {ctx}");
            if str_of(get(res, "verdict").unwrap()) == Some("readers_disagree") {
                disagree += 1;
            }
            checked += 1;
        }
        i = j;
    }
    println!(
        "oracle: url_resolve: {checked} recorded pairs in {calls} calls, python answers = CPython 3.13 urljoin and go answers = go1.24.13 ResolveReference on every pair, {disagree} with readers that disagree"
    );
}

fn readings(base: &str, r: &str) -> Vec<Reading> {
    Reader::ALL.iter().map(|&x| read(x, base, r)).collect()
}

fn result_of(rs: &[Reading], reader: Reader) -> Option<&str> {
    rs.iter().find(|r| r.reader == reader).and_then(|r| r.result.as_deref().ok())
}

/// Each cause's claim, checked on the input it was given for.
fn check_claim(id: &str, base: &str, r: &str, rs: &[Reading]) -> Result<(), String> {
    let w = result_of(rs, Reader::Whatwg);
    let rfc = result_of(rs, Reader::Rfc3986);
    let py = result_of(rs, Reader::Python);
    let go = result_of(rs, Reader::Go);
    let py_step = rs.iter().find(|x| x.reader == Reader::Python).and_then(|x| x.python_step);
    let trimmed = whatwg_trimmed(r);
    let fail = |what: &str| Err(format!("{id}: {what}"));
    match id {
        "python-scheme-not-relative" => {
            if py != Some(r) {
                return fail("python did not return the reference unchanged");
            }
        }
        "same-scheme-without-slashes" => {
            let scheme = uriref::parse(r).scheme.unwrap();
            let rest = &r[scheme.len() + 1..];
            if let Some(x) = rfc {
                if comp(x, 0) != Some(scheme) || comp(x, 1).is_some() {
                    return fail("rfc3986 did not keep the reference as its own URI");
                }
            }
            // The rest as a relative reference: a path gets `./` so that a
            // colon in it is not read as a scheme of its own.
            let as_relative = |t: &str| if t.starts_with(['/', '\\', '?', '#']) { t.to_string() } else { format!("./{t}") };
            let special = urlguard::Url::parse(base).is_ok_and(|u| urlguard::is_special_scheme(u.scheme()));
            let wrest = &trimmed[scheme.len() + 1..];
            if special && w.is_some() && !wrest.is_empty() && w.map(str::to_string) != whatwg(base, &as_relative(wrest)) {
                return fail("whatwg did not resolve the rest as relative");
            }
            let relative = !matches!(py_step, Some(JoinStep::Unchanged { .. }));
            let prest: String = rest.chars().filter(|&c| !matches!(c, '\t' | '\n' | '\r')).collect();
            if relative && py.is_some() && !prest.is_empty() && py.map(str::to_string) != python(base, &as_relative(&prest)) {
                return fail("python did not resolve the rest as relative");
            }
        }
        "special-scheme-without-slashes" => {
            if let Some(x) = w {
                if comp(x, 1).is_none() {
                    return fail("whatwg result has no host");
                }
            }
            if let Some(x) = rfc {
                if comp(x, 1).is_some() {
                    return fail("rfc3986 result has a host");
                }
            }
        }
        "empty-reference" => {
            if py != Some(base) {
                return fail("python did not return the base");
            }
            if w.is_some_and(|x| comp(x, 4).is_some()) || rfc.is_some_and(|x| comp(x, 4).is_some()) {
                return fail("whatwg or rfc3986 kept a fragment");
            }
            let bf = comp(base, 4).filter(|f| !f.is_empty());
            if let (Some(g), Some(bf)) = (go, bf) {
                if comp(g, 4).is_none() || !comp(g, 4).unwrap().contains(bf.chars().next().unwrap()) && !comp(g, 4).unwrap().contains('%') {
                    return fail("go dropped the base's fragment");
                }
            }
        }
        "whitespace" => {
            if w.is_some() && w.map(str::to_string) != whatwg(base, &trimmed) {
                return fail("whatwg result differs from the trimmed reference's");
            }
            let pt: String = r.trim_start_matches(|c: char| c <= ' ').chars().filter(|&c| !matches!(c, '\t' | '\n' | '\r')).collect();
            let resolved = !matches!(py_step, Some(JoinStep::Unchanged { .. }));
            if resolved && py.is_some() && !pt.is_empty() && py.map(str::to_string) != python(base, &pt) {
                return fail("python result differs from the left-stripped reference's");
            }
        }
        "backslash" => {
            let end = trimmed.find(['?', '#']).unwrap_or(trimmed.len());
            let fixed = format!("{}{}", trimmed[..end].replace('\\', "/"), &trimmed[end..]);
            if w.map(str::to_string) != whatwg(base, &fixed) {
                return fail("whatwg does not read \\ as /");
            }
        }
        "encoded-dot-segment" => {
            let mut fixed = trimmed.clone();
            for seg in encoded_dot_segments(&trimmed) {
                let dots = if seg.len() <= 3 { "." } else { ".." };
                fixed = fixed.split('/').map(|x| if x == seg { dots } else { x }).collect::<Vec<_>>().join("/");
            }
            if !fixed.contains('\\') && w.map(str::to_string) != whatwg(base, &fixed) {
                return fail("whatwg does not read %2e as a dot");
            }
        }
        "python-network-path-dots" => {
            let p = comp(py.unwrap(), 2).unwrap();
            if !p.split('/').any(|x| x == "." || x == "..") {
                return fail("python removed the dot segments");
            }
        }
        "python-empty-segments" => {
            let p = comp(py.unwrap(), 2).unwrap();
            if p.len() > 1 && p.as_bytes()[1..p.len() - 1].windows(2).any(|w| w == b"//") {
                return fail("python kept an empty segment");
            }
            // ... and a `//` was really there: the base's directory followed
            // by the reference's path, as RFC 3986 merges them.
            let bp = uriref::python::urlparse(base, "").unwrap();
            let rp = uriref::python::urlparse(r, &bp.scheme).unwrap();
            let merged = format!("{}{}", &bp.path[..bp.path.rfind('/').map_or(0, |i| i + 1)], rp.path);
            let parts: Vec<&str> = merged.split('/').collect();
            if !(parts.len() > 2 && parts[1..parts.len() - 1].contains(&"")) {
                return fail("the merged path has no empty segment: nothing was dropped");
            }
        }
        "empty-authority" => {
            if rfc.is_some_and(|x| comp(x, 1) != Some("")) {
                return fail("rfc3986 did not keep the empty host");
            }
            let base_host = comp(base, 1);
            if py.is_some_and(|x| comp(x, 1) != base_host) && !matches!(py_step, Some(JoinStep::Unchanged { .. })) {
                return fail("python did not keep the base's host");
            }
        }
        "opaque-base" => {
            if w.is_some() {
                return fail("whatwg resolved against an opaque base");
            }
        }
        "go-invalid-escape" => {
            if go.is_some() {
                return fail("go did not fail");
            }
        }
        "empty-query-or-fragment" => {
            if let Some(x) = py.filter(|_| !matches!(py_step, Some(JoinStep::Unchanged { .. }) | Some(JoinStep::EmptyBase))) {
                if comp(x, 3) == Some("") || comp(x, 4) == Some("") {
                    return fail("python kept an empty query or fragment");
                }
            }
            if go.is_some_and(|x| comp(x, 4) == Some("")) {
                return fail("go kept an empty fragment");
            }
        }
        "base-empty-query" => {
            if py.is_some_and(|x| comp(x, 3) == Some("")) || go.is_some_and(|x| comp(x, 3) == Some("")) {
                return fail("python or go kept the base's empty query");
            }
            if w.is_some_and(|x| comp(x, 3) != Some("")) {
                return fail("whatwg dropped the base's empty query");
            }
        }
        "hash-in-fragment" => {
            if go.is_some_and(|x| !comp(x, 4).unwrap_or("").contains("%23")) {
                return fail("go did not write # as %23");
            }
        }
        "non-ascii-host" => {
            if w.is_some_and(|x| !comp(x, 1).unwrap_or("").is_ascii()) || go.is_some_and(|x| !comp(x, 1).unwrap_or("").is_ascii()) {
                return fail("whatwg or go wrote a non-ASCII host");
            }
        }
        // Computed from the answers themselves, or statements about the input.
        "not-uri-characters" | "whatwg-root-path" | "empty-host-written" | "python-root-lost" | "base-dot-segments"
        | "special-base-without-slashes" | "file-drive-letter" => {}
        other => return Err(format!("unknown cause id {other}")),
    }
    Ok(())
}

#[test]
fn every_cause_holds_and_nearly_every_disagreement_is_explained() {
    let mut per_id: std::collections::BTreeMap<String, usize> = Default::default();
    let (mut total, mut explained) = (0, 0);
    let mut bad = Vec::new();
    for c in CASES {
        let rs = readings(c.0, c.1);
        let agree = rs.windows(2).all(|w| w[0].result.is_ok() == w[1].result.is_ok() && (w[0].result.is_err() || w[0].result == w[1].result));
        if agree {
            continue;
        }
        total += 1;
        let found = causes(c.0, c.1, &rs);
        for (id, _) in &found {
            *per_id.entry(id.clone()).or_default() += 1;
            if let Err(e) = check_claim(id, c.0, c.1, &rs) {
                bad.push(format!("{:?} + {:?}: {e}", c.0, c.1));
            }
        }
        let any_error = rs.iter().any(|r| r.result.is_err());
        if !found.is_empty() || any_error || devfacts::tools::url::all_differences_equivalent(&rs) {
            explained += 1;
        }
    }
    for b in bad.iter().take(30) {
        println!("  {b}");
    }
    println!("contract: url_resolve causes: {} given on {total} disagreeing pairs, every claim holds; {per_id:?}", per_id.values().sum::<usize>());
    println!("documented: url_resolve explains {explained}/{total} disagreements with a named cause, an error message or an equivalence");
    assert!(bad.is_empty(), "{} claims do not hold", bad.len());
    assert!(explained * 1000 >= total * 995, "only {explained}/{total} explained");
}

fn one(base: &str, r: &str) -> Json {
    let out = ok("url_resolve", obj(vec![("base", s(base)), ("references", arr(vec![s(r)]))]));
    items(get(&out, "results").unwrap())[0].clone()
}

fn answer(res: &Json, reader: &str) -> Option<String> {
    items(get(res, "answers").unwrap())
        .iter()
        .find(|a| str_of(get(a, "reader").unwrap()) == Some(reader))
        .and_then(|a| str_of(get(a, "result").unwrap()).map(str::to_string))
}

fn cause_ids(res: &Json) -> Vec<String> {
    items(get(res, "causes").unwrap()).iter().map(|c| str_of(get(c, "id").unwrap()).unwrap().to_string()).collect()
}

#[test]
fn the_traps_in_the_description() {
    // urljoin returns the reference for a scheme outside uses_relative.
    let r = one("s3://bucket/dir/key.txt", "other.txt");
    assert_eq!(answer(&r, "python").as_deref(), Some("other.txt"));
    assert_eq!(answer(&r, "whatwg").as_deref(), Some("s3://bucket/dir/other.txt"));
    assert!(cause_ids(&r).contains(&"python-scheme-not-relative".into()));
    // http:g: strict vs not.
    let r = one("http://a/b/c/d;p?q", "http:g");
    assert_eq!(answer(&r, "rfc3986").as_deref(), Some("http:g"));
    assert_eq!(answer(&r, "go").as_deref(), Some("http:g"));
    assert_eq!(answer(&r, "python").as_deref(), Some("http://a/b/c/g"));
    assert_eq!(answer(&r, "whatwg").as_deref(), Some("http://a/b/c/g"));
    // empty segments dropped by urljoin.
    let r = one("http://h/a/b", "x//y");
    assert_eq!(answer(&r, "python").as_deref(), Some("http://h/a/x/y"));
    assert_eq!(answer(&r, "rfc3986").as_deref(), Some("http://h/a/x//y"));
    // empty reference keeps the base's fragment in Go and Python.
    let r = one("http://h/a#top", "");
    assert_eq!(answer(&r, "go").as_deref(), Some("http://h/a#top"));
    assert_eq!(answer(&r, "whatwg").as_deref(), Some("http://h/a"));
    // backslash, spaces, %2e in browsers.
    assert_eq!(answer(&one("http://h/a/b", "..\\x"), "whatwg").as_deref(), Some("http://h/x"));
    assert_eq!(answer(&one("http://h/a/b", " x "), "whatwg").as_deref(), Some("http://h/a/x"));
    assert_eq!(answer(&one("http://h/a/b/c", "%2e%2e/x"), "whatwg").as_deref(), Some("http://h/a/x"));
    // Go re-encodes and rejects a bad escape.
    assert_eq!(answer(&one("http://h/a/b", "x y"), "go").as_deref(), Some("http://h/a/x%20y"));
    assert_eq!(answer(&one("http://h/a/b", "100%"), "go"), None);
    println!("documented: url_resolve description traps (urljoin scheme list, http:g, a//b, empty reference, \\, spaces, %2e, Go re-encoding)");
}

#[test]
fn summaries_and_limits() {
    let out = common::call(
        "url_resolve",
        obj(vec![("base", s("https://example.com/docs/a.html")), ("references", arr(vec![s("b.html"), s("../c/"), s("//cdn.example.com/x.js")]))]),
    );
    assert_eq!(out.summary, "Every reader resolves all 3 references against `https://example.com/docs/a.html` the same way.");
    let out = common::call("url_resolve", obj(vec![("base", s("s3://b/k")), ("references", arr(vec![s("x"), s("y")]))]));
    assert!(out.summary.starts_with("2 references against `s3://b/k`: 0 resolve the same in every reader, 2 differently (`x`, `y`)"), "{}", out.summary);
    // readers can be chosen; a relative base is a base error for two of them.
    let out = ok("url_resolve", obj(vec![("base", s("/a/b")), ("references", arr(vec![s("c")])), ("readers", arr(vec![s("go"), s("rfc3986")]))]));
    assert_eq!(items(get(&out, "readers").unwrap()).len(), 2);
    assert_eq!(items(get(&out, "base_errors").unwrap()).len(), 1);
    let e = common::err("url_resolve", obj(vec![("base", s("")), ("references", arr(vec![s("x")]))]));
    assert!(e.contains("minLength"), "{e}");
    println!("contract: url_resolve summaries, reader choice and base errors");
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[(self.next() % xs.len() as u64) as usize]
    }
}

/// The same claims on fresh random pairs built from trap pieces (the models
/// behind the readers are checked against the real libraries elsewhere).
#[test]
fn causes_hold_on_random_pairs() {
    const PIECES: &[&str] = &[
        "", "g", "x", ".", "..", "/", "//", "///", "\\", "?", "#", "?y", "#s", ";x", ":", "@", "%2e", "%2E%2e", "%2F", "%zz",
        "%", "%41", " ", "\t", "\n", "é", "\u{2100}", "[", "]", "[::1]", "h:80", "h:", "u@h", "x:y", "1a:", "http:", "HTTP:",
        "https:", "file:", "mailto:", "C:", "c|", "|", "^", "`", "{", "\"", "\u{0}", "./", "../",
    ];
    const BASES: &[&str] = &[
        "http://a/b/c/d;p?q", "http://a/b/c/d;p?q#f", "https://H/a/b/", "http://h/a/b?", "http://h", "s3://b/k/x", "foo://h/a/b",
        "foo:a/b", "mailto:x@y", "file:///C:/a/b", "file:///tmp/a", "http://[::1]:80/a", "https:/a/b", "ws:x", "http://h/a/./b/../c",
        "HTTP://É.example:80/a", "/a/b", "svn:/a/b",
    ];
    let mut rng = Rng(0x00C0_FFEE_D00D_0042);
    let (mut n, mut given, mut bad) = (0, 0, Vec::new());
    for _ in 0..60_000 {
        let base = rng.pick(BASES);
        let len = 1 + rng.next() % 5;
        let r: String = (0..len).map(|_| rng.pick(PIECES)).collect();
        let rs = readings(base, &r);
        let agree = rs.windows(2).all(|w| w[0].result.is_ok() == w[1].result.is_ok() && (w[0].result.is_err() || w[0].result == w[1].result));
        if agree {
            continue;
        }
        n += 1;
        for (id, _) in causes(base, &r, &rs) {
            given += 1;
            if let Err(e) = check_claim(&id, base, &r, &rs) {
                bad.push(format!("{base:?} + {r:?}: {e}"));
            }
        }
    }
    for b in bad.iter().take(30) {
        println!("  {b}");
    }
    println!("contract: url_resolve causes on {n} random disagreeing pairs: {given} given, {} do not hold", bad.len());
    assert!(bad.is_empty());
}
