//! Oracle tests for the `punycode` crate.
//!
//! * RFC 3492 §7.1 pure-script sample strings (authoritative, case-flag-free).
//! * Encode/decode differential against the CPython `punycode` codec
//!   (node `punycode.js` agrees on encode — see research/round38).
mod corpus;

use punycode::{decode, encode, PunyError};

fn from_cps(cps: &[u32]) -> String {
    cps.iter().map(|&c| char::from_u32(c).unwrap()).collect()
}

#[test]
fn rfc3492_vectors() {
    // (A) Arabic, (B) Chinese — no Latin letters, so independent of the
    // optional RFC 3492 case-flag feature that the IDNA variant omits.
    let v = [
        ("egbpdaj6bu4bxfgehfvwxn", "ليهمابتكلموشعربي؟"),
        ("ihqwcrb4cv8a8dqg056pqjye", "他们为什么不说中文"),
    ];
    for (puny, uni) in v {
        assert_eq!(encode(uni).unwrap(), puny, "encode {uni}");
        assert_eq!(decode(puny).unwrap(), uni, "decode {puny}");
    }
}

#[test]
fn encode_matches_oracle() {
    for (cps, puny) in corpus::ENC {
        let s = from_cps(cps);
        assert_eq!(&encode(&s).unwrap(), puny, "encode {cps:?}");
        assert_eq!(decode(puny).unwrap(), s, "decode round-trip {puny}");
    }
    println!("oracle: {}/{} CPython punycode encode cases (round-trip verified), 0 mismatch", corpus::ENC.len(), corpus::ENC.len());
}

fn is_scalar(c: u32) -> bool {
    c <= 0x10FFFF && !(0xD800..=0xDFFF).contains(&c)
}

#[test]
fn decode_matches_oracle() {
    let mut rejected = 0usize;
    let mut nonscalar = 0usize;
    for (s, expect) in corpus::DEC {
        let ours = decode(s);
        match expect {
            Some(cps) if cps.iter().all(|&c| is_scalar(c)) => {
                // both decode to the same Unicode scalar string.
                assert_eq!(ours.as_deref(), Ok(from_cps(cps).as_str()), "decode {s}");
            }
            Some(_) => {
                // CPython emitted a lone surrogate (valid in a Python str, not a
                // Unicode scalar); we reject it. Hardening difference.
                assert_eq!(ours, Err(PunyError::InvalidCodePoint), "{s}: non-scalar must be rejected");
                nonscalar += 1;
            }
            None => {
                assert!(ours.is_err(), "{s} rejected by CPython must be rejected by us");
                rejected += 1;
            }
        }
    }
    println!(
        "oracle: {}/{} CPython punycode decode cases agree ({} rejected as invalid, {} surrogate-producing inputs rejected as non-scalar), 0 mismatch",
        corpus::DEC.len(), corpus::DEC.len(), rejected, nonscalar
    );
}

#[test]
fn documented_examples() {
    assert_eq!(encode("bücher").unwrap(), "bcher-kva");
    assert_eq!(decode("bcher-kva").unwrap(), "bücher");
    assert_eq!(encode("abc").unwrap(), "abc-"); // all-ASCII keeps a delimiter
    assert_eq!(decode("abc-").unwrap(), "abc");
    assert_eq!(encode("").unwrap(), "");
    assert_eq!(decode("").unwrap(), "");
    // a non-ASCII byte in the literal part is rejected on decode.
    assert_eq!(decode("ü-"), Err(PunyError::NonBasicInBasic));
    // a bare base-36 digit stream with no insertion target overflows/truncates.
    assert!(decode("zzzzzzzzzzzzzzzzzzzzzzzz").is_err());
    println!("documented: round-trip, all-ASCII delimiter, empty, and error cases hold");
}
