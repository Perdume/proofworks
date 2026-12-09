//! The byte-level parser against the step-by-step reference
//! (tests/common/reference.rs), exhaustively on short inputs and on random
//! structured values; plus invariants of serialization, strict, canonicalize
//! and repair. `MIMEGUARD_FULL=1` (make verify-full) scales everything up.

mod common;
use common::reference::{self, Quirk};
use common::values::{mutate, structured};
use common::*;
use mimeguard::{fetch, go, guard, python};

fn full() -> bool {
    std::env::var_os("MIMEGUARD_FULL").is_some()
}

fn ser_bytes(m: &reference::RefMime) -> Vec<u8> {
    reference::serialize(m).chars().map(|c| c as u32 as u8).collect()
}

/// Everything checked for one header value.
fn check_value(v: &[u8]) {
    let ours = mimeguard::parse_bytes(v);
    let reference = reference::parse_bytes(v, Quirk::None);
    assert_eq!(ours.as_ref().map(|m| m.to_bytes()), reference.as_ref().map(ser_bytes), "parse {}", esc(v));
    if let Some(m) = &ours {
        // Serialization is a fixpoint and isomorphic.
        let s = m.to_bytes();
        assert_eq!(mimeguard::parse_bytes(&s).as_ref(), Some(m), "fixpoint {}", esc(v));
        assert_eq!(m.to_string().chars().map(|c| c as u32 as u8).collect::<Vec<u8>>(), s);
    }
    let ex = fetch::extract_from_combined(v);
    let ex_ref = reference::extract(&[v]);
    assert_eq!(ex.as_ref().map(|m| m.to_bytes()), ex_ref.as_ref().map(ser_bytes), "extract {}", esc(v));
    let split_ref = reference::get_decode_split(&v.iter().map(|&c| c as char).collect::<String>());
    let split: Vec<String> = fetch::split(v).iter().map(|s| s.iter().map(|&c| c as char).collect()).collect();
    assert_eq!(split, split_ref, "split {}", esc(v));
    match guard::strict(v) {
        Ok(m) => {
            assert_eq!(Some(&m), ours.as_ref());
            assert_eq!(Some(&m), ex.as_ref(), "strict value read differently by fetch: {}", esc(v));
            let r = guard::analyze(v);
            assert!(r.is_consistent(), "strict but inconsistent: {} {:?}", esc(v), r.findings);
            let c = guard::canonicalize(v).unwrap();
            assert_eq!(guard::canonicalize(&c).unwrap(), c, "canonical fixpoint {}", esc(v));
            assert!(guard::analyze(&c).is_consistent());
        }
        Err(_) => {
            // Models must not panic on anything.
            let _ = go::parse_media_type(v);
            let _ = python::content_type(v);
        }
    }
    if let Some(rep) = guard::repair(&[v]) {
        let m = guard::strict(&rep.value).unwrap_or_else(|e| panic!("repair of {} not strict: {e}", esc(v)));
        assert!(guard::analyze(&rep.value).is_consistent());
        assert_eq!(m.essence(), ex.as_ref().unwrap().essence());
    } else {
        assert!(ex.is_none());
    }
}

#[test]
fn exhaustive_short_values() {
    let alphabet: &[u8] = &[b'a', b'/', b';', b'=', b'"', b'\\', b' ', b'\t', b',', b'*', 0xE9];
    let max_len = if full() { 7 } else { 6 };
    let mut n = 0u64;
    let mut v = Vec::with_capacity(max_len);
    let base = alphabet.len() as u64;
    for len in 0..=max_len as u32 {
        for mut code in 0..base.pow(len) {
            v.clear();
            for _ in 0..len {
                v.push(alphabet[(code % base) as usize]);
                code /= base;
            }
            check_value(&v);
            n += 1;
        }
    }
    println!(
        "fuzz: exhaustive {n} values of length <= {max_len} over {} bytes: parse, split, extract == reference; strict/canonical/repair invariants",
        alphabet.len()
    );
}

#[test]
fn random_structured_and_mutated_values() {
    let n = if full() { 3_000_000 } else { 300_000 };
    let mut r = Rng::new(0x5eed);
    let mut strict = 0;
    for i in 0..n {
        let mut v = structured(&mut r);
        if i % 2 == 1 {
            v = mutate(&mut r, &v);
        }
        if guard::strict(&v).is_ok() {
            strict += 1;
        }
        check_value(&v);
    }
    println!("fuzz: {n} random structured/mutated values ({strict} strict): parse, split, extract == reference; invariants hold");
}

#[test]
fn random_unicode_strings_parse_like_the_reference() {
    let n = if full() { 1_000_000 } else { 200_000 };
    let alphabet = ['a', 'B', '/', ';', '=', '"', '\\', ' ', '\t', '\n', '\u{b}', 'é', 'Ā', '\u{FFFD}', '😀', '\u{a0}', '\u{85}', ',', '*'];
    let mut r = Rng::new(42);
    for _ in 0..n {
        let len = r.below(14);
        let s: String = (0..len).map(|_| *r.pick(&alphabet)).collect();
        let ours = mimeguard::parse(&s).map(|m| m.to_string());
        let theirs = reference::parse(&s, Quirk::None).map(|m| reference::serialize(&m));
        assert_eq!(ours, theirs, "{s:?}");
        if let Some(b) = latin1(&s) {
            assert_eq!(mimeguard::parse_bytes(&b).map(|m| m.to_string()), mimeguard::parse(&s).map(|m| m.to_string()), "{s:?}");
        }
    }
    println!("fuzz: {n} random Unicode strings: parse(&str) == reference");
}

#[test]
fn random_header_lists_extract_like_the_reference() {
    let n = if full() { 500_000 } else { 100_000 };
    let mut r = Rng::new(7);
    for _ in 0..n {
        let k = 1 + r.below(3);
        let vals: Vec<Vec<u8>> = (0..k).map(|_| structured(&mut r)).collect();
        let refs: Vec<&[u8]> = vals.iter().map(|v| v.as_slice()).collect();
        let ours = fetch::extract_mime_type(&refs);
        let theirs = reference::extract(&refs);
        assert_eq!(ours.as_ref().map(|m| m.to_bytes()), theirs.as_ref().map(ser_bytes), "{:?}", refs.iter().map(|v| esc(v)).collect::<Vec<_>>());
        let report = guard::analyze_headers(&refs);
        if k > 1 {
            assert!(report.findings.iter().any(|f| f.kind == guard::Kind::BrowserList));
        }
        match guard::repair(&refs) {
            Some(rep) => assert!(guard::strict(&rep.value).is_ok()),
            None => assert!(ours.is_none()),
        }
    }
    println!("fuzz: {n} random lists of 1-3 Content-Type headers: extract == reference, repair strict");
}
