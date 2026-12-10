//! The canonical form is a bijection between message values and byte
//! strings, and the one-pass rule checker characterises it exactly.
//!
//! - random values: decode(encode(v)) == v, and encode(v) passes every rule;
//! - exhaustive short inputs and mutated encodings: the rule checker finds
//!   nothing exactly when encode(decode(x)) == x, and finds a malformation
//!   exactly when decode fails; canonicalize is idempotent.

mod common;
use common::*;
use protocanon::{Limits, Rule, Verdict, check, decode, dump, encode, scan};
use std::time::Instant;

fn env_n(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// Checks the equivalences on one input; returns whether it is canonical.
fn props(s: &protocanon::Schema, mi: usize, x: &[u8]) -> bool {
    let lim = Limits::default();
    let sc = scan(s, mi, x, lim);
    let d = decode(s, mi, x, lim);
    let fixed = matches!(&d, Ok(m) if protocanon::value::strings_valid(s, mi, m) && encode(s, mi, m) == x);
    assert_eq!(
        sc.is_canonical(),
        fixed,
        "rule checker and decode/encode disagree on {} {:02x?}: scan {:?}",
        s.messages[mi].name,
        x,
        sc
    );
    if let Some(mf) = sc.malformed {
        match &d {
            Err(e) => assert_eq!(e.rule, mf.rule, "{} {:02x?}: malformation rule differs", s.messages[mi].name, x),
            Ok(_) => panic!("{} {:02x?}: scan says malformed ({mf:?}) but decode succeeds", s.messages[mi].name, x),
        }
    } else if let Err(e) = &d {
        assert!(
            e.rule == Rule::MissingRequired && sc.has(Rule::MissingRequired),
            "{} {:02x?}: decode fails ({e:?}) but scan finds no malformation: {sc:?}",
            s.messages[mi].name,
            x
        );
    }
    let r = check(s, mi, x, lim);
    assert_eq!(r.verdict == Verdict::Canonical, fixed);
    if let Ok(c) = protocanon::canonicalize(s, mi, x, lim, true) {
        let rc = check(s, mi, &c, lim);
        assert_eq!(rc.verdict, Verdict::Canonical, "{} {:02x?}: canonicalize gave {:02x?}, not canonical", s.messages[mi].name, x, c);
        assert_eq!(protocanon::canonicalize(s, mi, &c, lim, true).unwrap(), c, "canonicalize not idempotent");
        if let Ok(m) = &d {
            if !protocanon::check::has_unknown(m) {
                assert_eq!(decode(s, mi, &c, lim).unwrap(), *m, "canonicalize changed the value of {:02x?}", x);
            }
        }
    }
    fixed
}

#[test]
fn random_values_roundtrip() {
    let s = schema();
    let roots = roots(&s);
    let n = env_n("PROTOCANON_VALUES", 1_000_000);
    let t = Instant::now();
    let mut r = Rng::new(7);
    let mut bytes = 0usize;
    for i in 0..n {
        let mi = roots[(i % roots.len() as u64) as usize];
        let v = message(&s, mi, &mut r, 3);
        let b = encode(&s, mi, &v);
        bytes += b.len();
        let back = decode(&s, mi, &b, Limits::default()).unwrap_or_else(|e| panic!("{} {:02x?}: {e:?}", s.messages[mi].name, b));
        assert_eq!(back, v, "decode(encode(v)) != v for {} {:02x?}", s.messages[mi].name, b);
        let sc = scan(&s, mi, &b, Limits::default());
        assert!(sc.is_canonical(), "encode(v) breaks a rule: {} {:02x?} {sc:?}", s.messages[mi].name, b);
        assert_eq!(dump(&s, mi, &back), dump(&s, mi, &v));
    }
    println!(
        "bijection: {n} random values, decode(encode(v)) == v and encode(v) canonical ({bytes} bytes, {:.1} s)",
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn mutated_inputs_agree() {
    let s = schema();
    let roots = roots(&s);
    let n = env_n("PROTOCANON_MUTATIONS", 1_000_000);
    let t = Instant::now();
    let mut r = Rng::new(11);
    let (mut canonical, mut invalid) = (0u64, 0u64);
    for i in 0..n {
        let mi = roots[(i % roots.len() as u64) as usize];
        let v = message(&s, mi, &mut r, 2);
        let mut b = encode(&s, mi, &v);
        for _ in 0..1 + r.below(3) {
            b = mutate(&b, &mut r);
        }
        if props(&s, mi, &b) {
            canonical += 1;
        }
        if decode(&s, mi, &b, Limits::default()).is_err() {
            invalid += 1;
        }
    }
    println!(
        "mutation: {n} mutated encodings, rule checker == decode/encode fixed point on all ({canonical} canonical, {invalid} invalid, {:.1} s)",
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn exhaustive_short_inputs() {
    let s = schema();
    let t = Instant::now();
    let mut total = 0u64;
    let mut canonical = 0u64;
    let long = env_n("PROTOCANON_EXHAUSTIVE_LEN", 3) as usize;
    for mi in roots(&s) {
        let name = s.messages[mi].name.as_str();
        let max_len = if name == "pc3.Tiny" || name == "pc3.Small" { long } else { 2 };
        let mut buf = Vec::new();
        for len in 0..=max_len {
            buf.resize(len, 0);
            let count = 1u64 << (8 * len);
            for x in 0..count {
                for (i, b) in buf.iter_mut().enumerate() {
                    *b = (x >> (8 * i)) as u8;
                }
                if props(&s, mi, &buf) {
                    canonical += 1;
                }
                total += 1;
            }
        }
    }
    println!(
        "exhaustive: all {total} byte strings up to 2 bytes (every type) and {long} bytes (pc3.Tiny, pc3.Small): rule checker == decode/encode fixed point ({canonical} canonical, {:.1} s)",
        t.elapsed().as_secs_f64()
    );
}
