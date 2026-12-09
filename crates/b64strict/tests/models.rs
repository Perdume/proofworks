//! The models reproduce the real runtimes.
//!
//! `tests/data/oracle-record.tsv` holds a run of the real decoders (CPython 3.13.18, Go 1.24,
//! Node.js 22, OpenJDK 21, Ruby 3.3, PHP 8.3, Perl 5.38) over the 614,181-string corpus of
//! `tests/common/corpus.rs`: one FNV-1a digest per block of 4,096 result lines per decoder.
//! This test recomputes every digest from the models and requires all of them to match, so
//! each model returns the same bytes (or the same rejection) as its runtime on every string.
//! `make verify-full` re-runs the real runtimes and requires the same record.

#[path = "common/corpus.rs"]
mod corpus;

use b64strict::model::Model;

#[test]
fn models_reproduce_the_record() {
    let record = include_str!("data/oracle-record.tsv");
    let mut lines = record.lines().filter(|l| !l.starts_with('#'));
    let header: Vec<&str> = lines.next().unwrap().split('\t').collect();
    assert_eq!(header[0], "block");
    let names: Vec<&str> = header[1..].to_vec();
    let models: Vec<Model> = names.iter().map(|n| Model::from_name(n).unwrap_or_else(|| panic!("model {n}"))).collect();
    assert_eq!(models, Model::ALL.to_vec(), "record columns are the models in order");
    let rows: Vec<Vec<u64>> =
        lines.map(|l| l.split('\t').skip(1).map(|h| u64::from_str_radix(h, 16).unwrap()).collect()).collect();

    let cases = corpus::corpus();
    assert_eq!(rows.len(), cases.len().div_ceil(corpus::BLOCK));
    let mut bad = 0;
    for (k, m) in models.iter().enumerate() {
        let mut mism = 0;
        for (b, chunk) in cases.chunks(corpus::BLOCK).enumerate() {
            let mut h = corpus::FNV_INIT;
            for s in chunk {
                corpus::fnv(&mut h, corpus::result_line(&m.decode(s)).as_bytes());
                corpus::fnv(&mut h, b"\n");
            }
            if h != rows[b][k] {
                if mism < 3 {
                    eprintln!("{}: block {b} differs from the recorded runtime", m.name());
                }
                mism += 1;
            }
        }
        if mism > 0 {
            bad += 1;
        }
    }
    assert_eq!(bad, 0, "{bad} models differ from the recorded runtimes");
    println!(
        "models: {} decoders reproduce the recorded runtimes on all {} corpus strings ({} blocks, 0 mismatches)",
        models.len(),
        cases.len(),
        rows.len()
    );
}
