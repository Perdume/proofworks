//! The six models against the recorded behaviour of the real loaders.
//!
//! `tests/data/oracle-record.tsv` holds, for every chunk of 256 generated files, a 64-bit
//! digest of each real loader's results (recorded by research/dotenv-canon/record.py from
//! python-dotenv, npm dotenv, Node.js, godotenv, compose-go and dotenvy themselves). Here the
//! same files are regenerated and every model must reproduce every digest: the models then
//! give the same variables, values and errors as the real loaders on all 91,364 files.
mod support;

use dotenv_canon::{Dialect, Loader};
use support::{CHUNK, FNV_INIT, corpus, fnv, read_record, serialize};

#[test]
fn models_reproduce_the_oracle_record() {
    let record = read_record();
    let families = corpus::families();
    let mut loader = Loader::new();
    let mut checked = 0usize;
    let mut bad: Vec<String> = Vec::new();
    let mut per_family: Vec<(String, usize)> = Vec::new();
    for fam in &families {
        let lines: Vec<_> = record.iter().filter(|r| r.family == fam.name).collect();
        let total: usize = lines.iter().map(|r| r.count).sum();
        assert_eq!(total, fam.cases.len(), "family {} has {} files, record has {}", fam.name, fam.cases.len(), total);
        for (ci, chunk) in fam.cases.chunks(CHUNK).enumerate() {
            let rec = lines[ci];
            assert_eq!((rec.first, rec.count), (ci * CHUNK, chunk.len()));
            let mut h = [FNV_INIT; 6];
            let mut buf = Vec::new();
            for text in chunk {
                for (i, d) in Dialect::ALL.iter().enumerate() {
                    buf.clear();
                    serialize(&loader.load(*d, text), &mut buf);
                    h[i] = fnv(&buf, h[i]);
                }
            }
            for (i, d) in Dialect::ALL.iter().enumerate() {
                if h[i] != rec.digests[i] {
                    bad.push(format!("{} files {}..{}: {}", fam.name, rec.first, rec.first + rec.count, d.id()));
                }
            }
            checked += chunk.len();
        }
        per_family.push((fam.name.to_string(), fam.cases.len()));
    }
    assert!(
        bad.is_empty(),
        "models differ from the recorded loaders (research/dotenv-canon/compare.py shows how):\n{}",
        bad.join("\n")
    );
    let fams: Vec<String> = per_family.iter().map(|(n, c)| format!("{n} {c}")).collect();
    println!("oracle record: {checked} files x 6 loaders reproduced exactly ({})", fams.join(", "));
}
