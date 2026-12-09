//! Oracle test: verdiff::pep440 specifiers and ordering against Python
//! `packaging` 26.3 (the version pip 26.3 vendors), from the corpus
//! research/verdiff/specifiers/gen.py writes to tests/data/.
use std::collections::HashMap;

use verdiff::pep440::{Specifier, SpecifierError, SpecifierSet, compare, parse, ranges};

const SETS: &str = include_str!("data/spec-sets.tsv");
const CONTAINS: &str = include_str!("data/spec-contains.tsv");
const FILTER: &str = include_str!("data/spec-filter.tsv");
const ORDER: &str = include_str!("data/pep440-order.tsv");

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
    data.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split('\t').collect())
}

const PRE: [Option<bool>; 3] = [None, Some(true), Some(false)];

fn tf(b: bool) -> char {
    if b { 'T' } else { 'F' }
}

fn load_sets(data: &str) -> HashMap<String, String> {
    rows(data)
        .map(|r| (r[0].to_string(), unesc(r[1])))
        .collect()
}

#[test]
fn specifier_sets_match_packaging() {
    check_sets(SETS);
}

#[test]
fn contains_matches_packaging() {
    check_contains(SETS, CONTAINS);
}

#[test]
fn filter_matches_packaging() {
    check_filter(SETS, FILTER);
}

/// A larger corpus from `gen.py --fuzz N SEED DIR`, outside the repository:
/// `VERDIFF_SPEC_FUZZ=DIR cargo test --release -p verdiff --test specifiers -- --ignored`.
#[test]
#[ignore]
fn fuzz_corpus_from_env() {
    let dir = std::env::var("VERDIFF_SPEC_FUZZ")
        .expect("VERDIFF_SPEC_FUZZ=<dir written by gen.py --fuzz>");
    let read = |n: &str| std::fs::read_to_string(format!("{dir}/{n}")).unwrap();
    let (sets, contains, filter, order) = (
        read("spec-sets.tsv"),
        read("spec-contains.tsv"),
        read("spec-filter.tsv"),
        read("pep440-order.tsv"),
    );
    check_sets(&sets);
    check_contains(&sets, &contains);
    check_filter(&sets, &filter);
    check_order(&order);
}

fn check_sets(data: &str) {
    let mut fails = Vec::new();
    let (mut ok, mut invalid, mut crash, mut ranges_checked) = (0, 0, 0, 0);
    for r in rows(data) {
        let input = unesc(r[1]);
        let got = SpecifierSet::parse(&input);
        match (r[2], &got) {
            ("invalid", Err(e)) if *e != SpecifierError::NonAsciiLabel => invalid += 1,
            (s, Err(SpecifierError::NonAsciiLabel)) if s.starts_with("crash:") => crash += 1,
            ("ok", Ok(set)) => {
                ok += 1;
                let want_str = unesc(r[3]);
                if set.to_string() != want_str {
                    fails.push(format!(
                        "{input:?}: str {:?} != packaging {want_str:?}",
                        set.to_string()
                    ));
                }
                let pre = match set.prereleases() {
                    None => "None",
                    Some(true) => "True",
                    Some(false) => "False",
                };
                if pre != r[4] {
                    fails.push(format!(
                        "{input:?}: prereleases {pre} != packaging {}",
                        r[4]
                    ));
                }
                let unsat: String = PRE
                    .iter()
                    .map(|&p| tf(set.clone().with_prereleases(p).is_unsatisfiable()))
                    .collect();
                if unsat != r[5] {
                    fails.push(format!(
                        "{input:?}: is_unsatisfiable(None,True,False) {unsat} != packaging {}",
                        r[5]
                    ));
                }
                if r[6] != "-" {
                    ranges_checked += 1;
                    let want = unesc(r[6]);
                    let got = ranges::format(set.ranges());
                    if got != want {
                        fails.push(format!("{input:?}: ranges {got:?} != packaging {want:?}"));
                    }
                }
            }
            (want, got) => fails.push(format!(
                "{input:?}: packaging {want}, verdiff {:?}",
                got.as_ref().map(|s| s.to_string())
            )),
        }
    }
    assert!(
        fails.is_empty(),
        "{} failures:\n{}",
        fails.len(),
        fails.join("\n")
    );
    println!(
        "oracle: SpecifierSet::parse/str/prereleases/is_unsatisfiable == packaging on {} sets ({ok} valid, {invalid} invalid, {crash} that packaging accepts and then crashes on); ranges == packaging on {ranges_checked}",
        ok + invalid + crash
    );
}

fn check_contains(sets: &str, data: &str) {
    let sets = load_sets(sets);
    let mut parsed: HashMap<&str, SpecifierSet> = HashMap::new();
    let mut fails = Vec::new();
    let (mut n, mut single) = (0, 0);
    for r in rows(data) {
        let set = parsed
            .entry(r[0])
            .or_insert_with(|| SpecifierSet::parse(&sets[r[0]]).unwrap());
        let v = unesc(r[1]);
        let got: String = PRE.iter().map(|&p| tf(set.contains(&v, p))).collect();
        if got != r[2][..3] {
            fails.push(format!(
                "{:?} contains {v:?} (None,True,False): {got} != packaging {}",
                sets[r[0]],
                &r[2][..3]
            ));
        }
        if r[2].len() == 6 {
            let spec = Specifier::parse(&set.specifiers()[0].to_string()).unwrap();
            let got: String = PRE.iter().map(|&p| tf(spec.contains(&v, p))).collect();
            if got != r[2][3..] {
                fails.push(format!(
                    "Specifier {spec} contains {v:?}: {got} != packaging {}",
                    &r[2][3..]
                ));
            }
            single += 1;
        }
        n += 1;
    }
    assert!(
        fails.len() == 0,
        "{} failures (of {n}):\n{}",
        fails.len(),
        fails[..fails.len().min(60)].join("\n")
    );
    println!(
        "oracle: SpecifierSet::contains == packaging on {n} set/version pairs x 3 pre-release policies ({single} also Specifier::contains)"
    );
}

