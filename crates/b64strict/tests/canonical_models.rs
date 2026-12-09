//! Which real decoders are canonical? A decoder is canonical for a codec C if it returns
//! exactly what C's strict decoder returns on every input (same rejections, same bytes).
//!
//! Every model is compared with each b64strict codec on every string of length 0..=4 over 73
//! representative bytes (the 64 standard symbols, `-`, `_`, `=`, LF, CR, space, TAB, `!`,
//! 0x80): 28,792,867 strings, shortest first, stopping at the first difference. Exactly one
//! model has none: Ruby's `Base64.strict_decode64` is canonical for the padded standard codec,
//! which `ruby_strict_is_standard` then also checks on multi-quantum strings. Every other
//! model is shown a counterexample, printed for FINDINGS.md.

use b64strict::lint::{unpadded_home, url_home};
use b64strict::model::Model;
use b64strict::{ALL, Alphabet, Codec, Padding, STANDARD};

fn reps() -> Vec<u8> {
    let mut r = STANDARD.alphabet().symbols().to_vec();
    r.extend_from_slice(b"-_=\n\r \t!\x80");
    r
}

fn strings(reps: &[u8], len: usize, f: &mut dyn FnMut(&[u8]) -> bool) -> bool {
    let mut idx = vec![0usize; len];
    let mut s: Vec<u8> = vec![reps[0]; len];
    loop {
        if !f(&s) {
            return false;
        }
        let mut k = len;
        loop {
            if k == 0 {
                return true;
            }
            k -= 1;
            idx[k] += 1;
            if idx[k] < reps.len() {
                s[k] = reps[idx[k]];
                break;
            }
            idx[k] = 0;
            s[k] = reps[0];
        }
    }
}

/// The shortest string (length <= 4) on which `m` and `c` differ, if any.
fn counterexample(m: Model, c: Codec, reps: &[u8]) -> Option<Vec<u8>> {
    for len in 0..=4 {
        let mut found = None;
        strings(reps, len, &mut |s| {
            if m.decode(s) != c.decode(s).ok() {
                found = Some(s.to_vec());
                false
            } else {
                true
            }
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

fn show(b: &[u8]) -> String {
    b.iter().map(|&c| if (0x21..0x7f).contains(&c) { (c as char).to_string() } else { format!("\\x{c:02x}") }).collect()
}

#[test]
fn exactly_one_canonical_model() {
    let reps = reps();
    assert_eq!(reps.len(), 73);
    let mut canonical = vec![];
    for m in Model::ALL {
        let home = Codec::new(
            if url_home(m) { Alphabet::UrlSafe } else { Alphabet::Standard },
            if unpadded_home(m) { Padding::Forbidden } else { Padding::Required },
        );
        let mut is = None;
        let mut home_cx = None;
        for c in ALL {
            match counterexample(m, c, &reps) {
                None => is = Some(c),
                Some(s) if c == home => home_cx = Some(s),
                Some(_) => {}
            }
        }
        match is {
            Some(c) => {
                println!("canonical: {} == b64strict {} on all 28,792,867 strings", m.name(), c.name());
                canonical.push((m, c));
            }
            None => {
                let s = home_cx.unwrap();
                println!(
                    "canonical: {:<17} no; shortest difference from b64strict {:<15} {:>6}: {} instead of {}",
                    m.name(),
                    home.name(),
                    show(&s),
                    m.decode(&s).map_or("rejected".to_string(), |b| format!("{:?}", show(&b))),
                    home.decode(&s).map_or("rejected".to_string(), |b| format!("{:?}", show(&b)))
                );
            }
        }
    }
    assert_eq!(canonical, vec![(Model::RubyStrict, STANDARD)]);
}

#[test]
fn ruby_strict_is_standard() {
    // Multi-quantum strings over a reduced class alphabet, and random encodings with edits.
    let reduced = b"AB/=-\n!";
    let mut n = 0u64;
    for len in 5..=8 {
        strings(reduced, len, &mut |s| {
            n += 1;
            assert_eq!(Model::RubyStrict.decode(s), STANDARD.decode(s).ok(), "{:?}", show(s));
            true
        });
    }
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for _ in 0..100_000 {
        let len = (next() % 64) as usize;
        let bytes: Vec<u8> = (0..len).map(|_| next() as u8).collect();
        let mut s = STANDARD.encode(&bytes).into_bytes();
        if !s.is_empty() && next() % 2 == 0 {
            let p = (next() % s.len() as u64) as usize;
            s[p] = b"AB=+/-\n"[(next() % 7) as usize];
        }
        assert_eq!(Model::RubyStrict.decode(&s), STANDARD.decode(&s).ok(), "{:?}", show(&s));
        n += 1;
    }
    println!("canonical: ruby-strict == b64strict standard on {n} further multi-quantum strings");
}
