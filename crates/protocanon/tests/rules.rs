//! Every rule, on a minimal input that breaks it (and nothing earlier),
//! plus robustness: no panic on random bytes or broken descriptor sets.
mod common;
use common::*;
use protocanon::{canonicalize, check, decode, parse_descriptor_set, Limits, Rule, Verdict};

/// (verdict, first rule, type, hex). Shared by the CLI conformance test.
const CASES: &[(&str, &str, &str, &str)] = &[
    ("canonical", "-", "pc3.Small", ""),
    ("canonical", "-", "pc3.Small", "0801"),
    ("canonical", "-", "pc3.Small", "4a0408011001"),
    ("non-canonical", "field-order", "pc3.Small", "10010801"),
    ("non-canonical", "duplicate-field", "pc3.Small", "08010802"),
    ("non-canonical", "oneof-multiple", "pc3.Small", "3801420100"),
    ("non-canonical", "unknown-field", "pc3.Small", "5801"),
    ("non-canonical", "default-value", "pc3.Small", "0800"),
    ("non-canonical", "overlong-varint", "pc3.Small", "088100"),
    ("non-canonical", "overlong-length", "pc3.Small", "22810061"),
    ("non-canonical", "varint-range", "pc3.Small", "1002"),
    ("non-canonical", "packing", "pc3.Small", "2802"),
    ("non-canonical", "empty-packed", "pc3.Small", "2a00"),
    ("non-canonical", "map-entry", "pc3.Small", "4a0410010801"),
    ("non-canonical", "map-key-order", "pc3.Small", "4a04080210014a0408011001"),
    ("ambiguous", "oneof-reentry", "pc3.All", "aa0300b20300aa0300"),
    ("ambiguous", "overlong-tag", "pc3.Small", "880001"),
    ("ambiguous", "wire-type", "pc3.Small", "0d01000000"),
    ("ambiguous", "closed-enum-unknown", "pc2.All2", "5803"),
    ("ambiguous", "unverified-utf8", "pc2.All2", "4a01ff"),
    ("ambiguous", "map-entry-extra", "pc3.Small", "4a06080110011801"),
    ("ambiguous", "map-duplicate-key", "pc3.Small", "4a04080110014a0408011000"),
    ("ambiguous", "tag-too-long", "pc3.Small", "8880808080000001"),
    ("ambiguous", "length-too-long", "pc3.Small", "2281808080800061"),
    ("ambiguous", "varint-overflow", "pc3.Small", "08ffffffffffffffffff7f"),
    ("ambiguous", "merged-map", "pc3.Small", "32064a040801100132064a0408021001"),
    ("ambiguous", "overrun", "pc3.Small", "3202088101"),
    ("ambiguous", "tag-overflow", "pc3.Small", "808080801001"),
    ("ambiguous", "unexpected-end-group", "pc3.Small", "0c"),
    ("ambiguous", "unterminated-group", "pc3.Small", "5b"),
    ("ambiguous", "length-overflow", "pc3.Small", "228080808008"),
    ("ambiguous", "packed-partial", "pc3.All", "9a0203010000"),
    ("ambiguous", "missing-required", "pc2.Req", ""),
    ("ambiguous", "varint-too-long", "pc3.Small", "08ffffffffffffffffffff01"),
    ("ambiguous", "nested-bad-tag", "pc3.Small", "4a0106"),
    ("invalid", "truncated", "pc3.Small", "08"),
    ("invalid", "field-zero", "pc3.Small", "0001"),
    ("invalid", "bad-wire-type", "pc3.Small", "0e"),
    ("invalid", "group-mismatch", "pc3.Small", "5b64"),
    ("invalid", "invalid-utf8", "pc3.Small", "2201ff"),
];

fn verdict_name(v: &Verdict) -> (&'static str, &'static str) {
    match v {
        Verdict::Canonical => ("canonical", "-"),
        Verdict::NonCanonical(f) => ("non-canonical", f.rule.code()),
        Verdict::Ambiguous(f) => ("ambiguous", f.rule.code()),
        Verdict::Invalid(f) => ("invalid", f.rule.code()),
    }
}

