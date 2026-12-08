//! Real-archive corpus helper.
//!
//! `corpus RAW_TAR [SKELETON_OUT]`: prints one JSON line with the strict and
//! ambiguity-only verdicts and, if `SKELETON_OUT` is given and the archive is
//! accepted by the ambiguity rules, writes its skeleton: every block the
//! verifier reads (headers, extension data, end marker and what follows),
//! without member data, which the verifier never looks at. The gate replays
//! a skeleton with `tests/common::replay`, skipping data the same way.
#[path = "../tests/common/mod.rs"]
mod common;
use tarsync::{verify_with, Policy, Verifier, BLOCK};

fn verdict(r: &Result<tarsync::Canonical, tarsync::Ambiguity>) -> String {
    match r {
        Ok(c) => format!("{{\"ok\":true,\"members\":{}}}", c.members.len()),
        Err(e) => format!(
            "{{\"ok\":false,\"code\":\"{}\",\"offset\":{},\"field\":\"{}\"}}",
            e.rule.code(),
            e.offset,
            e.field.map_or("", |f| f.name())
        ),
    }
}

fn skeleton(raw: &[u8]) -> Vec<u8> {
    let mut v = Verifier::new(Policy::AMBIGUITY_ONLY);
    let mut out = Vec::new();
    let whole = raw.len() / BLOCK * BLOCK;
    while (v.offset() as usize) < whole {
        if v.data_left().is_some() {
            v.skip_data();
            continue;
        }
        let i = v.offset() as usize;
        let b: &[u8; BLOCK] = raw[i..i + BLOCK].try_into().unwrap();
        out.extend_from_slice(b);
        v.feed(b).expect("accepted archive");
    }
    out
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let raw = std::fs::read(&a[0]).unwrap();
    let strict = verify_with(&raw, Policy::STRICT);
    let amb = verify_with(&raw, Policy::AMBIGUITY_ONLY);
    println!("{{\"strict\":{},\"ambiguity\":{},\"size\":{}}}", verdict(&strict), verdict(&amb), raw.len());
    if let (Some(out), Ok(c)) = (a.get(1), &amb) {
        let sk = skeleton(&raw);
        // the replay must give the same verdicts and the same members
        let (st2, members) = common::replay(&sk, Policy::STRICT);
        assert_eq!(st2.map(|_| ()), strict.as_ref().map(|_| ()).map_err(|e| *e));
        let (_, m2) = common::replay(&sk, Policy::AMBIGUITY_ONLY);
        assert_eq!(m2, c.members);
        let _ = members;
        std::fs::write(out, sk).unwrap();
    }
}
