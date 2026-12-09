#![allow(dead_code)]
pub mod conformance;
pub mod corpus;
pub mod files;

use dotenv_canon::Loaded;

/// research/dotenv-canon/record.py `serialize()`.
pub fn serialize(l: &Loaded, out: &mut Vec<u8>) {
    out.push(if l.error.is_none() { b'O' } else { b'E' });
    for (k, v) in &l.vars {
        out.extend_from_slice(k.as_bytes());
        out.push(0);
        out.extend_from_slice(v.as_bytes());
        out.push(1);
    }
    out.push(2);
}

pub fn fnv(data: &[u8], mut h: u64) -> u64 {
    for &b in data {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h
}

pub const FNV_INIT: u64 = 0xcbf2_9ce4_8422_2325;
pub const CHUNK: usize = 256;

pub struct RecordLine {
    pub family: String,
    pub first: usize,
    pub count: usize,
    pub digests: [u64; 6],
}

pub fn read_record() -> Vec<RecordLine> {
    let text = include_str!("../data/oracle-record.tsv");
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 9, "bad record line {l:?}");
            let mut digests = [0u64; 6];
            for (i, d) in f[3..].iter().enumerate() {
                digests[i] = u64::from_str_radix(d, 16).unwrap();
            }
            RecordLine { family: f[0].to_string(), first: f[1].parse().unwrap(), count: f[2].parse().unwrap(), digests }
        })
        .collect()
}