/// A message nested `n` deep through field 6 of pc3.Small.
fn nested(n: usize) -> Vec<u8> {
    let mut b = Vec::new();
    for _ in 0..n {
        let mut outer = vec![0x32];
        let mut len = b.len();
        while len >= 0x80 {
            outer.push((len as u8) | 0x80);
            len >>= 7;
        }
        outer.push(len as u8);
        outer.extend_from_slice(&b);
        b = outer;
    }
    b
}

#[test]
fn every_rule_has_a_minimal_example() {
    let s = schema();
    let mut seen = std::collections::BTreeSet::new();
    let mut check_one = |want: (&str, &str), ty: &str, bytes: &[u8]| {
        let mi = s.message_index(ty).expect("type");
        let got = verdict_name(&check(&s, mi, bytes, Limits::default()).verdict);
        assert_eq!(got, want, "{ty} {bytes:02x?}");
        seen.insert(got.1);
    };
    for &(v, r, ty, hx) in CASES {
        check_one((v, r), ty, &from_hex(hx));
    }
    let lim = Limits::default().max_depth as usize;
    check_one(("canonical", "-"), "pc3.Small", &nested(lim));
    check_one(("ambiguous", "too-deep"), "pc3.Small", &nested(lim + 1));
    for rule in Rule::ALL {
        assert!(seen.contains(rule.code()), "no example for rule {}", rule.code());
    }
    println!("rules: all {} rules have a minimal example with the expected verdict", Rule::ALL.len());
}

#[test]
fn robustness_random_bytes() {
    let t0 = std::time::Instant::now();
    let s = schema();
    let roots = roots(&s);
    let mut r = Rng::new(0xC0FFEE);
    let n = 1_000_000;
    let mut canon = 0;
    for i in 0..n {
        let mi = roots[i % roots.len()];
        let len = r.below(48) as usize;
        let b: Vec<u8> = (0..len).map(|_| r.next() as u8).collect();
        let rep = check(&s, mi, &b, Limits::default());
        if matches!(rep.verdict, Verdict::Canonical) {
            canon += 1;
        }
        if let Ok(c) = canonicalize(&s, mi, &b, Limits::default(), true) {
            assert!(matches!(check(&s, mi, &c, Limits::default()).verdict, Verdict::Canonical), "{b:02x?}");
            assert_eq!(canonicalize(&s, mi, &c, Limits::default(), true).as_ref(), Ok(&c), "not idempotent: {b:02x?}");
            let (a, z) = (decode(&s, mi, &b, Limits::default()), decode(&s, mi, &c, Limits::default()));
            assert!(a.is_ok() && z.is_ok());
        }
    }
    println!("robustness: {n} random byte strings, no panic, canonicalize idempotent ({canon} canonical, {:.1} s)", t0.elapsed().as_secs_f64());
}

#[test]
fn descriptor_sets() {
    let t0 = std::time::Instant::now();
    let desc = include_bytes!("data/descriptor.pb");
    let ds = parse_descriptor_set(desc).expect("descriptor.proto");
    let fds = ds.message_index("google.protobuf.FileDescriptorSet").expect("FileDescriptorSet");
    // protoc's own output is canonical, for both sets.
    for set in [&desc[..], TORTURE] {
        assert!(matches!(check(&ds, fds, set, Limits::default()).verdict, Verdict::Canonical));
    }
    // Broken descriptor sets: an error or a schema, never a panic.
    let mut r = Rng::new(7);
    let n = 200_000;
    let mut ok = 0;
    for _ in 0..n {
        let mut b = TORTURE.to_vec();
        for _ in 0..1 + r.below(4) {
            match r.below(3) {
                0 => { let i = r.below(b.len() as u64) as usize; b[i] = r.next() as u8; }
                1 => { let i = r.below(b.len() as u64) as usize; b.truncate(i); }
                _ => { let i = r.below(b.len() as u64 + 1) as usize; b.insert(i, r.next() as u8); }
            }
            if b.is_empty() { break; }
        }
        if let Ok(s) = parse_descriptor_set(&b) {
            ok += 1;
            if let Some(mi) = s.message_index("pc3.Small") {
                let _ = check(&s, mi, &[0x08, 0x01, 0x4a, 0x04, 0x08, 0x01, 0x10, 0x01], Limits::default());
            }
        }
    }
    println!("descriptor: descriptor.proto and torture sets parse and are canonical FileDescriptorSets; {n} broken sets, no panic ({ok} still parse, {:.1} s)", t0.elapsed().as_secs_f64());
}
