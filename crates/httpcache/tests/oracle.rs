//! The http-cache-semantics oracle (research/httpcache/oracle): every corpus
#![allow(clippy::type_complexity)]
//! scenario evaluated under `Model::HttpCacheSemantics` must reproduce what
//! the library itself decided (tests/data/hcs.jsonl), number for number; every
//! quirk of that model must be needed by at least one scenario; and every
//! scenario where RFC 9111 and the library disagree must be explained by
//! named quirks (tests/data/divergences.tsv).
//!
//! HTTPCACHE_CORPUS / HTTPCACHE_RECORD point the test at another corpus and
//! record (`make fresh`); HTTPCACHE_WRITE_DIVERGENCES=1 rewrites the TSV.

use std::collections::BTreeMap;
use std::fs;

use httpcache::json::{self, Json};
use httpcache::{MODELS, Model, Outcome, Profile, QUIRKS, Quirk, Scenario, Verdict, evaluate_core, scenario_from_json};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

#[derive(Clone, Debug, PartialEq)]
struct Obs {
    storable: bool,
    max_age: f64,
    age: f64,
    stale: bool,
    ttl: f64,
    /// (served from cache, revalidation: (synchronous, If-None-Match, If-Modified-Since))
    eval: Option<(bool, Option<(bool, Option<String>, Option<String>)>)>,
    /// (304 selected the stored response, full response, updated: (storable, max_age, age, stale, ttl))
    reval: Option<(bool, bool, Option<(bool, f64, f64, bool, f64)>)>,
}

fn observe(v: &Verdict, has_next: bool) -> Obs {
    let eval = if has_next && v.storable {
        let r = v.reuse.as_ref().expect("reuse");
        Some(match r.outcome {
            Outcome::Fresh | Outcome::Stale => (true, None),
            Outcome::StaleWhileRevalidate => (true, Some((false, r.if_none_match.clone(), r.if_modified_since.clone()))),
            Outcome::Validate | Outcome::Forward | Outcome::WriteThrough => (false, Some((true, r.if_none_match.clone(), r.if_modified_since.clone()))),
            Outcome::GatewayTimeout => (false, None),
        })
    } else {
        None
    };
    let reval = v.revalidated.as_ref().map(|r| {
        let u = r.verdict.as_ref().filter(|_| r.selected || r.modified).map(|u| (u.storable, u.lifetime, u.age.current_age, !u.fresh, u.ttl_ms));
        (r.selected, r.modified, u)
    });
    Obs { storable: v.storable, max_age: v.lifetime, age: v.age.current_age, stale: !v.fresh, ttl: v.ttl_ms, eval, reval }
}

fn recorded(r: &Json, has_next: bool) -> Obs {
    let storable = r.get("storable").and_then(Json::as_bool).unwrap();
    let opt = |j: Option<&Json>| j.and_then(Json::as_str).map(String::from);
    let eval = if has_next && storable {
        let hit = r.get("hit").and_then(Json::as_bool).unwrap();
        let reval = match r.get("reval") {
            Some(Json::Null) | None => None,
            Some(x) => Some((x.get("sync").and_then(Json::as_bool).unwrap(), opt(x.get("inm")), opt(x.get("ims")))),
        };
        Some((hit, reval))
    } else {
        None
    };
    let n = |r: &Json, k: &str| r.get(k).and_then(Json::as_f64).unwrap();
    let b = |r: &Json, k: &str| r.get(k).and_then(Json::as_bool).unwrap();
    let reval = r.get("revalidated").filter(|_| storable).map(|x| {
        let (m, d) = (b(x, "matches"), b(x, "modified"));
        (m, d, (m || d).then(|| (b(x, "storable"), n(x, "max_age"), n(x, "age"), b(x, "stale"), n(x, "ttl"))))
    });
    Obs { storable, max_age: n(r, "max_age"), age: n(r, "age"), stale: b(r, "stale"), ttl: n(r, "ttl"), eval, reval }
}

struct Case {
    id: String,
    scenario: Scenario,
    has_next: bool,
    record: Obs,
}

fn load() -> Vec<Case> {
    let corpus = std::env::var("HTTPCACHE_CORPUS").unwrap_or(format!("{DIR}/corpus.jsonl"));
    let record = std::env::var("HTTPCACHE_RECORD").unwrap_or(format!("{DIR}/hcs.jsonl"));
    let corpus = fs::read_to_string(&corpus).unwrap();
    let record = fs::read_to_string(&record).unwrap();
    let mut rec = record.lines();
    let meta = json::parse(rec.next().unwrap()).unwrap();
    assert_eq!(meta.get("http-cache-semantics").and_then(Json::as_str), Some("4.3.0"), "record is not from http-cache-semantics 4.3.0");
    let mut cases = Vec::new();
    for (line, r) in corpus.lines().zip(rec) {
        let c = json::parse(line).unwrap();
        let r = json::parse(r).unwrap();
        let id = c.get("id").and_then(Json::as_str).unwrap().to_string();
        assert_eq!(r.get("id").and_then(Json::as_str), Some(id.as_str()), "record out of step with corpus");
        let scenario = scenario_from_json(&c).unwrap_or_else(|e| panic!("{id}: {e}"));
        let has_next = scenario.next.is_some();
        cases.push(Case { id, has_next, record: recorded(&r, has_next), scenario });
    }
    assert_eq!(cases.len(), corpus.lines().count(), "record has fewer lines than the corpus");
    cases
}

