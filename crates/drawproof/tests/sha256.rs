//! SHA-256: the FIPS 180-2 examples and NIST CAVP short messages, then 100,000 random inputs
//! against Python hashlib (tests/data/sha256-100k.txt, research/drawproof/oracle.py).
mod common;
use common::*;
use drawproof::{Sha256, hex, sha256};

#[test]
fn nist_vectors() {
    let million_a = vec![b'a'; 1_000_000];
    let cases: [(&[u8], &str); 9] = [
        (b"", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        (b"abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
        (
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
        (
            b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
            "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1",
        ),
        (&million_a, "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"),
        (&[0xd3], "28969cdfa74a12c82f3bad960b0b000aca2ac329deea5c2328ebc6f2ba9802c1"),
        (&[0x11, 0xaf], "5ca7133fa735326081558ac312c620eeca9970d1e70a4b95533d956f072d1f98"),
        (&[0xbd], "68325720aabd7c82f30f554b313d0570c95accbb7dc4b5aae11204c08ffe732b"),
        (&[0xc9, 0x8c, 0x8e, 0x55], "7abc22c0ae5af26ce93dbb94433a0e0b2e119d014f8e7f65bd56c61ccccd9504"),
    ];
    for (m, want) in cases {
        assert_eq!(hex(&sha256(m)), want, "{} bytes", m.len());
        // Same digest whatever the update sizes.
        for step in [1, 7, 63, 64, 65] {
            let mut h = Sha256::new();
            for c in m.chunks(step) {
                h.update(c);
            }
            assert_eq!(hex(&h.finish()), want, "{} bytes in steps of {step}", m.len());
        }
    }
    // The padding boundaries.
    for (n, want) in [
        (55, "02779466cdec163811d078815c633f21901413081449002f24aa3e80f0b88ef7"),
        (56, "d4817aa5497628e7c77e6b606107042bbba3130888c5f47a375e6179be789fbb"),
        (64, "f5a5fd42d16a20302798ef6ed309979b43003d2320d9f0e8ea9831a92759fb4b"),
        (1000, "541b3e9daa09b20bf85fa273e5cbd3e80185aa4ec298e765db87742b70138a53"),
    ] {
        assert_eq!(hex(&sha256(&vec![0u8; n])), want, "{n} zero bytes");
    }
    println!("sha256: 13 NIST/FIPS vectors, every update split");
}

#[test]
fn hashlib_100k() {
    let want = corpus("tests/data/sha256-100k.txt", "sha256");
    let got = blocks(sha_inputs(100_000, 1).map(|m| sha256(&m).to_vec()), 1000);
    assert_eq!(want.len(), got.len());
    for (b, (w, g)) in want.iter().zip(&got).enumerate() {
        assert_eq!(hex(w), hex(g), "block {b} of 1000 inputs differs from hashlib");
    }
    println!("sha256: 100,000 random inputs (0..1100 bytes) equal to Python hashlib");
}

/// `make verify-full`: per-input comparison with a fresh hashlib run (DRAWPROOF_SHA_FRESH =
/// a file from `oracle.py sha256 --cases N --seed S --per-case`).
#[test]
fn hashlib_fresh() {
    let Ok(path) = std::env::var("DRAWPROOF_SHA_FRESH") else { return };
    let text = std::fs::read_to_string(&path).unwrap();
    let head = text.lines().next().unwrap();
    let cases: usize = head.split(", ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let seed: u64 = head.split("seed ").nth(1).unwrap().split(',').next().unwrap().parse().unwrap();
    let mut n = 0;
    for (line, m) in text.lines().skip(1).zip(sha_inputs(cases, seed)) {
        let (i, d) = line.split_once(' ').unwrap();
        assert_eq!(hex(&sha256(&m)), d, "input {i} ({} bytes)", m.len());
        n += 1;
    }
    assert_eq!(n, cases);
    println!("sha256: {n} fresh inputs (seed {seed}) equal to Python hashlib, one by one");
}
