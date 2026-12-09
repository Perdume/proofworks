//! The reader models against the real readers, recorded by
//! research/yamlguard/readers/record.py: 3,794 streams (Norway booleans,
//! 1.1 octal, sexagesimal, version-like floats, timestamps, null spellings,
//! `<<` merge keys, duplicate keys, key conversion, tags, multi-document
//! streams) read by 13 pinned libraries.
//!
//! Gate: for every case and every reader, the model's canonical result is
//! byte-for-byte what the library gave (the same value tree, or the same
//! class of refusal), except the reviewed rows of
//! tests/data/reader-exceptions.tsv. An exception that no longer differs
//! fails the test too, so the list cannot go stale.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{J, parse_json_stream};
use yamlguard::readers::{self, Reader};

struct Case {
    id: String,
    group: String,
    input: String,
    expect: BTreeMap<Reader, String>,
}

fn corpus() -> Vec<Case> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/readers.tsv");
    let text = std::fs::read_to_string(path).unwrap();
    let mut out: Vec<Case> = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 5, "bad row: {line}");
        if !f[4].is_empty() {
            let J::Str(input) = parse_json_stream(f[4]).remove(0) else { panic!("input is not a JSON string: {line}") };
            out.push(Case { id: f[0].to_string(), group: f[1].to_string(), input, expect: BTreeMap::new() });
        }
        let case = out.last_mut().unwrap();
        assert_eq!(case.id, f[0], "row out of order: {line}");
        for r in f[2].split(',') {
            let reader = Reader::from_name(r).unwrap_or_else(|| panic!("unknown reader {r}"));
            assert!(case.expect.insert(reader, f[3].to_string()).is_none(), "reader twice in case {}", case.id);
        }
    }
    out
}

fn exceptions() -> BTreeMap<(String, Reader), String> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/reader-exceptions.tsv");
    let mut out = BTreeMap::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let f: Vec<&str> = line.splitn(3, '\t').collect();
        assert_eq!(f.len(), 3, "bad exception row: {line}");
        let reader = Reader::from_name(f[1]).unwrap_or_else(|| panic!("unknown reader {}", f[1]));
        assert!(!f[2].trim().is_empty(), "exception without a reason: {line}");
        out.insert((f[0].to_string(), reader), f[2].to_string());
    }
    out
}

fn model(reader: Reader, input: &str) -> String {
    match readers::read(reader, input) {
        Ok(docs) => readers::canonical(&Ok(docs)),
        Err(Ok(e)) => readers::canonical(&Err(e)),
        Err(Err(e)) => format!("{{\"yamlguard-rejects\":\"{e}\"}}"),
    }
}

#[test]
fn models_match_recorded_readers() {
    let cases = corpus();
    assert!(cases.len() > 3000);
    let exceptions = exceptions();
    let show: usize = std::env::var("READERS_SHOW").ok().and_then(|s| s.parse().ok()).unwrap_or(5);
    let only: Option<Reader> = std::env::var("READERS_ONLY").ok().and_then(|s| Reader::from_name(&s));
    let mut checked = 0usize;
    let mut excused = 0usize;
    let mut bad: BTreeMap<Reader, Vec<String>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut stale = Vec::new();
    for c in &cases {
        assert_eq!(c.expect.len(), Reader::ALL.len(), "case {} lacks a reader", c.id);
        for (&reader, want) in &c.expect {
            if only.is_some_and(|o| o != reader) {
                continue;
            }
            checked += 1;
            let got = model(reader, &c.input);
            let key = (c.id.clone(), reader);
            if exceptions.contains_key(&key) {
                seen.insert(key);
                if &got == want {
                    stale.push(format!("{} {reader}", c.id));
                } else {
                    excused += 1;
                }
                continue;
            }
            if &got != want {
                bad.entry(reader)
                    .or_default()
                    .push(format!("case {} [{}] {:?}\n    {reader} real:  {want}\n    {reader} model: {got}", c.id, c.group, c.input));
            }
        }
    }
    let unknown: Vec<_> = exceptions.keys().filter(|k| !seen.contains(*k) && only.is_none_or(|o| o == k.1)).collect();
    let total_bad: usize = bad.values().map(Vec::len).sum();
    for (reader, list) in &bad {
        eprintln!("== {reader}: {} mismatches", list.len());
        for m in list.iter().take(show) {
            eprintln!("{m}");
        }
    }
    println!(
        "reader models: {checked} (case, reader) results checked, {} match the real library, {excused} reviewed exceptions, {total_bad} mismatches",
        checked - excused - total_bad
    );
    assert!(stale.is_empty(), "exceptions that now match (remove them): {stale:?}");
    assert!(unknown.is_empty(), "exceptions for cases not in the corpus: {unknown:?}");
    assert_eq!(total_bad, 0, "reader model mismatches: {:?}", bad.iter().map(|(r, l)| (r.name(), l.len())).collect::<Vec<_>>());
}

/// The node-by-node path `yamlguard readers` and `scalar` use (each scalar
/// read on its own, keys in the form they take in the loaded mapping)
/// against the same recordings: every one-entry case (`k: VALUE`,
/// `KEY: v`) whose reader result is that mapping or a refusal.
#[test]
fn node_readings_match_recorded_readers() {
    let cases = corpus();
    let exceptions = exceptions();
    let mut checked = 0usize;
    let mut bad = Vec::new();
    for c in &cases {
        let key = match c.group.as_str() {
            "value" | "random" | "time" | "tagged" => false,
            "key" => true,
            _ => continue,
        };
        let Ok(outcomes) = readers::entry_outcomes(&c.input, key, &Reader::ALL) else { continue };
        for (&reader, want) in &c.expect {
            if exceptions.contains_key(&(c.id.clone(), reader)) {
                continue;
            }
            let got = outcomes.iter().find(|(r, _)| *r == reader).map(|(_, o)| match o {
                Ok(v) => v.canonical(),
                Err(r) => format!("{{\"error\":\"{}\"}}", r.code()),
            });
            let want_node = if want.starts_with("{\"error\":") {
                Some(want.clone())
            } else if key {
                want.strip_prefix("[{\"map\":[[").and_then(|s| s.strip_suffix(",\"v\"]]}]")).map(String::from)
            } else {
                want.strip_prefix("[{\"map\":[[\"k\",").and_then(|s| s.strip_suffix("]]}]")).map(String::from)
            };
            match (want_node, got) {
                // the reader drops the entry (compose's `<<` value or `!reset`):
                // nothing to read, and a file left with no entry is empty
                (None, None) => {}
                (Some(w), None) if reader == Reader::Compose && w == "{\"error\":\"empty-file\"}" => {}
                (Some(w), Some(g)) if w == g => checked += 1,
                (w, g) => bad.push(format!("case {} {:?} {reader}: real {w:?} (from {want}), node {g:?}", c.id, c.input)),
            }
        }
    }
    for b in bad.iter().take(40) {
        eprintln!("{b}");
    }
    println!("node readings: {checked} (case, reader) results checked, {} mismatches", bad.len());
    assert!(checked > 30_000, "{checked}");
    assert!(bad.is_empty(), "{} node readings differ from the real readers", bad.len());
}