fn run(c: &Case, p: Profile) -> Obs {
    observe(&evaluate_core(&c.scenario, p), c.has_next)
}

#[test]
fn http_cache_semantics_matches_the_library() {
    let cases = load();
    let p = Model::HttpCacheSemantics.profile();
    let mut bad = Vec::new();
    let (mut stored, mut hits, mut revals) = (0, 0, 0);
    for c in &cases {
        let o = run(c, p);
        if o != c.record {
            bad.push(format!("{}:\n  ours    {:?}\n  library {:?}", c.id, o, c.record));
        }
        stored += o.storable as usize;
        if let Some((hit, reval)) = &o.eval {
            hits += *hit as usize;
            revals += reval.is_some() as usize;
        }
    }
    println!("oracle: {} cases, {} storable, {} answered from cache, {} revalidations: {} differ from http-cache-semantics 4.3.0", cases.len(), stored, hits, revals, bad.len());
    assert!(bad.is_empty(), "{} mismatches, first:\n{}", bad.len(), bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn every_quirk_is_needed_and_every_difference_explained() {
    if std::env::var("HTTPCACHE_CORPUS").is_ok() {
        return; // fresh corpora only check agreement
    }
    let cases = load();
    let hcs = Model::HttpCacheSemantics.profile();
    let rfc = Profile::RFC9111;
    // For each quirk: the scenarios where removing it from the library model
    // breaks agreement with the library (so the quirk is real), and the
    // scenarios where adding it alone to the RFC changes the RFC verdict.
    let mut needed: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut alone: BTreeMap<&str, usize> = BTreeMap::new();
    let mut differ = 0;
    let mut unexplained = Vec::new();
    for c in &cases {
        let r = run(c, rfc);
        let differs = r != c.record;
        differ += differs as usize;
        let mut why = Vec::new();
        for q in QUIRKS {
            if !hcs.has(q) {
                continue;
            }
            let without = run(c, hcs.without(q)) != c.record;
            if without {
                needed.entry(q.id()).or_default().push(&c.id);
            }
            let with = run(c, rfc.with(q)) != r;
            if with {
                *alone.entry(q.id()).or_default() += 1;
            }
            if differs && (without || with) {
                why.push(q.id());
            }
        }
        if differs && why.is_empty() {
            unexplained.push(c.id.clone());
        }
    }
    let mut tsv = String::from("quirk\tclause\tneeded_by\tchanges_rfc\twitness\n");
    let mut missing = Vec::new();
    for q in QUIRKS.iter().filter(|q| hcs.has(**q)) {
        let n = needed.get(q.id()).map_or(0, Vec::len);
        if n == 0 {
            missing.push(q.id());
        }
        let own = format!("w-{}", q.id());
        let witness = needed
            .get(q.id())
            .and_then(|v| v.iter().find(|id| id.starts_with(&own)).or(v.iter().find(|id| id.starts_with("w-"))).or(v.first()))
            .copied()
            .unwrap_or("-");
        tsv.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", q.id(), q.clause(), n, alone.get(q.id()).unwrap_or(&0), witness));
    }
    println!("divergence: {} of {} scenarios differ between RFC 9111 and http-cache-semantics; {} quirks, each needed by at least one", differ, cases.len(), needed.len());
    assert!(missing.is_empty(), "quirks no scenario needs (model is not minimal, or the corpus misses them): {missing:?}");
    assert!(unexplained.is_empty(), "RFC/library differences no single quirk explains: {:?}", &unexplained[..unexplained.len().min(10)]);
    let path = format!("{DIR}/divergences.tsv");
    if std::env::var("HTTPCACHE_WRITE_DIVERGENCES").is_ok() {
        fs::write(&path, &tsv).unwrap();
    }
    let committed = fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(committed, tsv, "tests/data/divergences.tsv is stale (make record)");
}

#[test]
fn witnesses_show_their_quirk() {
    if std::env::var("HTTPCACHE_CORPUS").is_ok() {
        return;
    }
    let corpus = fs::read_to_string(format!("{DIR}/corpus.jsonl")).unwrap();
    let cases = load();
    let hcs = Model::HttpCacheSemantics.profile();
    let mut n = 0;
    for (line, c) in corpus.lines().zip(&cases) {
        let j = json::parse(line).unwrap();
        let Some(q) = j.get("quirk").and_then(Json::as_str) else { continue };
        let q = Quirk::parse(q).unwrap_or_else(|| panic!("{}: unknown quirk {q}", c.id));
        assert_ne!(run(c, Profile::RFC9111), c.record, "{}: RFC 9111 and the library agree", c.id);
        assert_ne!(run(c, hcs.without(q)), c.record, "{}: the library model matches without {}", c.id, q.id());
        n += 1;
    }
    assert!(n >= QUIRKS.len(), "fewer witnesses ({n}) than quirks");
    let _ = MODELS;
}
