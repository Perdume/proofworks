//! Every model gives the same result as the real library, at the pinned
//! version, on every corpus string: the digests in tests/data/oracle-record.tsv
//! were computed from the real libraries' output (research/emailguard/oracles,
//! `make verify-full` re-runs them).
#[path = "common/corpus.rs"]
mod corpus;
#[path = "common/digest.rs"]
mod digest;

use emailguard::models::{Model, Reading};

fn encode(r: &Reading) -> Vec<u8> {
    match r {
        Reading::Accept(a) => [b"A".as_slice(), a.as_bytes()].concat(),
        Reading::Reject => b"R".to_vec(),
        Reading::Unmodeled => b"U".to_vec(),
    }
}

#[test]
fn models_match_the_real_libraries() {
    let record = digest::load(include_str!("data/oracle-record.tsv"));
    let inputs = corpus::standard();
    let mut accepted = 0usize;
    for m in Model::ALL {
        let enc: Vec<Option<Vec<u8>>> = inputs
            .iter()
            .map(|s| {
                let r = m.read(s);
                if r == Reading::Unmodeled {
                    return None;
                }
                accepted += usize::from(r.address().is_some());
                Some(encode(&r))
            })
            .collect();
        let got = digest::blocks(enc.iter().map(|e| e.as_deref()));
        let want = &record[m.id()];
        assert_eq!(got.len(), want.len(), "{}: corpus size changed; re-record (make verify-full)", m.id());
        for (b, (g, w)) in got.iter().zip(want).enumerate() {
            assert_eq!(
                g,
                w,
                "{}: block {b} ({} strings from {}) differs from the real library",
                m.id(),
                digest::BLOCK,
                b * digest::BLOCK
            );
        }
    }
    println!(
        "models: the 12 models == the real libraries on all {} corpus strings ({} accepting readings)",
        inputs.len(),
        accepted
    );
}

#[test]
fn model_ids_round_trip() {
    for m in Model::ALL {
        assert_eq!(Model::from_id(m.id()), Some(m));
    }
}
