//! Robustness: the parser never panics on random/adversarial text,
//! canonicalization is deterministic and idempotent, and number formatting
//! never panics and always yields a string that parses back to the same double.

use jcs::{canonicalize, format_number, parse};

fn xorshift(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

const ALPHABET: &[u8] = b"{}[]\":,0123456789-.eEtfnaul \\/uxAZ\t\n";

#[test]
fn parser_never_panics_and_canonicalize_is_idempotent() {
    let mut state = 0xa5a5_1234_dead_c0deu64;
    let rounds = 500_000;
    let mut ok = 0u64;
    for _ in 0..rounds {
        let len = (xorshift(&mut state) % 40) as usize;
        let mut v = alloc::vec::Vec::with_capacity(len);
        for _ in 0..len {
            v.push(ALPHABET[(xorshift(&mut state) as usize) % ALPHABET.len()]);
        }
        let text: alloc::string::String = v.iter().map(|&b| b as char).collect();

        let a = canonicalize(&text);
        let b = canonicalize(&text);
        assert_eq!(a, b, "canonicalization is deterministic");

        if let Ok(c1) = a {
            ok += 1;
            // Canonical output is valid JSON and canonicalizing it is a fixed point.
            assert!(parse(&c1).is_ok(), "canonical output must re-parse: {c1}");
            let c2 = canonicalize(&c1).expect("canonical output must canonicalize");
            assert_eq!(c1, c2, "canonicalization not idempotent: {c1}");
        }
    }
    println!("robustness: {rounds} random texts, parser no panic, deterministic, canonicalization idempotent ({ok} canonicalized)");
}

#[test]
fn number_formatting_never_panics_and_round_trips() {
    let mut state = 0x0123_4567_89ab_cdefu64;
    let rounds = 1_000_000;
    for _ in 0..rounds {
        let bits = xorshift(&mut state);
        let x = f64::from_bits(bits);
        let s = format_number(x);
        // For finite values, the emitted decimal must parse back to the same bits.
        if bits & 0x7ff0_0000_0000_0000 != 0x7ff0_0000_0000_0000 {
            let back: f64 = s.parse().expect("number string must parse");
            assert_eq!(back.to_bits(), x.to_bits(), "number {s} did not round-trip");
        } else {
            assert_eq!(s, "null");
        }
    }
    println!("robustness: {rounds} random doubles formatted, no panic, finite values round-trip exactly");
}

extern crate alloc;
