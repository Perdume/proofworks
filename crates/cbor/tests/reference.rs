//! Conformance against the official RFC 8949 Appendix A test vectors.
//!
//! For every vector: decode(hex) must succeed; the Core-Deterministic
//! re-encoding must equal `canon` byte-for-byte (which is the vector's own hex
//! for preferred encodings, and the canonicalized form for non-preferred
//! inputs); and, where a comparable EDN string is published, the diagnostic
//! rendering of the decoded value must match it.

#[path = "corpus.rs"]
mod corpus;

use cbor::{decode, diagnostic, encode};
use corpus::CASES;

fn from_hex(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let nib = |c: u8| match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => panic!("bad hex {s:?}"),
    };
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0;
    while i < b.len() {
        out.push((nib(b[i]) << 4) | nib(b[i + 1]));
        i += 2;
    }
    out
}

fn to_hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for byte in b {
        s.push_str(&alloc_fmt(*byte));
    }
    s
}

fn alloc_fmt(byte: u8) -> String {
    format!("{byte:02x}")
}

#[test]
fn appendix_a() {
    let mut mismatches = 0usize;
    let mut edn_checks = 0usize;
    let mut canon_rewrites = 0usize;

    for c in CASES.iter() {
        let input = from_hex(c.hex);
        let v = match decode(&input) {
            Ok(v) => v,
            Err(e) => {
                mismatches += 1;
                eprintln!("MISMATCH [{}]: decode failed: {:?}", c.hex, e);
                continue;
            }
        };

        // (1) Deterministic re-encoding must match the canonical form.
        let got = to_hex(&encode(&v));
        if got != c.canon {
            mismatches += 1;
            eprintln!("MISMATCH [{}]: re-encoded {}, want {}", c.hex, got, c.canon);
        } else if c.canon != c.hex {
            canon_rewrites += 1;
        }

        // (2) Diagnostic notation, where a comparable string is published.
        if let Some(expect) = c.edn {
            edn_checks += 1;
            let got = diagnostic(&v);
            if got != expect {
                mismatches += 1;
                eprintln!("MISMATCH [{}]: EDN {:?}, want {:?}", c.hex, got, expect);
            }
        }

        // (3) The deterministic output must itself be a fixed point.
        let canon_bytes = encode(&v);
        let v2 = decode(&canon_bytes).expect("canonical bytes must decode");
        assert_eq!(encode(&v2), canon_bytes, "[{}] encoding not idempotent", c.hex);
    }

    println!(
        "oracle: {}/{} RFC 8949 Appendix A vectors, {} mismatch ({} EDN value checks, {} non-preferred canonicalized)",
        CASES.len() - mismatches,
        CASES.len(),
        mismatches,
        edn_checks,
        canon_rewrites
    );
    assert_eq!(mismatches, 0, "{mismatches} vector mismatches");
}

#[test]
fn documented_examples() {
    use cbor::Value;

    // Shortest-float selection (§4.2.1): 1.0 is a half, 1.1 needs a double.
    assert_eq!(encode(&Value::Float(1.0)), from_hex("f93c00"));
    assert_eq!(encode(&Value::Float(1.1)), from_hex("fb3ff199999999999a"));
    assert_eq!(encode(&Value::Float(100000.0)), from_hex("fa47c35000"));
    assert_eq!(encode(&Value::Float(f64::INFINITY)), from_hex("f97c00"));

    // Deterministic map key order (§4.2.1), independent of insertion order.
    let m = Value::Map(vec![
        (Value::text("b"), Value::Unsigned(2)),
        (Value::text("a"), Value::Unsigned(1)),
    ]);
    // Sorted by key bytes: "a" (0x6161) before "b" (0x6162).
    assert_eq!(to_hex(&encode(&m)), "a2616101616202");

    // Round-trip a nested structure.
    let bytes = from_hex("8301820203820405"); // [1,[2,3],[4,5]]
    let v = decode(&bytes).unwrap();
    assert_eq!(diagnostic(&v), "[1, [2, 3], [4, 5]]");
    assert_eq!(encode(&v), bytes);

    println!("documented: shortest-float, deterministic map order, and nested round-trip hold");
}
