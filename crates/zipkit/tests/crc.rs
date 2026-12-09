//! CRC-32 equals the workspace `checksum` crate (itself checked against zlib
//! and Go) on random inputs, in any chunking.
mod common;
use common::Rng;

#[test]
fn equals_checksum_crate() {
    assert_eq!(zipkit::crc32::crc32(b"123456789"), 0xCBF4_3926);
    let mut r = Rng(11);
    for _ in 0..5000 {
        let n = r.below(3000) as usize;
        let d = r.bytes(n);
        let want = checksum::crc32(&d);
        assert_eq!(zipkit::crc32::crc32(&d), want);
        let mut h = zipkit::crc32::Crc32::new();
        let mut p = 0;
        while p < n {
            let k = (r.below(20) as usize).min(n - p);
            h.update(&d[p..p + k]);
            p += k;
        }
        assert_eq!(h.finalize(), want);
    }
    println!("crc32: 5000 random inputs equal checksum::crc32, one-shot and chunked");
}
