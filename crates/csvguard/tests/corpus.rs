//! The eight models against the recorded behaviour of the real readers.
//!
//! `tests/data/oracle-record.tsv` holds, for every chunk of 1,024 generated documents, a
//! 64-bit digest of each real reader's results (recorded by research/csvguard/record.py from
//! CPython, pandas, Go, the csv crate, papaparse, csv-parse, Ruby and PHP themselves). Here
//! the same documents are regenerated and every model must reproduce every digest: the
//! models then return the same rows, fields, nulls and errors as the real readers on all
//! 320,053 documents.
mod support;

use csvguard::Dialect;
use std::thread;
use support::{CHUNK, Sha256, corpus, read_record, serialize};

#[test]
fn models_reproduce_the_oracle_record() {
    let record = read_record();
    let families = corpus::families();
    let mut jobs = Vec::new();
    for fam in &families {
        let lines: Vec<_> = record.iter().filter(|r| r.family == fam.name).collect();
        let total: usize = lines.iter().map(|r| r.count).sum();
        assert_eq!(total, fam.docs.len(), "family {} has {} documents, the record {}", fam.name, fam.docs.len(), total);
        for (ci, chunk) in fam.docs.chunks(CHUNK).enumerate() {
            let rec = lines[ci];
            assert_eq!((rec.first, rec.count), (ci * CHUNK, chunk.len()));
            jobs.push((fam.name, rec, chunk));
        }
    }
    let threads = thread::available_parallelism().map_or(4, |n| n.get());
    let per = jobs.len().div_ceil(threads);
    let bad: Vec<String> = thread::scope(|s| {
        let handles: Vec<_> = jobs
            .chunks(per)
            .map(|part| {
                s.spawn(move || {
                    let mut bad = Vec::new();
                    let mut buf = Vec::new();
                    for (name, rec, chunk) in part {
                        for (i, d) in Dialect::ALL.iter().enumerate() {
                            let mut h = Sha256::new();
                            for doc in chunk.iter() {
                                buf.clear();
                                serialize(&d.read(doc), &mut buf);
                                h.update(&buf);
                            }
                            if h.hex16() != rec.digests[i] {
                                bad.push(format!(
                                    "{name} documents {}..{}: {}",
                                    rec.first,
                                    rec.first + rec.count,
                                    d.id()
                                ));
                            }
                        }
                    }
                    bad
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(
        bad.is_empty(),
        "models differ from the recorded readers (research/csvguard/compare.py shows how):\n{}",
        bad.join("\n")
    );
    let n: usize = families.iter().map(|f| f.docs.len()).sum();
    let fams: Vec<String> = families.iter().map(|f| format!("{} {}", f.name, f.docs.len())).collect();
    println!("oracle record: {n} documents x 8 readers reproduced exactly ({})", fams.join(", "));
}

#[test]
fn sha256_known_answers() {
    let h = |s: &[u8]| {
        let mut x = Sha256::new();
        x.update(s);
        x.hex16()
    };
    assert_eq!(h(b""), "e3b0c44298fc1c14");
    assert_eq!(h(b"abc"), "ba7816bf8f01cfea");
    assert_eq!(h(&[b'a'; 1000]), "41edece42d63e8d9");
}
