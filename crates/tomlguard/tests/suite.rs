//! toml-test conformance: both version lists, values compared field by field.

mod common;

use std::collections::BTreeSet;

use common::{compare, crate_dir, parse_json, read_list};
use tomlguard::{Version, parse_bytes, parse_detect};

fn run_list(version: Version, list_name: &str) -> (usize, usize, Vec<String>) {
    let dir = crate_dir().join("suite/toml-test");
    let list = read_list(&dir.join(list_name));
    let (mut valid, mut invalid) = (0, 0);
    let mut bad = Vec::new();
    for name in list.iter().filter(|n| n.ends_with(".toml")) {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let got = parse_bytes(&bytes, version);
        if name.starts_with("valid/") {
            valid += 1;
            let want = parse_json(&std::fs::read_to_string(dir.join(name.replace(".toml", ".json"))).unwrap());
            match got {
                Ok(t) => {
                    if let Err(e) = compare(&t, &want) {
                        bad.push(format!("{name}: {e}"));
                    }
                }
                Err(e) => bad.push(format!("{name}: rejected: {e}")),
            }
        } else {
            invalid += 1;
            if let Ok(t) = got {
                bad.push(format!("{name}: accepted: {}", tomlguard::json::tagged(&t)));
            }
        }
    }
    (valid, invalid, bad)
}

#[test]
fn toml_test_1_0_0() {
    let (v, i, bad) = run_list(Version::V1_0, "files-toml-1.0.0");
    println!("suite: toml-test 1.0.0: {} files ({v} valid, {i} invalid), {} mismatches", v + i, bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
    assert_eq!((v, i), (208, 509));
}

#[test]
fn toml_test_1_1_0() {
    let (v, i, bad) = run_list(Version::V1_1, "files-toml-1.1.0");
    println!("suite: toml-test 1.1.0: {} files ({v} valid, {i} invalid), {} mismatches", v + i, bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
    assert_eq!((v, i), (218, 502));
}

/// Files whose label changed between the lists, checked under the other
/// version, and the version detector on every valid file.
#[test]
fn across_versions() {
    let dir = crate_dir().join("suite/toml-test");
    let l10: BTreeSet<String> = read_list(&dir.join("files-toml-1.0.0")).into_iter().filter(|n| n.ends_with(".toml")).collect();
    let l11: BTreeSet<String> = read_list(&dir.join("files-toml-1.1.0")).into_iter().filter(|n| n.ends_with(".toml")).collect();
    let read = |n: &str| std::fs::read(dir.join(n)).unwrap();
    let mut lines = Vec::new();

    // Every valid 1.0 file needs only 1.0; the detector must not flag it.
    for n in l10.iter().filter(|n| n.starts_with("valid/")) {
        let d = parse_detect(std::str::from_utf8(&read(n)).unwrap()).unwrap();
        assert_eq!(d.min_version, Version::V1_0, "{n}: {:?}", d.features);
    }
    // Valid only in the 1.1 list: either a 1.1 construct (1.0 rejects it and
    // the detector names it) or a 1.0 test renamed for 1.1 (spec-1.1.0/*).
    let mut needs_11 = 0;
    for n in l11.iter().filter(|n| n.starts_with("valid/") && !l10.contains(*n)) {
        let b = read(n);
        let d = parse_detect(std::str::from_utf8(&b).unwrap()).unwrap();
        match parse_bytes(&b, Version::V1_0) {
            Ok(t) => {
                assert_eq!(d.min_version, Version::V1_0, "{n}");
                assert!(t.same(&d.table), "{n}");
            }
            Err(e) => {
                needs_11 += 1;
                assert_eq!(d.min_version, Version::V1_1, "{n}");
                lines.push(format!("{n}: 1.0 rejects ({:?}); needs {:?}", e.kind, d.features.iter().map(|f| f.feature).collect::<BTreeSet<_>>()));
            }
        }
    }
    // Invalid only in the 1.0 list: either valid 1.1 (the feature) or a 1.0
    // test whose 1.1 twin lives under another name.
    let mut now_valid = 0;
    for n in l10.iter().filter(|n| n.starts_with("invalid/") && !l11.contains(*n)) {
        let b = read(n);
        match parse_bytes(&b, Version::V1_1) {
            Ok(_) => {
                now_valid += 1;
                let d = parse_detect(std::str::from_utf8(&b).unwrap()).unwrap();
                assert_eq!(d.min_version, Version::V1_1, "{n}");
                lines.push(format!("{n}: valid 1.1, needs {:?}", d.features.iter().map(|f| f.feature).collect::<BTreeSet<_>>()));
            }
            Err(e) => lines.push(format!("{n}: invalid in 1.1 too ({:?})", e.kind)),
        }
    }
    // Invalid only in the 1.1 list: 1.0 ambiguities the 1.1 text settled.
    for n in l11.iter().filter(|n| n.starts_with("invalid/") && !l10.contains(*n)) {
        let r = parse_bytes(&read(n), Version::V1_0);
        lines.push(format!("{n}: 1.0 {}", if r.is_ok() { "accepts" } else { "rejects" }));
    }
    for l in &lines {
        println!("across: {l}");
    }
    println!("across: {needs_11} files valid only in 1.1, {now_valid} files invalid in 1.0 are valid 1.1");
}
