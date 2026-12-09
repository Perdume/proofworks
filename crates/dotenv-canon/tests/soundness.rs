//! Soundness: every file the strict parser accepts is read by all six loader models as
//! exactly the parser's variables, with no error. And every rejection rule is real: its
//! example is rejected with that rule, and the models disagree on it.
//!
//! The models reproduce the real loaders on the recorded corpus (tests/corpus.rs), and
//! `make verify-full` runs the real loaders on the accepted files written here.
mod support;

use std::collections::BTreeMap;

use dotenv_canon::{Dialect, Loaded, Loader, Rule, parse};
use support::corpus::{self, Rng};
use support::files;

struct Stats {
    files: usize,
    accepted: usize,
    /// rejected files on which all six models still agree, without an error
    portable_rejected: usize,
}

fn same_everywhere(loads: &[Loaded; 6]) -> bool {
    loads.iter().all(|l| l.error.is_none() && l.vars == loads[0].vars)
}

fn sound(loader: &mut Loader, text: &str, st: &mut Stats) {
    st.files += 1;
    match parse(text) {
        Ok(doc) => {
            st.accepted += 1;
            let want = doc.to_map();
            for d in Dialect::ALL {
                let got = loader.load(d, text);
                assert!(
                    got.error.is_none() && got.vars == want,
                    "{} reads accepted file {text:?} as {:?} (error {:?}), canonical reading {want:?}",
                    d.id(),
                    got.vars,
                    got.error
                );
            }
        }
        Err(_) => {
            if same_everywhere(&loader.load_all(text)) {
                st.portable_rejected += 1;
            }
        }
    }
}

fn report(name: &str, st: &Stats) {
    println!(
        "{name}: {} files, {} accepted and read identically by all six models; {} rejected files that the six happen to agree on",
        st.files, st.accepted, st.portable_rejected
    );
}

fn stats() -> Stats {
    Stats { files: 0, accepted: 0, portable_rejected: 0 }
}

/// Every value of up to 5 symbols (6 with DOTENV_CANON_DEPTH=1) after `A=`.
#[test]
fn every_short_value_is_sound() {
    const SYMBOLS: &[&str] = &[" ", "'", "\"", "\\", "$", "#", "{", "}", "n", "x", "\n", "`", "=", "\u{a0}", ":-"];
    let mut loader = Loader::new();
    let mut st = stats();
    files::exhaustive(SYMBOLS, 5 + files::extra_depth(), "A=", "\n", |s| sound(&mut loader, s, &mut st));
    report("values", &st);
}

/// Every line structure of up to 6 symbols (7 with DOTENV_CANON_DEPTH=1).
#[test]
fn every_short_line_structure_is_sound() {
    const SYMBOLS: &[&str] = &["A", "export", " ", "=", "#", "x", "\n", "\r", "\t", "'"];
    let mut loader = Loader::new();
    let mut st = stats();
    files::exhaustive(SYMBOLS, 6 + files::extra_depth(), "", "", |s| sound(&mut loader, s, &mut st));
    report("line structure", &st);
}

/// Every inline comment of up to 6 symbols (7 with DOTENV_CANON_DEPTH=1), after three kinds of value.
#[test]
fn every_short_comment_is_sound() {
    const SYMBOLS: &[&str] = &[" ", "\t", "#", "a", "\u{a0}", "'", "\"", "=", "\n"];
    let mut loader = Loader::new();
    let mut st = stats();
    for prefix in ["A=x #", "A='x' #", "A=\"x\" #", "#"] {
        files::exhaustive(SYMBOLS, 6 + files::extra_depth(), prefix, "\nB=2\n", |s| sound(&mut loader, s, &mut st));
    }
    report("comments", &st);
}

#[test]
fn random_sentences_and_near_misses_are_sound() {
    let mut loader = Loader::new();
    let mut st = stats();
    let mut rng = Rng(0x50_0e0d);
    for _ in 0..30_000 * (1 + files::extra_depth() * 4) {
        let s = files::sentence(&mut rng);
        sound(&mut loader, &s, &mut st);
        let m = files::mutate(&s, &mut rng);
        sound(&mut loader, &m, &mut st);
    }
    report("random sentences", &st);
}

/// The 91,364 recorded corpus files (where the models are known to equal the real loaders).
#[test]
fn recorded_corpus_is_sound() {
    let mut loader = Loader::new();
    let mut per: BTreeMap<String, Stats> = BTreeMap::new();
    for fam in corpus::families() {
        let st = per.entry(fam.name.to_string()).or_insert_with(stats);
        for text in &fam.cases {
            sound(&mut loader, text, st);
        }
    }
    for (name, st) in &per {
        report(&format!("corpus/{name}"), st);
    }
}

#[test]
fn every_rule_example_is_rejected_by_that_rule_and_splits_the_loaders() {
    let mut loader = Loader::new();
    for rule in Rule::ALL {
        let ex = rule.example();
        let err = parse(ex).expect_err(ex);
        assert_eq!(err.rule, rule, "example of {} {:?} is rejected as {}", rule.code(), ex, err.rule.code());
        let loads = loader.load_all(ex);
        assert!(!same_everywhere(&loads), "the six models agree on the example of {}: {ex:?}", rule.code());
        let distinct: std::collections::BTreeSet<String> =
            loads.iter().map(|l| format!("{:?}{:?}", l.vars, l.error)).collect();
        println!("{} {:<26} {} readings of {ex:?}", rule.code(), rule.name(), distinct.len());
    }
}
