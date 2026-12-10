//! The check catalog: (1) every check's model gives the same outcome as the
//! check's own code run in its language (research/pathguard/idioms.*), and
//! (2) the bounded search finds an escape exactly for the checks the
//! catalog says fail, and every witness it reports was replayed by (1).

use std::collections::{BTreeMap, BTreeSet};

use pathguard::idiom::{Expect, Kind, Outcome, catalog, default_ctx, find};
use pathguard::land::Os;
use pathguard::search::{alphabet, search};

const FILES: [(&str, &str); 5] = [
    ("python", include_str!("data/idioms-py.tsv")),
    ("node", include_str!("data/idioms-node.tsv")),
    ("go", include_str!("data/idioms-go.tsv")),
    ("java", include_str!("data/idioms-java.tsv")),
    ("rust", include_str!("data/idioms-rust.tsv")),
];

fn shown(o: &Outcome) -> String {
    match o {
        Outcome::Blocked => "blocked".into(),
        Outcome::Error(e) => format!("error:{e}"),
        Outcome::Opens(p) => format!("opens:{p}"),
    }
}

fn depth(os: Os) -> usize {
    match os {
        Os::Posix => 6,
        Os::Windows => 5,
    }
}

#[test]
fn replay_matches_each_language() {
    let mut replayed: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut rows = 0;
    let mut bad = 0;
    for (lang, text) in FILES {
        for line in text.lines() {
            let mut f = line.splitn(3, '\t');
            let (id, input, want) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
            let idiom = find(id).unwrap_or_else(|| panic!("{lang}: unknown check {id}"));
            let got = shown(&idiom.outcome(default_ctx(idiom.os), input));
            if got != want {
                bad += 1;
                if bad <= 10 {
                    eprintln!("{id} {input:?}: {lang} {want:?}, model {got:?}");
                }
            }
            replayed.entry(idiom.id).or_default().insert(input.to_string());
            rows += 1;
        }
    }
    for i in catalog() {
        assert!(replayed.contains_key(i.id), "{} has no replay rows", i.id);
    }
    println!("replay: {} checks x their inputs = {rows} outcomes from the real code, {bad} mismatches", replayed.len());
    assert_eq!(bad, 0);

    // Every witness the search reports at its default depth was replayed.
    for i in catalog() {
        let ctx = default_ctx(i.os);
        let r = search(i, ctx, &alphabet(i.os, ctx.base), depth(i.os));
        for w in &r.witnesses {
            assert!(
                replayed[i.id].contains(&w.input),
                "{}: witness {:?} missing from the replay corpus (re-run research/pathguard/idiom_cases.py)",
                i.id,
                w.input
            );
        }
    }
}

#[test]
fn search_agrees_with_catalog() {
    let mut fails = 0;
    let mut holds = 0;
    let mut evaluated = 0u64;
    for i in catalog() {
        let ctx = default_ctx(i.os);
        let r = search(i, ctx, &alphabet(i.os, ctx.base), depth(i.os));
        evaluated += r.evaluated;
        match i.expect {
            Expect::Fails => {
                assert!(
                    r.escapes(),
                    "{} is catalogued as failing but no input up to {} tokens escapes",
                    i.id,
                    depth(i.os)
                );
                fails += 1;
            }
            Expect::Holds => {
                assert!(!r.escapes(), "{} is catalogued as holding but {:?} escapes", i.id, r.witnesses[0].input);
                holds += 1;
            }
        }
    }
    println!(
        "search: {fails} checks fail with a witness, {holds} hold on every input up to 6 (POSIX) / 5 (Windows) tokens, {evaluated} runs"
    );
}

fn witnesses(id: &str) -> Vec<(String, Kind)> {
    let i = find(id).unwrap();
    let ctx = default_ctx(i.os);
    search(i, ctx, &alphabet(i.os, ctx.base), depth(i.os))
        .witnesses
        .into_iter()
        .map(|w| (w.input, w.verdict.kind.unwrap()))
        .collect()
}

#[test]
fn shortest_witnesses() {
    let first = |id: &str| witnesses(id).into_iter().map(|(s, k)| format!("{s} {}", k.name())).collect::<Vec<_>>();
    assert_eq!(first("py.abspath-startswith"), ["../app2 sibling-prefix"]);
    assert_eq!(first("py.split-dotdot"), ["/ absolute-input"]);
    assert_eq!(first("node.join-startswith"), ["../app2 sibling-prefix"]);
    assert_eq!(first("java.resolve-startswith"), [".. dot-dot", "../app2 sibling-prefix"]);
    assert_eq!(first("rust.join-starts-with"), [".. dot-dot", "../app2 sibling-prefix"]);
    assert_eq!(first("py.pathlib-is-relative-to"), [".. dot-dot", "../app2 sibling-prefix"]);
    assert!(first("py.replace-dotdot").contains(&"/ absolute-input".to_string()));
    assert!(first("node.decode-after-check").contains(&".%2e dot-dot".to_string()));
    assert!(first("py.unquote-after-check").contains(&"%2f absolute-input".to_string()));
    let win = first("py.win.posix-style-check");
    for w in ["\\ absolute-input", "D: other-drive", "..\\ dot-dot", "\\\\x\\x unc", "\\\\.\\x device-namespace"] {
        assert!(win.contains(&w.to_string()), "py.win.posix-style-check misses {w}: {win:?}");
    }
    assert_eq!(first("go.win.clean-rooted"), ["..\\ dot-dot", "..\\app2 sibling-prefix"]);
    // `....//` is the classic bypass of a one-pass replace('../', '').
    let i = find("py.replace-dotdot").unwrap();
    let v = i.verdict(default_ctx(Os::Posix), "....//etc/passwd");
    assert_eq!(v.landing.unwrap().to_string(), "/srv/etc/passwd");
    println!("witnesses: shortest escapes pinned for 12 checks");
}

/// `make verify-full`: one token deeper than the quick gate.
#[test]
#[ignore]
fn deep_search() {
    let mut evaluated = 0u64;
    for i in catalog() {
        let ctx = default_ctx(i.os);
        let r = search(i, ctx, &alphabet(i.os, ctx.base), depth(i.os) + 1);
        evaluated += r.evaluated;
        assert_eq!(r.escapes(), i.expect == Expect::Fails, "{} at depth {}", i.id, depth(i.os) + 1);
    }
    println!(
        "deep search: catalog verdicts hold on every input up to 7 (POSIX) / 6 (Windows) tokens, {evaluated} runs"
    );
}