fn check_filter(sets: &str, data: &str) {
    let sets = load_sets(sets);
    let mut fails = Vec::new();
    let mut n = 0;
    for r in rows(data) {
        let set = SpecifierSet::parse(&sets[r[0]]).unwrap();
        let cands: Vec<String> = if r[1].is_empty() {
            Vec::new()
        } else {
            r[1].split(',').map(unesc).collect()
        };
        for (k, &p) in PRE.iter().enumerate() {
            let kept = set.filter(cands.iter().map(String::as_str), p);
            let idx: Vec<String> = kept
                .iter()
                .map(|k| cands.iter().position(|c| c == k).unwrap().to_string())
                .collect();
            let got = if idx.is_empty() {
                "-".to_string()
            } else {
                idx.join(",")
            };
            if got != r[2 + k] {
                fails.push(format!(
                    "{:?} filter {cands:?} prereleases={p:?}: {got} != packaging {}",
                    sets[r[0]],
                    r[2 + k]
                ));
            }
        }
        n += 1;
    }
    assert!(
        fails.is_empty(),
        "{} failures:\n{}",
        fails.len(),
        fails[..fails.len().min(60)].join("\n")
    );
    println!(
        "oracle: SpecifierSet::filter == packaging on {n} candidate lists x 3 pre-release policies"
    );
}

#[test]
fn ordering_matches_packaging() {
    check_order(ORDER);
}

fn check_order(data: &str) {
    let mut fails = Vec::new();
    let mut n = 0;
    for r in rows(data) {
        let (a, b) = (unesc(r[0]), unesc(r[1]));
        let want: i32 = r[2].parse().unwrap();
        let got = compare(&parse(&a).unwrap(), &parse(&b).unwrap()) as i32;
        if got != want {
            fails.push(format!("{a:?} vs {b:?}: {got} != packaging {want}"));
        }
        n += 1;
    }
    assert!(
        fails.is_empty(),
        "{} failures:\n{}",
        fails.len(),
        fails[..fails.len().min(60)].join("\n")
    );
    println!("oracle: pep440::compare == packaging Version ordering on {n} pairs");
}

/// Internal consistency: on every pair of specifiers built from one version
/// family (where packaging's AFTER_LOCALS / AFTER_POSTS boundaries and .dev0
/// edges meet), membership in the intersected ranges equals "every specifier
/// admits it", and a set is unsatisfiable only when nothing in the family
/// matches. 1.6M checks; the engine is the corpus-verified port of
/// packaging's, so this is evidence that packaging's intersection is exact.
#[test]
fn intersection_equals_every_specifier() {
    let fam = [
        "1.0",
        "1.0.0",
        "1.0+l",
        "1.0+1",
        "1.0.post0",
        "1.0.post1",
        "1.0.post1+l",
        "1.0.post1.dev0",
        "1.0.post0.dev3",
        "1.0.dev0",
        "1.0.dev1",
        "1.0.dev1+l",
        "1.0a1",
        "1.0a1+l",
        "1.0a1.post0",
        "1.0a1.post1.dev0",
        "1.0a1.dev0",
        "1.0a2.dev0",
        "1.0a2",
        "1.0rc1",
        "1.0b1.post2",
        "1.1.dev0",
        "1.1",
        "1.1a1",
        "1.0.0.1",
        "1.0.0.0.1.dev0",
        "0.9",
        "0.dev0",
        "0",
        "1!0.1",
        "2.dev0",
        "1.0.1.dev0",
        "1.0.post2.dev0",
        "1.0a1.post0.dev0",
    ];
    let mut specs = Vec::new();
    for op in ["~=", "==", "!=", "<=", ">=", "<", ">"] {
        for v in fam {
            let s = format!("{op}{v}");
            if Specifier::parse(&s).is_ok() {
                specs.push(s);
            }
        }
    }
    for w in ["1.*", "1.0.*", "1.0.0.*", "0.*", "1.1.*"] {
        specs.push(format!("=={w}"));
        specs.push(format!("!={w}"));
    }
    let (mut n, mut fails) = (0, Vec::new());
    for a in &specs {
        for b in &specs {
            let text = format!("{a},{b}");
            let set = SpecifierSet::parse(&text).unwrap();
            let mut any = false;
            for v in fam {
                let in_set = set.contains(v, Some(true));
                let every = set.specifiers().iter().all(|s| s.contains(v, Some(true)));
                any |= every;
                n += 1;
                if in_set != every {
                    fails.push(format!(
                        "{text} {v}: intersection {in_set}, every specifier {every}"
                    ));
                }
            }
            if any && set.is_unsatisfiable() {
                fails.push(format!(
                    "{text}: unsatisfiable, yet a family version matches"
                ));
            }
        }
    }
    assert!(
        fails.is_empty(),
        "{} failures:\n{}",
        fails.len(),
        fails[..fails.len().min(40)].join("\n")
    );
    println!(
        "oracle: intersection == every specifier on {n} family checks ({} specifier pairs)",
        specs.len() * specs.len()
    );
}
