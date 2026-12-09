//! The portable profile against the eight reader models.
//!
//! Soundness: every document that [`csvguard::check`] passes is read by every model as the
//! RFC 4180 table ([`csvguard::parse`]), with no error (up to the two allowances of the
//! default profile). Checked on every document of up to 6 characters over an alphabet of
//! the characters that matter, and on the 320,062 documents of the oracle corpus.
//!
//! Each rule is also shown to be needed: its example breaks only that rule, and every
//! reader the rule names reads the example differently.
mod support;

use csvguard::{Dialect, Profile, Reading, Rule, check, parse};
use std::thread;
use support::corpus;

/// The RFC 4180 table of a UTF-8 document.
fn rfc_table(doc: &str) -> Vec<Vec<String>> {
    parse(doc.as_bytes())
        .rows()
        .into_iter()
        .map(|r| r.into_iter().map(|v| String::from_utf8(v.into_owned()).unwrap()).collect())
        .collect()
}

/// Why `reading` is not the RFC table under `profile`, if it is not.
fn differs(d: Dialect, reading: &Reading, table: &[Vec<String>], doc: &str, profile: Profile) -> Option<String> {
    let strict = profile.strict;
    if let Some(e) = &reading.error {
        if !(d == Dialect::Papaparse && e == "UndetectableDelimiter" && !strict) {
            return Some(format!("error {e}"));
        }
    }
    let mut rows: &[Vec<Option<String>>] = &reading.rows;
    let ends_with_break = doc.ends_with('\n') || doc.ends_with('\r');
    if d == Dialect::Papaparse
        && !strict
        && ends_with_break
        && rows.len() == table.len() + 1
        && rows.last() == Some(&vec![Some(String::new())])
    {
        rows = &rows[..table.len()];
    }
    if rows.len() != table.len() {
        return Some(format!("{} rows, RFC {}", rows.len(), table.len()));
    }
    for (i, (got, want)) in rows.iter().zip(table).enumerate() {
        if got.len() != want.len() {
            return Some(format!("row {i}: {} fields, RFC {}", got.len(), want.len()));
        }
        for (j, (g, w)) in got.iter().zip(want).enumerate() {
            let ok = match g {
                Some(g) => g == w,
                None => d == Dialect::Ruby && !strict && w.is_empty(),
            };
            if !ok {
                return Some(format!("row {i} field {j}: {g:?}, RFC {w:?}"));
            }
        }
    }
    None
}

/// The readers that read `doc` other than as its RFC table.
fn disagreeing(doc: &str, profile: Profile) -> Vec<(Dialect, String)> {
    let table = rfc_table(doc);
    Dialect::ALL
        .into_iter()
        .filter_map(|d| differs(d, &d.read(doc), &table, doc, profile).map(|why| (d, why)))
        .collect()
}

/// Checks soundness of both profiles on `docs`, in parallel; returns (documents, portable
/// under default, portable under strict) and panics with the first counterexamples.
fn soundness(docs: &[String]) -> (usize, usize, usize) {
    let threads = thread::available_parallelism().map_or(4, |n| n.get());
    let per = docs.len().div_ceil(threads).max(1);
    let results: Vec<(usize, usize, Vec<String>)> = thread::scope(|s| {
        let handles: Vec<_> = docs
            .chunks(per)
            .map(|part| {
                s.spawn(move || {
                    let (mut ok, mut ok_strict, mut bad) = (0, 0, Vec::new());
                    for doc in part {
                        for strict in [false, true] {
                            let profile = Profile { strict };
                            if !check(doc.as_bytes(), profile).is_empty() {
                                continue;
                            }
                            if strict {
                                ok_strict += 1
                            } else {
                                ok += 1
                            }
                            for (d, why) in disagreeing(doc, profile) {
                                if bad.len() < 20 {
                                    bad.push(format!("{doc:?} (strict {strict}): {} {why}", d.id()));
                                }
                            }
                        }
                    }
                    (ok, ok_strict, bad)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let bad: Vec<String> = results.iter().flat_map(|r| r.2.iter().cloned()).take(20).collect();
    assert!(bad.is_empty(), "portable documents read differently:\n{}", bad.join("\n"));
    (docs.len(), results.iter().map(|r| r.0).sum(), results.iter().map(|r| r.1).sum())
}

#[test]
fn portable_documents_read_alike_exhaustive() {
    let alphabet = ["a", ",", "\"", "\n", "\r", " ", "\t", "\\", ";", "\0", "é", "\u{feff}"];
    let depth = std::env::var("CSVGUARD_DEPTH").map_or(6, |d| d.parse().unwrap());
    let docs = corpus::exhaustive(&alphabet, depth, &[]);
    let (n, ok, ok_strict) = soundness(&docs);
    println!(
        "exhaustive (up to {depth} characters): {n} documents, {ok} portable ({ok_strict} strictly), all read alike by the eight models"
    );
}

#[test]
fn portable_documents_read_alike_corpus() {
    let docs: Vec<String> = corpus::families().into_iter().flat_map(|f| f.docs).collect();
    let (n, ok, ok_strict) = soundness(&docs);
    println!("oracle corpus: {n} documents, {ok} portable ({ok_strict} strictly), all read alike by the eight models");
}

#[test]
fn every_rule_is_needed() {
    for rule in Rule::ALL {
        let profile = Profile { strict: rule.strict_only() };
        let mut off: Vec<Dialect> = Vec::new();
        for &example in rule.examples() {
            let found: Vec<Rule> = check(example, profile).into_iter().map(|v| v.rule).collect();
            assert!(
                !found.is_empty() && found.iter().all(|&r| r == rule),
                "{rule}: example {:?} breaks {found:?}",
                String::from_utf8_lossy(example)
            );
            if let Ok(text) = std::str::from_utf8(example) {
                off.extend(disagreeing(text, profile).into_iter().map(|(d, _)| d));
            }
        }
        if rule == Rule::U01 || rule == Rule::S01 {
            continue; // the models take text; S01 is field_limit below
        }
        off.sort();
        off.dedup();
        assert_eq!(off, rule.readers(), "{rule}: the readers that read its examples differently");
    }
    println!(
        "rules: each of the {} rules has examples that break only it, misread by exactly the readers it names",
        Rule::ALL.len()
    );
}

#[test]
fn field_limit() {
    let at = format!("a,{}\n", "x".repeat(csvguard::portable::FIELD_LIMIT));
    let over = format!("a,{}\n", "é".repeat(csvguard::portable::FIELD_LIMIT + 1));
    assert!(check(at.as_bytes(), Profile::default()).is_empty());
    let found: Vec<Rule> = check(over.as_bytes(), Profile::default()).into_iter().map(|v| v.rule).collect();
    assert_eq!(found, [Rule::S01]);
    let off: Vec<Dialect> = disagreeing(&over, Profile::default()).into_iter().map(|(d, _)| d).collect();
    assert_eq!(off, Rule::S01.readers());
}

#[test]
fn violations_have_positions() {
    let doc = b"id,name\r\n1,\"x\"y\r\n2,b\"c\r\n";
    let got: Vec<String> = check(doc, Profile::default()).iter().map(|v| v.to_string()).collect();
    assert_eq!(got, ["3:4: R01 quote inside an unquoted field", "2:6: R02 text after a closing quote"]);
}
