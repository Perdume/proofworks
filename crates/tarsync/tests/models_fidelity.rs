//! Model fidelity gate: every reader model must reproduce the recorded
//! verdict of its real reader on every archive of the soundness record.
//!
//! `tests/data/oracle-record.tsv` holds, for each of 30,935 generated
//! archives (bounded-exhaustive `x` and random `r`, including byte-mutated
//! ones), the member-list digest each of the six reader builds produced, or
//! that it failed. This test regenerates each archive, runs the six models
//! of `tests/models/` and requires the same digest (or the same failure) for
//! every reader on every archive: 185,610 verdicts.
//!
//! `TARSYNC_FIDELITY_DUMP=dir` writes the archives a model gets wrong to
//! `dir/<letter>/` for inspection with the real readers.
mod common;
mod models;

use std::collections::BTreeMap;

#[test]
fn every_model_reproduces_every_recorded_reader_verdict() {
    let rec = include_str!("data/oracle-record.tsv");
    let dump = std::env::var("TARSYNC_FIDELITY_DUMP").ok();
    let (mut set, mut index) = (String::new(), 0u64);
    let mut total = 0u64;
    let mut wrong: BTreeMap<char, Vec<String>> = BTreeMap::new();
    let mut checked: BTreeMap<char, u64> = BTreeMap::new();
    for line in rec.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix('@') {
            let mut f = h.split(' ');
            set = f.next().unwrap().to_string();
            index = f.next().unwrap().parse().unwrap();
            continue;
        }
        let i = index;
        index += 1;
        total += 1;
        let (aid, groups) = line.split_once('\t').unwrap();
        let a = common::generate(&set, i);
        assert_eq!(common::archive_id(&a), aid, "generator drift at {set}{i}");
        let mut want: BTreeMap<char, Option<&str>> = BTreeMap::new();
        for g in groups.split(' ') {
            let (d, who) = g.split_once('=').unwrap();
            for c in who.chars() {
                want.insert(c, if d == "E" { None } else { Some(d) });
            }
        }
        for (letter, _) in models::READERS {
            let Some(&w) = want.get(&letter) else { continue };
            *checked.entry(letter).or_default() += 1;
            let l = models::run(letter, &a);
            let got = models::digest(&l);
            if got.as_deref() != w {
                let v = wrong.entry(letter).or_default();
                v.push(format!(
                    "{set}{i}: model {} ({}), reader {}  [{groups}]",
                    got.as_deref().unwrap_or("E"),
                    l.err.as_deref().unwrap_or("ok"),
                    w.unwrap_or("E")
                ));
                if let Some(d) = &dump {
                    let dir = format!("{d}/{letter}");
                    std::fs::create_dir_all(&dir).unwrap();
                    std::fs::write(format!("{dir}/{set}{i}.tar"), &a).unwrap();
                }
            }
        }
    }
    let mut report = String::new();
    for (letter, name) in models::READERS {
        let n = checked.get(&letter).copied().unwrap_or(0);
        let w = wrong.get(&letter).map_or(0, Vec::len);
        report.push_str(&format!("  {letter} {name:<16} {:>6} of {n} verdicts reproduced\n", n - w as u64));
    }
    let all: u64 = checked.values().sum();
    let right = all - wrong.values().map(|v| v.len() as u64).sum::<u64>();
    eprintln!("model fidelity: {total} archives, {right} of {all} recorded reader verdicts reproduced by the six models\n{report}");
    for (letter, v) in &wrong {
        eprintln!("--- {letter}: {} wrong", v.len());
        for s in v.iter().take(12) {
            eprintln!("  {s}");
        }
    }
    let n_wrong: usize = wrong.values().map(Vec::len).sum();
    assert_eq!(n_wrong, 0, "{n_wrong} recorded reader verdicts not reproduced by the models");
}

/// `TARSYNC_MODEL_SHOW=file.tar[,file2.tar] cargo test --test models_fidelity show`
/// prints each model's listing of the given archives, for debugging.
#[test]
fn show() {
    let Ok(paths) = std::env::var("TARSYNC_MODEL_SHOW") else { return };
    for p in paths.split(',') {
        let a = std::fs::read(p).unwrap();
        eprintln!("== {p} ({} bytes)", a.len());
        for (letter, name) in models::READERS {
            let l = models::run(letter, &a);
            eprintln!("  {letter} {name}: {:?}", l.err);
            for r in &l.m {
                eprintln!(
                    "    {} {:?} -> {:?} mode={:o} uid={} gid={} dev={} data={}B {:?}",
                    r.kind,
                    String::from_utf8_lossy(&r.name),
                    String::from_utf8_lossy(&r.link),
                    r.mode,
                    r.uid,
                    r.gid,
                    r.dev,
                    r.data.len(),
                    String::from_utf8_lossy(&r.data[..r.data.len().min(24)])
                );
            }
        }
    }
}
