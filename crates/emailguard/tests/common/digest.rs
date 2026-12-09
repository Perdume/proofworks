//! The block digests of research/emailguard/oracles/record.py.
#![allow(dead_code)]
use std::collections::BTreeMap;

pub const BLOCK: usize = 4096;

pub fn fnv(data: &[u8], mut h: u64) -> u64 {
    for &b in data {
        h = (h ^ u64::from(b)).wrapping_mul(0x100000001B3);
    }
    h
}

pub const FNV0: u64 = 0xCBF29CE484222325;

/// Block digests over the case encodings (None: case left out).
pub fn blocks<'a>(cases: impl Iterator<Item = Option<&'a [u8]>>) -> Vec<(usize, u64)> {
    let mut out = Vec::new();
    let (mut h, mut n, mut i) = (FNV0, 0usize, 0usize);
    for c in cases {
        if let Some(c) = c {
            h = fnv(&fnv(c, FNV0).to_le_bytes(), h);
            n += 1;
        }
        i += 1;
        if i % BLOCK == 0 {
            out.push((n, h));
            h = FNV0;
            n = 0;
        }
    }
    if i % BLOCK != 0 {
        out.push((n, h));
    }
    out
}

/// name -> [(cases, digest)] from a record.tsv.
pub fn load(text: &str) -> BTreeMap<String, Vec<(usize, u64)>> {
    let mut out: BTreeMap<String, Vec<(usize, u64)>> = BTreeMap::new();
    for l in text.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = l.split('\t').collect();
        let v = out.entry(f[0].to_string()).or_default();
        assert_eq!(f[1].parse::<usize>().unwrap(), v.len());
        v.push((f[2].parse().unwrap(), u64::from_str_radix(f[3], 16).unwrap()));
    }
    out
}
