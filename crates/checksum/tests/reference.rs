//! Oracle tests for `checksum`: a differential against Go `hash/crc32`
//! (IEEE + Castagnoli), `hash/adler32` and `hash/crc64` (ECMA), with crc32 and
//! adler32 additionally cross-checked against Python `zlib` during generation.
mod corpus;

use checksum::{adler32, crc32, crc32c, crc64_xz, Adler32, Crc32, Crc32c, Crc64Xz};

/// Decode a lowercase-hex string to bytes (corpus inputs are stored as hex).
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

/// xorshift64* — byte-identical to research/round43/checksum/gen.go and gen.py.
fn seeded_bytes(seed: u64, n: usize) -> Vec<u8> {
    let mut x = seed;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        let v = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        out.push((v >> 56) as u8);
    }
    out
}

#[test]
fn differential_explicit() {
    let mut n = 0usize;
    for &(hexinp, c32, c32c, a32, c64) in corpus::CASES {
        let data = unhex(hexinp);
        assert_eq!(crc32(&data), c32, "crc32 {hexinp}");
        assert_eq!(crc32c(&data), c32c, "crc32c {hexinp}");
        assert_eq!(adler32(&data), a32, "adler32 {hexinp}");
        assert_eq!(crc64_xz(&data), c64, "crc64xz {hexinp}");
        n += 1;
    }
    println!("oracle: {n} explicit inputs match Go hash/* (crc32 & adler32 also == Python zlib)");
}

#[test]
fn differential_seeded_large() {
    let mut n = 0usize;
    let mut maxlen = 0usize;
    for &(seed, len, c32, c32c, a32, c64) in corpus::SEEDED {
        let data = seeded_bytes(seed, len);
        assert_eq!(crc32(&data), c32, "crc32 seed={seed:#x} len={len}");
        assert_eq!(crc32c(&data), c32c, "crc32c seed={seed:#x} len={len}");
        assert_eq!(adler32(&data), a32, "adler32 seed={seed:#x} len={len}");
        assert_eq!(crc64_xz(&data), c64, "crc64xz seed={seed:#x} len={len}");
        n += 1;
        maxlen = maxlen.max(len);
    }
    println!("oracle: {n} seeded inputs match Go (up to {maxlen} bytes, across the Adler-32 NMAX=5552 boundary)");
}

#[test]
fn documented() {
    // RevEng catalogue check values (CRC over the ASCII bytes "123456789").
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(crc32c(b"123456789"), 0xe306_9283);
    assert_eq!(adler32(b"123456789"), 0x091e_01de);
    assert_eq!(crc64_xz(b"123456789"), 0x995d_c9bb_df19_39fa);
    // Empty input: Adler-32 is 1, not 0.
    assert_eq!((crc32(b""), crc32c(b""), adler32(b""), crc64_xz(b"")), (0, 0, 1, 0));
    // Incremental split anywhere equals one-shot.
    let (mut c, mut cc, mut a, mut c64) =
        (Crc32::new(), Crc32c::new(), Adler32::new(), Crc64Xz::new());
    c.update(b"12345");
    c.update(b"6789");
    cc.update(b"1234");
    cc.update(b"56789");
    a.update(b"123456789");
    c64.update(b"1");
    c64.update(b"23456789");
    assert_eq!(c.finalize(), 0xcbf4_3926);
    assert_eq!(cc.finalize(), 0xe306_9283);
    assert_eq!(a.finalize(), 0x091e_01de);
    assert_eq!(c64.finalize(), 0x995d_c9bb_df19_39fa);
    println!("documented: check values, empty=(0,0,1,0), incremental==one-shot, all four algorithms");
}
