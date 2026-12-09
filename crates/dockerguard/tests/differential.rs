//! dockerguard vs buildkit, replayed offline from recorded oracle labels
//! (tests/data, written by research/dockerguard/record.sh).

mod common;

use common::corpus::{self, RECORDED};
use common::generate as gen_;

fn data(name: &str) -> String {
    std::fs::read_to_string(corpus::crate_dir().join("tests/data").join(name)).unwrap()
}

fn show(d: &[u8]) -> String {
    let mut q = Vec::new();
    dockerguard::dump::esc(&mut q, d);
    String::from_utf8_lossy(&q).chars().take(400).collect()
}

#[test]
fn corpus_matches_buildkit() {
    let labels = data("corpus.oracle");
    let docs = corpus::load_corpus();
    let labels: Vec<(&str, &str)> = labels
        .lines()
        .map(|l| l.split_once('\t').unwrap())
        .collect();
    assert_eq!(
        docs.len(),
        labels.len(),
        "corpus changed: re-run research/dockerguard/record.sh"
    );
    let (mut full, mut hashed, mut bad) = (0, 0, Vec::new());
    for ((name, d), (lname, want)) in docs.iter().zip(&labels) {
        assert_eq!(name, lname, "corpus order changed");
        let got = dockerguard::dump::canonical(&dockerguard::parse(d));
        let ok = if let Some(h) = want.strip_prefix("H:") {
            hashed += 1;
            corpus::hash32(&got) == h
        } else {
            full += 1;
            got == want.as_bytes()
        };
        if !ok {
            bad.push(format!(
                "{name}\n  want {}\n  got  {}",
                &want[..want.len().min(300)],
                String::from_utf8_lossy(&got[..got.len().min(300)])
            ));
        }
    }
    let files = docs.iter().filter(|(n, _)| !n.contains(".frames#")).count();
    println!(
        "corpus: {} documents ({} files, {} buildkit test literals; {} compared in full, {} by hash), {} mismatches",
        docs.len(),
        files,
        docs.len() - files,
        full,
        hashed,
        bad.len()
    );
    assert!(bad.is_empty(), "{}", bad[..bad.len().min(5)].join("\n"));
}

#[test]
fn generated_sets_match_buildkit() {
    let seeds = corpus::seeds();
    for &(kind, count) in RECORDED {
        let labels = data(&format!("gen-{kind}.fnv"));
        let labels: Vec<&str> = labels.lines().collect();
        assert_eq!(labels.len() as u64, count);
        let mut bad = Vec::new();
        let (mut ok_docs, mut heredoc_docs) = (0, 0);
        for i in 0..count {
            let d = gen_::doc(kind, i, &seeds);
            let r = dockerguard::parse(&d);
            if let Ok(df) = &r {
                ok_docs += 1;
                if df.children.iter().any(|n| !n.heredocs.is_empty()) {
                    heredoc_docs += 1;
                }
            }
            let got = dockerguard::dump::canonical(&r);
            if corpus::hash32(&got) != labels[i as usize] {
                bad.push(format!(
                    "{kind} #{i}: {}\n  got {}",
                    show(&d),
                    String::from_utf8_lossy(&got[..got.len().min(300)])
                ));
            }
        }
        println!(
            "{kind} fuzz: {count} documents ({ok_docs} accepted, {heredoc_docs} with heredocs), {} mismatches",
            bad.len()
        );
        assert!(bad.is_empty(), "{}", bad[..bad.len().min(5)].join("\n"));
    }
}

#[test]
fn effective_user_matches_dockerfile2llb() {
    let labels = data("stages.users");
    let labels: Vec<&str> = labels.lines().collect();
    let (mut compared, mut root, mut bad) = (0, 0, Vec::new());
    for (i, want) in labels.iter().enumerate() {
        if *want == "ERR" {
            continue;
        }
        let d = gen_::doc("stages", i as u64, &[]);
        let Some(p) = corpus::predicted_user(&d) else {
            continue;
        };
        compared += 1;
        if p == "\"\"" || dockerguard::model::is_root_user_spec(p.trim_matches('"').as_bytes()) {
            root += 1;
        }
        if p != *want {
            bad.push(format!(
                "stages #{i}: {}\n  buildkit {want}, dockerguard {p}",
                show(&d)
            ));
        }
    }
    println!(
        "effective USER: {} documents built by dockerfile2llb, {compared} compared ({root} root), {} mismatches",
        labels.iter().filter(|l| **l != "ERR").count(),
        bad.len()
    );
    assert!(compared > 3000);
    assert!(bad.is_empty(), "{}", bad[..bad.len().min(5)].join("\n"));
}
