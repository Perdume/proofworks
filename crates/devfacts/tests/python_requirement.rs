//! python_requirement_check:
//! - oracle: verdiff's PEP 508 corpus (research/verdiff/pep508: Python
//!   packaging 26.3 on real requires_dist lines of the 2,000 most-downloaded
//!   PyPI projects, edge cases and random strings) through the tool: validity,
//!   name, canonical name, extras, specifier, URL and marker text of every
//!   requirement; whether the marker applies in each of 16 environments
//!   passed as `environment` + `extras`.
//! - oracle: verdiff's specifier filter corpus (packaging 26.3
//!   SpecifierSet.filter) through `versions` + `prereleases`: `kept`.
//! - documented: the traps in the tool description and README.
mod common;

use common::{arr, arr_of, b, bool_of, get, obj, ok, s, str_of, strings, Json};

const REQS: &str = include_str!("../../verdiff/tests/data/pep508-reqs.tsv");
const MARKERS: &str = include_str!("../../verdiff/tests/data/pep508-markers.tsv");
const ENVS: &str = include_str!("../../verdiff/tests/data/pep508-envs.tsv");
const SETS: &str = include_str!("../../verdiff/tests/data/spec-sets.tsv");
const FILTER: &str = include_str!("../../verdiff/tests/data/spec-filter.tsv");

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('\\') => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('u') => {
                assert_eq!(it.next(), Some('{'));
                let hex: String = it.by_ref().take_while(|&c| c != '}').collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
            }
            other => panic!("bad escape {other:?} in {s:?}"),
        }
    }
    out
}

fn rows(data: &str) -> impl Iterator<Item = Vec<&str>> {
    data.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect())
}

/// One server for many calls; every `step`-th result is checked against the
/// output schema (common::call checks them all, at the cost of a server per
/// call).
struct Caller {
    server: mcpserve::Server,
    schema: Json,
    calls: usize,
}

impl Caller {
    fn new() -> Self {
        let server = devfacts::server();
        let schema = server
            .tools()
            .iter()
            .find(|t| t.name == "python_requirement_check")
            .unwrap()
            .output_schema
            .clone()
            .unwrap();
        Caller { server, schema, calls: 0 }
    }

    fn call(&mut self, args: Json) -> Json {
        let r = self.server.call("python_requirement_check", &args).unwrap();
        assert!(!r.is_error, "tool error: {}", r.summary);
        let v = r.structured.unwrap();
        if self.calls % 25 == 0 {
            if let Err(e) = mcpserve::schema::validate(&self.schema, &v) {
                panic!("schema: {e}\n{}", mcpserve::json::to_string(&v));
            }
        }
        self.calls += 1;
        v
    }
}

fn opt_str(v: &Json, key: &str) -> String {
    match get(v, key) {
        Some(Json::String(t)) => t.clone(),
        _ => String::new(),
    }
}

