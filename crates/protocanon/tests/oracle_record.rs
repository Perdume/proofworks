//! Replays the oracle record (tests/data/oracle-record.tsv) without the
//! parsers: every verdict protocanon gives on a recorded input must be
//! consistent with what the eleven pinned parsers read.
//!
//! - canonical or non-canonical: every parser that supports the type
//!   accepted, they all read the same declared fields, and that value is the
//!   one protocanon decodes (same normalized dump hash);
//! - invalid: no parser accepted;
//! - ambiguous: always consistent (the record holds only inputs the parsers
//!   agree on, so these are protocanon being over-cautious; counted).
mod common;
use common::*;
use protocanon::{check, decode, dump::dump_declared, Limits, Verdict};
use std::collections::HashMap;

const RECORD: &str = include_str!("data/oracle-record.tsv");

#[test]
fn oracle_record_replays() {
    let t0 = std::time::Instant::now();
    let s = schema();
    let mut gens: HashMap<(u64, u64, u64), Vec<(usize, Vec<u8>)>> = HashMap::new();
    let (mut rows, mut canon, mut nonc, mut inval, mut amb) = (0, 0, 0, 0, 0);
    for line in RECORD.lines().filter(|l| !l.starts_with('#')) {
        let c: Vec<&str> = line.split('\t').collect();
        assert_eq!(c.len(), 5, "record line: {line}");
        let (src, ty, hx, code, values) = (c[0], c[1], c[2], c[3], c[4]);
        let mi = s.message_index(ty).unwrap_or_else(|| panic!("type {ty}"));
        let bytes = if src == "t" {
            from_hex(hx)
        } else {
            let p: Vec<u64> = src.split(':').skip(1).map(|x| x.parse().expect("source")).collect();
            let batch = gens.entry((p[0], p[1], p[2])).or_insert_with(|| gen_inputs(&s, p[0], p[1], p[2]));
            let (gmi, b) = &batch[p[3] as usize];
            assert_eq!(*gmi, mi, "{src}: regenerated type differs");
            b.clone()
        };
        rows += 1;
        let accept = code.chars().any(|ch| ch == 'A' || ch.is_ascii_lowercase());
        let r = check(&s, mi, &bytes, Limits::default());
        match r.verdict {
            Verdict::Canonical | Verdict::NonCanonical(_) => {
                assert!(code.chars().all(|ch| ch == 'A' || ch == '-'), "{src} {ty} {hx}: {:?} but parsers {code}", r.verdict);
                let m = decode(&s, mi, &bytes, Limits::default()).expect("decodes");
                let h = fnv64(&dump_declared(&s, mi, &m));
                assert_eq!(h, values, "{src} {ty} {hx}: protocanon reads another value than the parsers");
                if matches!(r.verdict, Verdict::Canonical) { canon += 1 } else { nonc += 1 }
            }
            Verdict::Invalid(_) => {
                assert!(!accept, "{src} {ty} {hx}: invalid but parsers {code}");
                inval += 1;
            }
            Verdict::Ambiguous(_) => amb += 1,
        }
    }
    assert!(rows > 10_000, "record too small: {rows}");
    println!(
        "oracle record: {rows} recorded inputs consistent with the 11 parsers ({canon} canonical, {nonc} non-canonical, {inval} invalid, {amb} ambiguous; {:.1} s)",
        t0.elapsed().as_secs_f64()
    );
}
