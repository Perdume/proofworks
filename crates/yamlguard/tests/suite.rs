//! yaml-test-suite conformance (vendored at data-2022-01-17, commit 6e6c296):
//! every valid case must give exactly the expected event stream, every error
//! case must be rejected.

mod common;

use common::{J, cases, parse_json_stream, suite_dir};

#[test]
fn yaml_test_suite_events() {
    let root = suite_dir();
    let (mut valid, mut invalid) = (0, 0);
    let mut bad = Vec::new();
    for id in cases() {
        let dir = root.join(&id);
        let input = std::fs::read(dir.join("in.yaml")).unwrap();
        let got = yamlguard::parse_events_bytes(&input);
        if dir.join("error").exists() {
            invalid += 1;
            if let Ok(ev) = got {
                bad.push(format!("{id}: accepted an error case:\n{}", yamlguard::to_test_events(&ev)));
            }
        } else {
            valid += 1;
            let want = std::fs::read_to_string(dir.join("test.event")).unwrap();
            match got {
                Ok(ev) => {
                    let text = yamlguard::to_test_events(&ev);
                    if text != want {
                        bad.push(format!("{id}: events differ\n--- want\n{want}--- got\n{text}"));
                    }
                }
                Err(e) => bad.push(format!("{id}: rejected: {e}")),
            }
        }
    }
    println!("suite: yaml-test-suite data-2022-01-17: {} cases ({valid} valid, {invalid} error), {} mismatches", valid + invalid, bad.len());
    for b in &bad {
        eprintln!("{b}");
    }
    assert!(bad.is_empty(), "{} mismatches", bad.len());
    assert_eq!((valid, invalid), (308, 94));
}

/// Every case with `in.json`: the composed documents, converted under the
/// core schema, equal the expected JSON values.
#[test]
fn yaml_test_suite_json() {
    let root = suite_dir();
    let mut n = 0;
    let mut bad = Vec::new();
    for id in cases() {
        let dir = root.join(&id);
        let Ok(want) = std::fs::read_to_string(dir.join("in.json")) else { continue };
        if dir.join("error").exists() {
            continue; // a few error cases keep a stale in.json
        }
        n += 1;
        let want = parse_json_stream(&want);
        let text = String::from_utf8(std::fs::read(dir.join("in.yaml")).unwrap()).unwrap();
        match yamlguard::to_json(&text, 0, &yamlguard::Limits::default()) {
            Ok(docs) => {
                let got: Vec<J> = docs.iter().flat_map(|d| parse_json_stream(d)).collect();
                if got != want {
                    bad.push(format!("{id}: JSON differs\n  want {want:?}\n  got  {got:?}"));
                }
            }
            Err(e) => bad.push(format!("{id}: {e}")),
        }
    }
    println!("suite: yaml-test-suite in.json: {n} cases, {} mismatches", bad.len());
    for b in &bad {
        eprintln!("{b}");
    }
    assert!(bad.is_empty(), "{} mismatches", bad.len());
    assert_eq!(n, 279);
}

/// The vendored files are exactly those of suite/MANIFEST, which
/// `make oracle-drift.yamlguard` re-derives from the pinned upstream commit.
#[test]
fn vendored_suite_matches_manifest() {
    let root = suite_dir();
    let manifest = std::fs::read_to_string(root.parent().unwrap().join("MANIFEST")).unwrap();
    let mut listed = std::collections::BTreeSet::new();
    let mut bad = Vec::new();
    for l in manifest.lines().filter(|l| !l.starts_with('#')) {
        let (hash, path) = l.split_once("  ").unwrap();
        listed.insert(path.to_string());
        match std::fs::read(root.join(path)) {
            Ok(b) if common::sha256_hex(&b) == hash => {}
            Ok(_) => bad.push(format!("{path}: content differs from MANIFEST")),
            Err(e) => bad.push(format!("{path}: {e}")),
        }
    }
    fn walk(dir: &std::path::Path, base: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, base, out);
            } else {
                out.push(p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut present = Vec::new();
    walk(&root, &root, &mut present);
    for p in present {
        if p != "LICENSE" && !listed.contains(&p) {
            bad.push(format!("{p}: not in MANIFEST"));
        }
    }
    println!("suite: {} vendored files match MANIFEST, {} problems", listed.len(), bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
    assert_eq!(common::sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}
