//! The portable profile against the eight reader models.
//!
//! Soundness: every document that [`csvguard::check`] passes is read by every model as the
//! RFC 4180 table ([`csvguard::parse`]), with no error (up to the three allowances of the
//! default profile). Checked on every document of up to 6 characters over an alphabet of
//! the characters that matter, on the 320,066 documents of the oracle corpus, and on random
//! tables that are awkward where a data chunk of pandas starts.
//!
//! Each rule is also shown to be needed: its example breaks only that rule, and every
//! reader the rule names reads the example differently.
mod support;

use csvguard::portable::PANDAS_CHUNK;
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

/// The document for a message; of a long one, what is around the start of pandas' chunks.
fn show(doc: &str) -> String {
    if doc.len() <= 400 {
        return format!("{doc:?}");
    }
    let around = |chunk: usize| &doc.as_bytes()[chunk - 30..doc.len().min(chunk + 30)];
    let chunks = (PANDAS_CHUNK..doc.len()).step_by(PANDAS_CHUNK);
    let parts: Vec<_> = chunks.map(|chunk| String::from_utf8_lossy(around(chunk))).collect();
    format!("{} bytes, ... {parts:?} ...", doc.len())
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
                                let why: String = why.chars().take(200).collect();
                                if bad.len() < 20 {
                                    bad.push(format!("{} (strict {strict}): {} {why}", show(doc), d.id()));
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

/// Whether `doc` breaks S02 and nothing else; pandas alone must then read another table.
fn cut_by_pandas(doc: &str) -> bool {
    let found = check(doc.as_bytes(), Profile::default());
    let cut = !found.is_empty() && found.iter().all(|v| v.rule == Rule::S02);
    if cut {
        let off: Vec<Dialect> = disagreeing(doc, Profile::default()).into_iter().map(|(d, _)| d).collect();
        assert_eq!(off, [Dialect::Pandas], "{}: {found:?}", show(doc));
    }
    cut
}

#[test]
fn portable_documents_read_alike_at_chunk_boundaries() {
    let deep = std::env::var("CSVGUARD_DEPTH").is_ok();
    let (mut n, mut ok, mut ok_strict, mut cut) = (0, 0, 0, 0);
    for batch in 0..if deep { 32 } else { 2 } {
        let doc = |i: u64| corpus::chunk_doc(&mut corpus::Rng::new(0xC40C + batch * 64 + i));
        let docs: Vec<String> = (0..64).map(doc).collect();
        let found = soundness(&docs);
        (n, ok, ok_strict) = (n + found.0, ok + found.1, ok_strict + found.2);
        cut += thread::scope(|s| {
            let parts: Vec<_> =
                docs.chunks(16).map(|part| s.spawn(|| part.iter().filter(|doc| cut_by_pandas(doc)).count())).collect();
            parts.into_iter().map(|part| part.join().unwrap()).sum::<usize>()
        });
    }
    println!(
        "chunk boundaries: {n} tables, {ok} portable ({ok_strict} strictly), all read alike by the eight models; {cut} break S02 alone, all misread by pandas alone"
    );
    assert!(ok > n / 2 && ok_strict > n / 8 && cut > n / 8);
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
        if matches!(rule, Rule::U01 | Rule::S01 | Rule::S02) {
            continue; // the models take text; S01 and S02 are field_limit and chunk_boundary below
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
fn chunk_boundary() {
    let found = |doc: &str| -> Vec<String> {
        let found = check(doc.as_bytes(), Profile::default());
        found.iter().map(|v| format!("{}:{} {}", v.line, v.column, v.rule)).collect()
    };
    // Blanks at the start of a record, the first of them the last byte of the chunk.
    let blanks = "   a,b\n".repeat(40_000);
    assert!(blanks[PANDAS_CHUNK..].starts_with("  a,b\n"));
    assert_eq!(found(&blanks), ["37450:2 S02"]);
    assert!(cut_by_pandas(&blanks));
    // A U+FEFF in the first record, in quotes too.
    let text = "한".repeat(PANDAS_CHUNK / 3); // one byte short of a chunk
    for bom in [format!("{text}a\u{feff}b,c\n"), format!("\"{text}\u{feff}b\",c\n")] {
        assert!(bom[PANDAS_CHUNK..].starts_with("\u{feff}b"));
        assert_eq!(found(&bom), ["1:87383 S02"]);
        assert!(cut_by_pandas(&bom));
    }
    // The U+FEFF in a later record; blanks inside a record, after the start of the chunk, or
    // in quotes: nothing is lost. (The document, and its second chunk.)
    for (doc, chunk) in [
        (format!("a,b\n{}\u{feff}b,c\n", &text[3..]), "\u{feff}b,c\n"),
        (format!("{text}   b,c\n"), "  b,c\n"),
        (format!("a,b\n{},c\n   a,b\n", &text[6..]), "   a,b\n"),
        (format!("a,b\n{},c\n\"   a\",b\n", &text[9..]), " a\",b\n"),
    ] {
        assert_eq!(&doc[PANDAS_CHUNK..], chunk);
        assert_eq!(found(&doc), [""; 0], "{}", show(&doc));
        assert_eq!(disagreeing(&doc, Profile::default()), [], "{}", show(&doc));
    }
}

#[test]
fn violations_have_positions() {
    let doc = b"id,name\r\n1,\"x\"y\r\n2,b\"c\r\n";
    let got: Vec<String> = check(doc, Profile::default()).iter().map(|v| v.to_string()).collect();
    assert_eq!(got, ["3:4: R01 quote inside an unquoted field", "2:6: R02 text after a closing quote"]);
}