#[test]
fn pep508_corpus_through_the_tool() {
    let mut c = Caller::new();
    let (mut n, mut valid, mut unmodelled) = (0, 0, 0);
    let mut bad = Vec::new();
    for r in rows(REQS) {
        let input = unesc(r[1]);
        let v = c.call(obj(vec![("requirement", s(&input))]));
        n += 1;
        let want_ok = r[2] == "ok";
        // The tool reads a string that starts with an operator as a bare
        // specifier set; the corpus has none that packaging accepts as a
        // requirement.
        if str_of(&v, "kind") == "specifier_set" {
            assert!(!want_ok, "{input:?} is a valid requirement");
            continue;
        }
        // `valid: null`: packaging accepts it, the engine does not model it.
        if matches!(get(&v, "valid"), Some(Json::Null)) {
            assert!(want_ok, "{input:?}: unmodelled, but packaging rejects it");
            unmodelled += 1;
            continue;
        }
        if bool_of(&v, "valid") != want_ok {
            bad.push(format!("{input:?}: packaging {}, tool valid={}", r[2], bool_of(&v, "valid")));
            continue;
        }
        if !want_ok {
            continue;
        }
        valid += 1;
        let extras: Vec<String> = arr_of(&v, "extras").iter().map(|e| match e {
            Json::String(t) => t.clone(),
            _ => panic!(),
        }).collect();
        let marker = match get(&v, "marker") {
            Some(Json::Null) | None => "-".to_string(),
            Some(m) => str_of(m, "text").to_string(),
        };
        let want_marker = if r[8] == "!" { None } else { Some(unesc(r[8])) };
        let checks = [
            ("name", opt_str(&v, "name"), unesc(r[3])),
            ("canonical", opt_str(&v, "canonical_name"), unesc(r[4])),
            ("extras", extras.join(","), unesc(r[5])),
            ("specifier", opt_str(&v, "specifier"), unesc(r[6])),
            ("url", opt_str(&v, "url"), unesc(r[7])),
        ];
        for (what, got, want) in checks {
            if got != want {
                bad.push(format!("{input:?}: {what} packaging {want:?}, tool {got:?}"));
            }
        }
        if let Some(w) = want_marker {
            if marker != w {
                bad.push(format!("{input:?}: marker packaging {w:?}, tool {marker:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad[..bad.len().min(30)].join("\n"));
    assert!(unmodelled <= 4, "{unmodelled} strings unmodelled");
    println!(
        "oracle: python_requirement_check == packaging 26.3 Requirement on {n} strings ({valid} valid; {unmodelled} unmodelled, answered valid: null)"
    );
}

fn environments() -> Vec<Vec<(String, String)>> {
    rows(ENVS)
        .map(|r| {
            r.iter()
                .map(|kv| {
                    let (k, v) = kv.split_once('=').unwrap();
                    (k.to_string(), unesc(v))
                })
                .collect()
        })
        .collect()
}

#[test]
fn markers_apply_as_packaging_evaluates_them() {
    let envs = environments();
    let mut c = Caller::new();
    let (mut n, mut calls) = (0, 0);
    let mut bad = Vec::new();
    for r in rows(MARKERS).filter(|r| r[2] == "ok") {
        let marker = unesc(r[1]);
        let req = format!("pkg; {marker}");
        n += 1;
        for (i, env) in envs.iter().enumerate() {
            let mut fields = Vec::new();
            let mut extra = String::new();
            for (k, v) in env {
                if k == "extra" {
                    extra = v.clone();
                } else {
                    fields.push((k.as_str(), s(v)));
                }
            }
            let extras = if extra.is_empty() { arr(vec![]) } else { strings(&[&extra]) };
            let v = c.call(obj(vec![("requirement", s(&req)), ("environment", obj(fields)), ("extras", extras)]));
            calls += 1;
            if !bool_of(&v, "valid") {
                // A `\N{...}` value: not modelled (see verdiff::pep508).
                continue;
            }
            let m = get(&v, "marker").unwrap();
            let got = match get(m, "applies") {
                Some(Json::Bool(true)) => 'T',
                Some(Json::Bool(false)) => 'F',
                _ => {
                    let err = str_of(m, "error");
                    if err.starts_with("undefined comparison") {
                        'C'
                    } else if err.starts_with("the environment has no") {
                        'N'
                    } else {
                        'X'
                    }
                }
            };
            let want = r[4].chars().nth(i).unwrap();
            if got != want {
                bad.push(format!("{marker:?} env {i}: packaging {want}, tool {got}"));
            }
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad[..bad.len().min(30)].join("\n"));
    println!("oracle: python_requirement_check marker.applies == packaging 26.3 Marker.evaluate on {n} markers x {} environments ({calls} calls)", envs.len());
}

#[test]
fn versions_filter_as_packaging() {
    let sets: std::collections::HashMap<&str, String> = rows(SETS).map(|r| (r[0], unesc(r[1]))).collect();
    let mut c = Caller::new();
    let (mut lists, mut checked) = (0, 0);
    let mut bad = Vec::new();
    for r in rows(FILTER) {
        let set = &sets[r[0]];
        let candidates: Vec<String> = if r[1].is_empty() { vec![] } else { r[1].split(',').map(unesc).collect() };
        // The tool takes a bare set only when it starts with an operator.
        let t = set.trim_start_matches(|ch: char| ch.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&ch));
        if !(t.is_empty() || t.starts_with(['<', '>', '=', '!', '~', '^', ','])) {
            continue;
        }
        lists += 1;
        for (k, pre) in [(2usize, None), (3, Some(true)), (4, Some(false))] {
            let mut args = vec![("requirement", s(set)), ("versions", arr(candidates.iter().map(s).collect()))];
            if let Some(p) = pre {
                args.push(("prereleases", b(p)));
            }
            let v = c.call(obj(args));
            if !bool_of(&v, "valid") {
                assert_eq!(r[k], "-", "{set:?}: packaging filtered, tool says invalid");
                continue;
            }
            let kept: Vec<String> = arr_of(&v, "kept").iter().map(|x| match x {
                Json::String(t) => t.clone(),
                _ => panic!(),
            }).collect();
            let want: Vec<String> = if r[k].is_empty() || r[k] == "-" {
                vec![]
            } else {
                r[k].split(',').map(|i| candidates[i.parse::<usize>().unwrap()].clone()).collect()
            };
            checked += 1;
            if kept != want {
                bad.push(format!("{set:?} {candidates:?} pre={pre:?}: packaging {want:?}, tool {kept:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad[..bad.len().min(30)].join("\n"));
    println!("oracle: python_requirement_check kept == packaging 26.3 SpecifierSet.filter on {lists} candidate lists ({checked} calls, 3 pre-release policies)");
}

// ---------------------------------------------------------------------------
// The documented traps
// ---------------------------------------------------------------------------

/// The summary and structured result of a call that must succeed.
fn ok_summary(tool: &str, args: Json) -> (String, Json) {
    let r = common::call(tool, args);
    assert!(!r.is_error, "{tool} failed: {}", r.summary);
    (r.summary, r.structured.unwrap())
}

fn result_of<'a>(v: &'a Json, version: &str) -> &'a Json {
    arr_of(v, "results").iter().find(|r| str_of(r, "version") == version).unwrap()
}

#[test]
fn documented_traps() {
    // ~=1.4.2 is >=1.4.2,<1.5 (only the last number grows).
    let v = ok("python_requirement_check", obj(vec![("requirement", s("~=1.4.2")), ("versions", strings(&["1.4.9", "1.5.0", "2.0"]))]));
    assert_eq!(str_of(&v, "ranges"), "[1.4.2, 1.5.dev0)");
    assert!(bool_of(result_of(&v, "1.4.9"), "matches"));
    assert!(!bool_of(result_of(&v, "1.5.0"), "matches"));
    assert_eq!(str_of(&v, "selected"), "1.4.9");

    // ==1.0 matches 1.0+cu121; >1.0 does not match 1.0.post1; <2.0 does not match 2.0rc1.
    let v = ok("python_requirement_check", obj(vec![("requirement", s("torch==2.1.0")), ("versions", strings(&["2.1.0+cu121"]))]));
    assert!(bool_of(result_of(&v, "2.1.0+cu121"), "matches"));
    let v = ok("python_requirement_check", obj(vec![("requirement", s(">1.0")), ("versions", strings(&["1.0.post1", "1.1"]))]));
    let r = result_of(&v, "1.0.post1");
    assert!(!bool_of(r, "matches"));
    assert!(str_of(r, "rule").contains("post-releases"));
    let v = ok("python_requirement_check", obj(vec![("requirement", s("<2.0")), ("versions", strings(&["2.0rc1", "1.9"])), ("prereleases", b(true))]));
    assert!(!bool_of(result_of(&v, "2.0rc1"), "matches"));

    // Pre-releases: skipped when a final release matches, taken when none does or with --pre.
    let v = ok("python_requirement_check", obj(vec![("requirement", s(">=1.0")), ("versions", strings(&["1.0", "1.1a1"]))]));
    assert_eq!(str_of(result_of(&v, "1.1a1"), "reason"), "matches_prerelease");
    assert_eq!(str_of(&v, "selected"), "1.0");
    let v = ok("python_requirement_check", obj(vec![("requirement", s(">=1.0")), ("versions", strings(&["1.0", "1.1a1"])), ("prereleases", b(true))]));
    assert_eq!(str_of(&v, "selected"), "1.1a1");
    let v = ok("python_requirement_check", obj(vec![("requirement", s(">=2.0")), ("versions", strings(&["1.0", "2.1b1"]))]));
    assert_eq!(str_of(&v, "selected"), "2.1b1");

    // `in` on python_version is a substring test.
    let v = ok("python_requirement_check", obj(vec![("requirement", s("pkg; python_version in '3.10 3.11'")), ("python", s("3.1"))]));
    let m = get(&v, "marker").unwrap();
    assert_eq!(get(m, "applies"), Some(&Json::Bool(true)));
    assert_eq!(str_of(&arr_of(m, "comparisons")[0], "how"), "substring");
    assert!(arr_of(&v, "notes").iter().any(|n| matches!(n, Json::String(t) if t.contains("substring test"))));

    // sys_platform > "a" is always false; strings are case-sensitive.
    let v = ok("python_requirement_check", obj(vec![("requirement", s("pkg; sys_platform > 'a'")), ("platform", s("linux"))]));
    assert_eq!(get(get(&v, "marker").unwrap(), "applies"), Some(&Json::Bool(false)));
    let v = ok("python_requirement_check", obj(vec![("requirement", s("pkg; sys_platform == 'Win32'")), ("platform", s("windows"))]));
    assert!(arr_of(&v, "notes").iter().any(|n| matches!(n, Json::String(t) if t.contains("case-sensitive"))));

    // Not valid: spaces instead of commas, npm/Cargo syntax, a local version after >=.
    for (req, fix) in [
        ("requests >=2 <3", "commas"),
        ("requests^1.2", "^"),
        ("^1.2.3", ">=1.2.3,<2"),
        ("~1.2", "~=1.2.0"),
        ("requests>=1.0+local", ""),
    ] {
        let v = ok("python_requirement_check", obj(vec![("requirement", s(req))]));
        assert!(!bool_of(&v, "valid"), "{req} should be invalid");
        let e = get(&v, "error").unwrap();
        if !fix.is_empty() {
            assert!(str_of(e, "fix").contains(fix), "{req}: fix {:?}", get(e, "fix"));
        }
    }

    // The commas fix spells the requirement's own specifiers; pip's file
    // options are named as such.
    let v = ok("python_requirement_check", obj(vec![("requirement", s("numpy >=1.26 <2"))]));
    assert!(str_of(get(&v, "error").unwrap(), "fix").contains(">=1.26,<2"));
    for (req, option) in [("requests==2.0 --hash=sha256:abc", "`--hash`"), ("-r base.txt", "`-r`"), ("-e .", "`-e`")] {
        let v = ok("python_requirement_check", obj(vec![("requirement", s(req))]));
        assert_eq!(get(&v, "valid"), Some(&Json::Bool(false)), "{req}");
        assert!(str_of(get(&v, "error").unwrap(), "fix").contains(option), "{req}: {:?}", get(&v, "error"));
    }

    // What packaging accepts but the engine does not model gets no verdict.
    for req in ["pkg; os_name == '\\N{LATIN SMALL LETTER N}t'", "requests~=1.0poſt1", "~=1.0poſt1"] {
        let (summary, v) = ok_summary("python_requirement_check", obj(vec![("requirement", s(req))]));
        assert_eq!(get(&v, "valid"), Some(&Json::Null), "{req}");
        assert!(summary.contains("cannot be checked"), "{req}: {summary}");
    }

    // The traps are named without an environment too, and in the summary.
    let (summary, v) = ok_summary(
        "python_requirement_check",
        obj(vec![("requirement", s("pkg; python_version in '3.10 3.11' and platform_system == 'windows'"))]),
    );
    assert_eq!(get(get(&v, "marker").unwrap(), "applies"), Some(&Json::Null));
    assert!(summary.contains("substring test") && summary.contains("case-sensitive"), "{summary}");

    // A bare version is a package name to PEP 508.
    let v = ok("python_requirement_check", obj(vec![("requirement", s("1.0"))]));
    assert_eq!(str_of(&v, "name"), "1.0");
    assert!(arr_of(&v, "notes").iter().any(|n| matches!(n, Json::String(t) if t.contains("==1.0"))));

    // A URL requirement needs whitespace before ';'.
    let v = ok("python_requirement_check", obj(vec![("requirement", s("pkg @ https://x/pkg.whl;os_name=='nt'"))]));
    assert_eq!(get(&v, "marker"), Some(&Json::Null));
    assert!(arr_of(&v, "notes").iter().any(|n| matches!(n, Json::String(t) if t.contains("part of the URL"))));

    // extra == "...": evaluated once per requested extra, names normalized.
    let req = "PySocks!=1.5.7,>=1.5.6; extra == 'socks'";
    let v = ok("python_requirement_check", obj(vec![("requirement", s(req)), ("python", s("3.12")), ("extras", strings(&["SOCKS"]))]));
    assert_eq!(get(get(&v, "marker").unwrap(), "applies"), Some(&Json::Bool(true)));
    let v = ok("python_requirement_check", obj(vec![("requirement", s(req)), ("python", s("3.12"))]));
    assert_eq!(get(get(&v, "marker").unwrap(), "applies"), Some(&Json::Bool(false)));

    // A marker variable the environment lacks: undecided, and the tool says which.
    let v = ok("python_requirement_check", obj(vec![("requirement", s("pkg; platform_release >= '5.10'")), ("python", s("3.12"))]));
    let m = get(&v, "marker").unwrap();
    assert_eq!(get(m, "applies"), Some(&Json::Null));
    assert_eq!(arr_of(m, "missing"), &[s("platform_release")]);
    println!("documented: python_requirement_check traps (~=, local, post, pre-release, in, string order, syntax fixes, URL ;, extras, missing variables)");
}
