//! Replays the recorded `--includes` verdicts
//! (tests/data/oracle-includes-git-2.43.tsv).
//!
//! Each case is a small directory tree (a repository, config files that
//! include each other, symbolic links, a home directory) and one
//! `git config -f TOP --includes --show-origin --list [-z]`. The tree is
//! built again here, gitconfig's `include::load` with `StdEnv` runs on it,
//! and the digest of (exit status, standard output, classified error) must
//! equal git's for every block. `make verify-full` re-runs git itself.

mod common;

use common::inc::{self, inc_families};
use common::*;

const RECORD: &str = include_str!("data/oracle-includes-git-2.43.tsv");

#[test]
fn recorded_include_verdicts() {
    let mut expected = std::collections::BTreeMap::new();
    for line in RECORD
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let f: Vec<&str> = line.split(' ').collect();
        expected.insert(
            (f[0].to_string(), f[1].parse::<usize>().unwrap()),
            (
                f[2].parse::<usize>().unwrap(),
                u64::from_str_radix(f[3], 16).unwrap(),
            ),
        );
    }
    let fams = inc_families();
    let mut jobs = Vec::new();
    for (fi, fam) in fams.iter().enumerate() {
        for b in 0..fam.len.div_ceil(BLOCK) {
            jobs.push((fi, b));
        }
    }
    assert_eq!(
        expected.len(),
        jobs.len(),
        "record and corpus disagree on the number of blocks"
    );
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(Vec::new());
    let cases = std::sync::atomic::AtomicUsize::new(0);
    let base = std::env::temp_dir().join(format!("gitconfig-inc-{}", std::process::id()));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for w in 0..threads {
            let (next, failed, cases, jobs, fams, expected, base) =
                (&next, &failed, &cases, &jobs, &fams, &expected, &base);
            s.spawn(move || {
                let dir = base.join(format!("w{w}")).join(inc::ROOT_NAME);
                loop {
                    let j = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(fi, b)) = jobs.get(j) else { break };
                    let fam = &fams[fi];
                    let (n, want) = *expected
                        .get(&(fam.name.to_string(), b))
                        .unwrap_or_else(|| panic!("record has no block {} {b}", fam.name));
                    let lo = b * BLOCK;
                    let hi = (lo + BLOCK).min(fam.len);
                    assert_eq!(n, hi - lo, "{} block {b} size", fam.name);
                    let mut h = FNV0;
                    for i in lo..hi {
                        let scene = (fam.make)(i, RECORD_SEED);
                        let root = inc::materialize(&scene, &dir);
                        inc::predict_inc(&scene, &root).digest(&mut h);
                    }
                    cases.fetch_add(hi - lo, std::sync::atomic::Ordering::Relaxed);
                    if h != want {
                        failed
                            .lock()
                            .unwrap()
                            .push(format!("{} block {b} (cases {lo}..{hi})", fam.name));
                    }
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&base);
    let failed = failed.into_inner().unwrap();
    assert!(
        failed.is_empty(),
        "gitconfig disagrees with the recorded git --includes verdicts in {} block(s): {:?}\n\
         run `cargo run --release -p gitconfig --example oracle -- inc-check FAMILY` to see the cases",
        failed.len(),
        failed
    );
    println!(
        "include verdicts: {} directory trees in {} families, all predicted",
        cases.into_inner(),
        fams.len()
    );
}
