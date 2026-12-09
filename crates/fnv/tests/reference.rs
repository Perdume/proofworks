//! Oracle test for `fnv`: a differential against Go's `hash/fnv`
//! (New32/New32a/New64/New64a/New128/New128a).
mod corpus;

use fnv::*;

fn unhex(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0;
    while i < b.len() {
        let hi = (b[i] as char).to_digit(16).expect("hex") as u8;
        let lo = (b[i + 1] as char).to_digit(16).expect("hex") as u8;
        out.push((hi << 4) | lo);
        i += 2;
    }
    out
}

fn u128_hex(s: &str) -> u128 {
    u128::from_str_radix(s, 16).expect("u128 hex")
}

#[test]
fn oracle_differential() {
    for &(inp, f1_32, f1a_32, f1_64, f1a_64, f1_128, f1a_128) in corpus::CASES {
        let d = unhex(inp);
        assert_eq!(fnv1_32(&d), f1_32, "fnv1_32 of {inp}");
        assert_eq!(fnv1a_32(&d), f1a_32, "fnv1a_32 of {inp}");
        assert_eq!(fnv1_64(&d), f1_64, "fnv1_64 of {inp}");
        assert_eq!(fnv1a_64(&d), f1a_64, "fnv1a_64 of {inp}");
        assert_eq!(fnv1_128(&d), u128_hex(f1_128), "fnv1_128 of {inp}");
        assert_eq!(fnv1a_128(&d), u128_hex(f1a_128), "fnv1a_128 of {inp}");
        // 128-bit byte output matches Go's Sum(nil) (big-endian).
        let mut h = Fnv128::new();
        h.write(&d);
        let exp: [u8; 16] = unhex(f1_128).try_into().unwrap();
        assert_eq!(h.finish_bytes(), exp, "f1_128 bytes of {inp}");
    }
    println!(
        "oracle: {}/{} inputs hash identically to Go hash/fnv across all 6 variants, 0 mismatch",
        corpus::CASES.len(),
        corpus::CASES.len()
    );
}

#[test]
fn documented() {
    // Empty input is the offset basis.
    assert_eq!(fnv1_32(b""), OFFSET32);
    assert_eq!(fnv1a_64(b""), OFFSET64);
    assert_eq!(fnv1_128(b""), OFFSET128);

    // Canonical FNV test vectors.
    assert_eq!(fnv1a_32(b"a"), 0xe40c292c);
    assert_eq!(fnv1_64(b"foobar"), 0x340d8765a4dda9c2);
    assert_eq!(fnv1a_64(b"foobar"), 0x85944171f73967e8);

    // FNV-1 and FNV-1a differ once any byte is present.
    assert_ne!(fnv1_32(b"a"), fnv1a_32(b"a"));

    // Incremental streaming equals one-shot.
    let mut h = Fnv64a::new();
    h.write(b"foo");
    h.write(b"bar");
    assert_eq!(h.finish(), fnv1a_64(b"foobar"));

    // Works as a std HashMap hasher (exercise the trait path explicitly).
    use core::hash::{BuildHasher, Hasher};
    let mut hh = FnvBuildHasher.build_hasher();
    Hasher::write(&mut hh, b"key");
    assert_eq!(Hasher::finish(&hh), fnv1a_64(b"key"));

    println!("documented: offset bases, known vectors, FNV-1 != FNV-1a, streaming == one-shot, Hasher impl");
}
