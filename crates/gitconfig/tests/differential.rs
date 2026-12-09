//! Replays the recorded git verdicts (tests/data/oracle-git-2.43.tsv) and
//! requires gitconfig to predict every one of them.
//!
//! The record holds one FNV-1a digest per block of cases, computed from
//! what `git config` did (exit status, standard output, the file afterwards,
//! the line number in "bad config line N"). The cases are regenerated here
//! from their seeds, gitconfig predicts the same four things, and the
//! digests must be equal. `make verify-full` re-runs git itself.

mod common;

use common::*;

const RECORD: &str = include_str!("data/oracle-git-2.43.tsv");

#[test]
fn recorded_git_verdicts() {
    let mut expected = std::collections::BTreeMap::new();
    for line in RECORD
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let f: Vec<&str> = line.split(' ').collect();
        let (fam, block, n, digest) = (
            f[0],
            f[1].parse::<usize>().unwrap(),
            f[2].parse::<usize>().unwrap(),
            f[3],
        );
        expected.insert(
            (fam.to_string(), block),
            (n, u64::from_str_radix(digest, 16).unwrap()),
        );
    }
    let mut cases = 0;
    let mut failed = Vec::new();
    for fam in families() {
        let blocks = fam.len.div_ceil(BLOCK);
        for b in 0..blocks {
            let (n, want) = *expected
                .get(&(fam.name.to_string(), b))
                .unwrap_or_else(|| panic!("record has no block {} {b}", fam.name));
            let lo = b * BLOCK;
            let hi = (lo + BLOCK).min(fam.len);
            assert_eq!(n, hi - lo, "{} block {b} size", fam.name);
            let mut h = FNV0;
            for i in lo..hi {
                predict(&(fam.make)(i, RECORD_SEED)).digest(&mut h);
            }
            cases += hi - lo;
            if h != want {
                failed.push(format!("{} block {b} (cases {lo}..{hi})", fam.name));
            }
        }
    }
    assert_eq!(
        expected.len(),
        families()
            .iter()
            .map(|f| f.len.div_ceil(BLOCK))
            .sum::<usize>(),
        "record has extra blocks"
    );
    assert!(
        failed.is_empty(),
        "gitconfig disagrees with the recorded git verdicts in {} block(s): {:?}\n\
         run `cargo run --release -p gitconfig --example oracle -- check FAMILY` to see the cases",
        failed.len(),
        failed
    );
    println!(
        "recorded git verdicts: {cases} cases in {} families, all predicted",
        families().len()
    );
}

#[test]
fn canonical_writer_is_a_fixed_point() {
    let mut n = 0;
    for i in 0..5_000 {
        let (orig, canon) = canonical_pair(&mut Rng::new(RECORD_SEED ^ 5, i));
        let a = gitconfig::parse_with(&orig, DIALECT).unwrap();
        let b = gitconfig::parse_with(&canon, DIALECT)
            .unwrap_or_else(|e| panic!("canonical form rejected: {e} {}", esc(&canon)));
        assert_eq!(
            a.list(true),
            b.list(true),
            "list differs for {}",
            esc(&orig)
        );
        assert_eq!(
            b.to_canonical().unwrap(),
            canon,
            "not a fixed point: {}",
            esc(&canon)
        );
        // Also in the other dialect: canonical text has no unquoted tabs.
        let c = gitconfig::parse_with(&canon, gitconfig::Dialect::Git245).unwrap();
        assert_eq!(c.list(true), b.list(true));
        n += 1;
    }
    println!("canonical writer: {n} files, parse(write(x)) == x and write is a fixed point");
}
