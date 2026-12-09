//! Bounded model check of tarsync's agreement claim (GAPS G10).
//!
//! For every archive of the finite space B (`tests/common/bounded.rs`):
//! if tarsync accepts it (ambiguity rules only, the policy the claim is
//! about), each of the six reader models in `tests/models/` must read it
//! without error and list exactly tarsync's members (kind, path, link
//! target, content, mode, uid, gid, device numbers). The models are
//! transcriptions of the pinned readers' code, and `models_fidelity.rs`
//! requires them to reproduce all 185,610 recorded verdicts of the real
//! readers; `research/tarsync/bounded.py` (`make verify-full`) re-runs the
//! six real readers on every accepted archive of B.
//!
//! The report also counts, per rule, how many of B's rejections the six
//! models actually split on (they disagree or some fail): a rule whose
//! rejections never split anything in B is not shown necessary by B.
//!
//! `TARSYNC_BOUNDED_DUMP=dir` writes counterexamples to `dir/`.
mod common;
mod models;

use common::bounded;
use std::collections::BTreeMap;
use tarsync::{verify_with, Policy};

#[derive(Default)]
struct Tally {
    archives: u64,
    accepted: u64,
    counterexamples: Vec<String>,
    /// rule code -> (rejections, rejections the models split on)
    rules: BTreeMap<&'static str, (u64, u64)>,
}

fn check(i: u64, t: &mut BTreeMap<&'static str, Tally>, dump: Option<&str>) {
    let (space, a) = bounded::generate(i);
    let e = t.entry(space).or_default();
    e.archives += 1;
    let outs = models::run_all(&a);
    match verify_with(&a, Policy::AMBIGUITY_ONLY) {
        Ok(c) => {
            e.accepted += 1;
            let want = common::listing_text(&a, &c);
            for ((letter, _), l) in models::READERS.iter().zip(&outs) {
                let bad = match &l.err {
                    Some(err) => Some(format!("fails: {err}")),
                    None if models::listing_text(l) != want => Some("lists other members".to_string()),
                    None => None,
                };
                if let Some(why) = bad {
                    e.counterexamples.push(format!("{space} b{i}: {letter} {why}"));
                    if let Some(d) = dump {
                        std::fs::create_dir_all(d).unwrap();
                        std::fs::write(format!("{d}/b{i}.tar"), &a).unwrap();
                    }
                }
            }
        }
        Err(err) => {
            let first = models::digest(&outs[0]);
            let split = outs.iter().any(|l| models::digest(l) != first || first.is_none());
            let r = e.rules.entry(err.rule.code()).or_default();
            r.0 += 1;
            r.1 += u64::from(split);
        }
    }
}

#[test]
fn every_accepted_archive_of_b_is_read_identically_by_all_six_reader_models() {
    let n = bounded::count();
    let dump = std::env::var("TARSYNC_BOUNDED_DUMP").ok();
    let threads = std::thread::available_parallelism().map_or(4, |p| p.get()).min(16) as u64;
    let parts: Vec<BTreeMap<&'static str, Tally>> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|k| {
                let dump = dump.clone();
                s.spawn(move || {
                    let mut t = BTreeMap::new();
                    let mut i = k;
                    while i < n {
                        check(i, &mut t, dump.as_deref());
                        i += threads;
                    }
                    t
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut all: BTreeMap<&'static str, Tally> = BTreeMap::new();
    for p in parts {
        for (k, v) in p {
            let e = all.entry(k).or_default();
            e.archives += v.archives;
            e.accepted += v.accepted;
            e.counterexamples.extend(v.counterexamples);
            for (r, (a, b)) in v.rules {
                let x = e.rules.entry(r).or_default();
                x.0 += a;
                x.1 += b;
            }
        }
    }
    let (mut total, mut acc, mut cex) = (0, 0, 0);
    let mut rules: BTreeMap<&'static str, (u64, u64)> = BTreeMap::new();
    let mut report = String::new();
    for s in &bounded::SPACES {
        let t = all.remove(s.name).unwrap_or_default();
        report.push_str(&format!(
            "  {:<11} {:>7} archives {:>6} accepted {:>3} counterexamples\n",
            s.name,
            t.archives,
            t.accepted,
            t.counterexamples.len()
        ));
        total += t.archives;
        acc += t.accepted;
        cex += t.counterexamples.len();
        for c in t.counterexamples.iter().take(8) {
            report.push_str(&format!("      {c}\n"));
        }
        for (r, (a, b)) in t.rules {
            let x = rules.entry(r).or_default();
            x.0 += a;
            x.1 += b;
        }
    }
    report.push_str("  rejections by rule (and how many the six models split on):\n");
    for (r, (a, b)) in &rules {
        report.push_str(&format!("    {r} {a:>7} {b:>7}\n"));
    }
    eprintln!("{report}");
    eprintln!("bounded model check: {total} archives in B, {acc} accepted, {cex} counterexamples against six reader models");
    assert_eq!(total, n);
    assert_eq!(cex, 0, "accepted archives of B that some reader model reads differently");
}

/// The random generator of the soundness record (`archgen::random`), on
/// seeds never recorded: every archive tarsync accepts must be read
/// identically by the six models. `make model-fresh` runs millions of seeds
/// (`examples/bounded.rs random`); this keeps a slice of it in the quick gate.
#[test]
fn random_archives_tarsync_accepts_are_read_identically_by_all_six_reader_models() {
    const START: u64 = 5_000_000;
    const COUNT: u64 = 100_000;
    let threads = std::thread::available_parallelism().map_or(4, |p| p.get()).min(16) as u64;
    let parts: Vec<(u64, Vec<String>)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|k| {
                s.spawn(move || {
                    let (mut acc, mut cex) = (0u64, Vec::new());
                    let mut seed = START + k;
                    while seed < START + COUNT {
                        let a = common::generate("r", seed);
                        if let Ok(c) = verify_with(&a, Policy::AMBIGUITY_ONLY) {
                            acc += 1;
                            let want = common::listing_text(&a, &c);
                            for ((letter, _), l) in models::READERS.iter().zip(&models::run_all(&a)) {
                                if l.err.is_some() || models::listing_text(l) != want {
                                    cex.push(format!("r{seed}: {letter}"));
                                }
                            }
                        }
                        seed += threads;
                    }
                    (acc, cex)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let acc: u64 = parts.iter().map(|p| p.0).sum();
    let cex: Vec<&String> = parts.iter().flat_map(|p| &p.1).collect();
    eprintln!("random model check: {COUNT} archives, {acc} accepted, {} counterexamples against six reader models", cex.len());
    assert!(cex.is_empty(), "{cex:?}");
}
