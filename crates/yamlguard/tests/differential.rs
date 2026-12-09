//! Differential check against three independent YAML 1.2 parsers, recorded
//! by research/yamlguard/diff/record.py on 3,000 mutants of the suite inputs:
//! the YAML reference parser (generated from the spec grammar), libfyaml
//! 0.9.6 and eemeli/yaml 2.9.1. All three pass every case of the vendored
//! suite, and so does yamlguard, so the mutants are where they can differ.
//!
//! Gate: yamlguard gives the reference parser's verdict (same events, or
//! both reject) on every mutant except the reviewed rows of
//! tests/data/divergences.tsv, and on each of those at least one of the other
//! two parsers agrees with yamlguard.

mod common;

use std::collections::BTreeMap;

use common::{J, parse_json_stream};

fn fnv64(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn verdict(input: &str) -> String {
    match yamlguard::parse_events(input) {
        Ok(ev) => format!("ok:{}", fnv64(yamlguard::to_test_events(&ev).trim_end_matches('\n'))),
        Err(_) => String::from("err"),
    }
}

fn data(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap()
}

#[test]
fn differential_against_three_parsers() {
    let rows: Vec<Vec<String>> = data("differential.tsv")
        .lines()
        .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
        .map(|l| l.split('\t').map(String::from).collect())
        .collect();
    assert_eq!(rows.len(), 3000);
    let listed: BTreeMap<String, String> = data("divergences.tsv")
        .lines()
        .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()))
        .map(|l| {
            let (id, cat) = l.split_once('\t').unwrap();
            (id.to_string(), cat.to_string())
        })
        .collect();

    let mut agree = [0usize; 3];
    let mut categories: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad = Vec::new();
    for r in &rows {
        let input = match &parse_json_stream(&r[1])[..] {
            [J::Str(s)] => s.clone(),
            _ => panic!("row {}: input is not a JSON string", r[0]),
        };
        let got = verdict(&input);
        for (k, a) in agree.iter_mut().enumerate() {
            if got == r[2 + k] {
                *a += 1;
            }
        }
        let others_agree = got == r[3] || got == r[4];
        match (got == r[2], listed.get(&r[0])) {
            (true, None) => {}
            (true, Some(c)) => bad.push(format!("row {} ({c}) now agrees with the reference parser: remove it from divergences.tsv", r[0])),
            (false, None) => bad.push(format!(
                "row {}: yamlguard {got}, reference {}, libfyaml {}, eemeli/yaml {}: {input:?}",
                r[0], r[2], r[3], r[4]
            )),
            (false, Some(c)) => {
                *categories.entry(c.clone()).or_default() += 1;
                if !others_agree {
                    bad.push(format!("row {} ({c}): no other parser agrees with yamlguard ({got}): {input:?}", r[0]));
                }
            }
        }
    }
    let n = rows.len();
    println!(
        "differential: {n} mutants; same verdict as the reference parser {}, libfyaml {}, eemeli/yaml {}; reviewed divergences from the reference {} ({}), {} problems",
        agree[0],
        agree[1],
        agree[2],
        n - agree[0],
        categories.iter().map(|(c, k)| format!("{c} {k}")).collect::<Vec<_>>().join(", "),
        bad.len()
    );
    for b in &bad {
        eprintln!("{b}");
    }
    assert!(bad.is_empty(), "{} problems", bad.len());
}
