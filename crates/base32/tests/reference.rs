//! Oracle tests for the `base32` crate.
//!
//! * RFC 4648 §10 test vectors (authoritative).
//! * Encode differential against CPython `base64` (Go `encoding/base32` agrees).
//! * Strict-decode differential: this crate accepts exactly the canonical set,
//!   rejecting every non-canonical string that CPython/Go accept (malleability).
//! * An exhaustive proof, at the partial-block quantum, that decoding is a
//!   bijection and that non-zero trailing bits are always rejected.
mod corpus;

use base32::{decode, decode_hex, encode, encode_hex, DecodeError};

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn rfc4648_vectors() {
    let v = [
        (&b""[..], "", ""),
        (&b"f"[..], "MY======", "CO======"),
        (&b"fo"[..], "MZXQ====", "CPNG===="),
        (&b"foo"[..], "MZXW6===", "CPNMU==="),
        (&b"foob"[..], "MZXW6YQ=", "CPNMUOG="),
        (&b"fooba"[..], "MZXW6YTB", "CPNMUOJ1"),
        (&b"foobar"[..], "MZXW6YTBOI======", "CPNMUOJ1E8======"),
    ];
    for (raw, b32, hex) in v {
        assert_eq!(encode(raw), b32, "base32 encode {raw:?}");
        assert_eq!(encode_hex(raw), hex, "base32hex encode {raw:?}");
        assert_eq!(decode(b32).unwrap(), raw, "base32 decode {b32}");
        assert_eq!(decode_hex(hex).unwrap(), raw, "base32hex decode {hex}");
    }
}

#[test]
fn encode_matches_oracle() {
    for (hx, b32, hex) in corpus::ENC {
        let raw = unhex(hx);
        assert_eq!(&encode(&raw), b32, "base32 encode {hx}");
        assert_eq!(&encode_hex(&raw), hex, "base32hex encode {hx}");
    }
    println!("oracle: {}/{} CPython base64 encode cases (base32 + base32hex), 0 mismatch", corpus::ENC.len(), corpus::ENC.len());
}

fn check_decode<F, G>(name: &str, cases: &[(&str, Option<&str>)], dec: F, enc: G) -> (usize, usize)
where
    F: Fn(&str) -> Result<Vec<u8>, DecodeError>,
    G: Fn(&[u8]) -> String,
{
    let mut canonical = 0usize;
    let mut malleable = 0usize;
    for (s, cpy) in cases {
        let ours = dec(s);
        match cpy {
            Some(hx) => {
                let bytes = unhex(hx);
                if enc(&bytes) == *s {
                    // canonical: both accept, same bytes.
                    assert_eq!(ours.as_deref(), Ok(&bytes[..]), "{name}: canonical {s} must decode");
                    canonical += 1;
                } else {
                    // CPython accepts a non-canonical alias; we must reject it.
                    assert!(ours.is_err(), "{name}: non-canonical {s} must be rejected (CPython gave {hx})");
                    malleable += 1;
                }
            }
            None => {
                // CPython rejected; we are at least as strict, so we reject too.
                assert!(ours.is_err(), "{name}: {s} rejected by CPython must be rejected by us");
            }
        }
    }
    (canonical, malleable)
}

#[test]
fn strict_decode_matches_oracle_and_rejects_malleable() {
    let (c1, m1) = check_decode("base32", corpus::DEC_STD, decode, encode);
    let (c2, m2) = check_decode("base32hex", corpus::DEC_HEX, decode_hex, encode_hex);
    println!(
        "oracle: {}/{} CPython base32 decode cases agree on the canonical set ({} canonical round-trips, {} non-canonical rejected), 0 mismatch",
        corpus::DEC_STD.len(), corpus::DEC_STD.len(), c1, m1
    );
    println!(
        "oracle: {}/{} CPython base32hex decode cases agree ({} canonical, {} non-canonical rejected), 0 mismatch",
        corpus::DEC_HEX.len(), corpus::DEC_HEX.len(), c2, m2
    );
}

/// Exhaustively verify, at the partial-block boundary, that (a) decoding is a
/// bijection onto the canonical set and (b) every non-zero-trailing-bits final
/// character is rejected. The leading full characters are swept over all byte
/// values up to 3-byte tails; the final character is swept over all 32 symbols.
#[test]
fn exhaustive_tail_bijection_and_trailing_bit_rejection() {
    use std::collections::HashSet;
    // (a) byte -> encode -> decode round-trips, and encodings are distinct.
    for nbytes in 0usize..=3 {
        let mut seen = HashSet::new();
        let total = 1u64 << (8 * nbytes);
        for v in 0..total {
            let raw: Vec<u8> = (0..nbytes).map(|i| ((v >> (8 * (nbytes - 1 - i))) & 0xff) as u8).collect();
            let s = encode(&raw);
            assert!(seen.insert(s.clone()), "encode collision at {raw:?}");
            assert_eq!(decode(&s).unwrap(), raw, "round-trip {s}");
            assert_eq!(decode_hex(&encode_hex(&raw)).unwrap(), raw, "hex round-trip {raw:?}");
        }
        assert_eq!(seen.len() as u64, total, "{nbytes}-byte tail bijection");
    }
    // (b) for each partial tail, sweep the LAST data char over all 32 symbols;
    // exactly those whose spare low bits are zero decode, the rest are rejected.
    let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    // (dchars, pad, trailing_bits)
    for &(dchars, pad, trailing) in &[(2usize, 6usize, 2u32), (4, 4, 4), (5, 3, 1), (7, 1, 3)] {
        let mut accepted = 0;
        for last in 0..32u8 {
            let mut s = String::new();
            for _ in 0..dchars - 1 {
                s.push('A'); // 'A' = index 0, contributes only zero bits
            }
            s.push(alpha[last as usize] as char);
            for _ in 0..pad {
                s.push('=');
            }
            let spare = last & ((1 << trailing) - 1);
            match decode(&s) {
                Ok(_) => {
                    assert_eq!(spare, 0, "{s} accepted but has non-zero trailing bits");
                    accepted += 1;
                }
                Err(e) => {
                    assert_ne!(spare, 0, "{s} rejected but is canonical");
                    assert_eq!(e, DecodeError::NonZeroTrailingBits, "{s} wrong error {e:?}");
                }
            }
        }
        assert_eq!(accepted, 32 >> trailing, "canonical count for dchars={dchars}");
    }
    println!("oracle: exhaustive tail bijection (0..=3 bytes) + trailing-bit rejection over all 32 final symbols, holds");
}

#[test]
fn documented_examples() {
    // malleability: canonical vs the alias CPython and Go both accept.
    assert_eq!(decode("MY======").unwrap(), b"f");
    assert_eq!(decode("MZ======"), Err(DecodeError::NonZeroTrailingBits));
    // misplaced and bad padding.
    assert_eq!(decode("M======="), Err(DecodeError::BadPadding));
    assert_eq!(decode("=======A"), Err(DecodeError::MisplacedPadding));
    assert_eq!(decode("MYMY"), Err(DecodeError::BadLength));
    assert_eq!(decode("my======"), Err(DecodeError::BadChar)); // lowercase
    assert_eq!(decode("MZXW6YQ=").unwrap(), b"foob");
    println!("documented: canonical form, trailing-bit rejection, padding and alphabet rules hold");
}
