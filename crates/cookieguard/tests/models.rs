//! Every parser model against the real parser it models.
//!
//! `tests/data/oracle-record.tsv` holds digests of what the real parsers
//! (research/cookieguard/oracles) returned for each header of
//! `corpus::standard()`, in blocks of 4096 headers. The models must give the
//! same digests: byte-identical results on all 87,381 headers.
mod common;
#[path = "common/corpus.rs"]
mod corpus;

use cookieguard::models::{Model, Output};

const BLOCK: usize = 4096;
const OFFSET: u64 = 0xCBF2_9CE4_8422_2325;

fn fnv(h: u64, data: &[u8]) -> u64 {
    data.iter().fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3))
}

fn digest(out: &Output) -> u64 {
    match out {
        Output::Err(e) => fnv(fnv(OFFSET, b"E"), e.as_bytes()),
        Output::Ok(pairs) => {
            let mut h = fnv(OFFSET, b"O");
            for (name, value) in pairs {
                h = fnv(h, b"P");
                h = fnv(h, &(name.len() as u32).to_le_bytes());
                h = fnv(h, name);
                match value {
                    None => h = fnv(h, b"N"),
                    Some(v) => {
                        h = fnv(h, b"V");
                        h = fnv(h, &(v.len() as u32).to_le_bytes());
                        h = fnv(h, v);
                    }
                }
            }
            h
        }
    }
}

#[test]
fn models_match_real_parsers() {
    let record = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/oracle-record.tsv")).unwrap();
    let mut expected: Vec<(Model, usize, u64)> = Vec::new();
    for line in record.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let m = Model::from_id(f[0]).unwrap_or_else(|| panic!("unknown model {}", f[0]));
        expected.push((m, f[1].parse().unwrap(), u64::from_str_radix(f[2], 16).unwrap()));
    }
    let headers = corpus::standard();
    let blocks = headers.len().div_ceil(BLOCK);
    let mut bad = Vec::new();
    for m in Model::ALL {
        let want: Vec<u64> = expected.iter().filter(|e| e.0 == m).map(|e| e.2).collect();
        assert_eq!(want.len(), blocks, "{}: record has {} blocks, corpus {}", m.id(), want.len(), blocks);
        for (b, chunk) in headers.chunks(BLOCK).enumerate() {
            let h = chunk.iter().fold(OFFSET, |h, hdr| fnv(h, &digest(&m.parse(hdr)).to_le_bytes()));
            if h != want[b] {
                bad.push(format!("{} block {b} (headers {}..{})", m.id(), b * BLOCK, b * BLOCK + chunk.len()));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "models differ from the real parsers in: {bad:?}\nsee research/cookieguard/oracles/record.py diff"
    );
    println!(
        "models: {} of {} models match the real parsers on all {} headers ({} blocks each)",
        Model::ALL.len(),
        Model::ALL.len(),
        headers.len(),
        blocks
    );
}
