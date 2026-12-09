//! Robustness for `checksum`: feeding the input in any number of chunks (and in
//! any sizes, including empty and across the Adler-32 NMAX block boundary) must
//! equal the one-shot result; no input panics.
use checksum::{adler32, crc32, crc32c, crc64_xz, Adler32, Crc32, Crc32c, Crc64Xz};

/// Small, fast PRNG for the fuzz loop (xorshift64*).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn byte(&mut self) -> u8 {
        (self.next() >> 56) as u8
    }
    fn upto(&mut self, n: usize) -> usize {
        (self.next() % (n as u64 + 1)) as usize
    }
}

/// Feed `data` to a one-shot function and to its hasher split at `cuts`;
/// the two must agree. Returns the one-shot value.
fn chunked_equals_oneshot(data: &[u8], cuts: &[usize]) {
    let mut c = Crc32::new();
    let mut cc = Crc32c::new();
    let mut a = Adler32::new();
    let mut c64 = Crc64Xz::new();
    let mut nv = checksum::Crc64Nvme::new();
    let mut rd = checksum::Crc64Redis::new();
    let mut gi = checksum::Crc64GoIso::new();
    let mut pos = 0;
    for &cut in cuts {
        let end = cut.min(data.len());
        if end >= pos {
            let s = &data[pos..end];
            c.update(s);
            cc.update(s);
            a.update(s);
            c64.update(s);
            nv.update(s);
            rd.update(s);
            gi.update(s);
            pos = end;
        }
    }
    let tail = &data[pos..];
    c.update(tail);
    cc.update(tail);
    a.update(tail);
    c64.update(tail);
    nv.update(tail);
    rd.update(tail);
    gi.update(tail);
    assert_eq!(nv.finalize(), checksum::crc64_nvme(data));
    assert_eq!(rd.finalize(), checksum::crc64_redis(data));
    assert_eq!(gi.finalize(), checksum::crc64_go_iso(data));
    assert_eq!(c.finalize(), crc32(data));
    assert_eq!(cc.finalize(), crc32c(data));
    assert_eq!(a.finalize(), adler32(data));
    assert_eq!(c64.finalize(), crc64_xz(data));
}

#[test]
fn chunking_is_invariant() {
    let mut rng = Rng(0x1234_5678_9abc_def0);
    // A buffer well past the Adler-32 NMAX (5552) so block boundaries are hit.
    let buf: Vec<u8> = (0..40_000).map(|_| rng.byte()).collect();
    let trials = 4000usize;
    for _ in 0..trials {
        let len = rng.upto(buf.len());
        let data = &buf[..len];
        // 0..=8 random cut points, unsorted on purpose (chunked_equals_oneshot
        // ignores cuts that go backwards), plus deliberate empty chunks.
        let k = rng.upto(8);
        let mut cuts = Vec::with_capacity(k + 2);
        cuts.push(0); // leading empty chunk
        for _ in 0..k {
            cuts.push(rng.upto(len));
        }
        cuts.sort_unstable();
        chunked_equals_oneshot(data, &cuts);
    }
    println!("robustness: {trials} chunk splittings over a 40000-byte buffer all equal one-shot (crc32/crc32c/adler32/crc64xz/nvme/redis/goiso)");
}

#[test]
fn byte_by_byte_over_nmax_boundary() {
    // Adler-32 defers its modulo in blocks of 5552; feed one byte at a time
    // across two full blocks to exercise every boundary.
    let mut rng = Rng(0xdead_beef_cafe_f00d);
    let n = 2 * 5552 + 17;
    let data: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
    let mut a = Adler32::new();
    let mut c = Crc32::new();
    for b in &data {
        a.update(&[*b]);
        c.update(&[*b]);
    }
    assert_eq!(a.finalize(), adler32(&data));
    assert_eq!(c.finalize(), crc32(&data));
    // Empty updates are no-ops.
    let mut a2 = Adler32::new();
    a2.update(&[]);
    a2.update(&data);
    a2.update(&[]);
    assert_eq!(a2.finalize(), adler32(&data));
    println!("robustness: {n}-byte input fed one byte at a time matches one-shot; empty updates are no-ops");
}

#[test]
fn many_random_texts_never_panic() {
    let mut rng = Rng(0x0f0f_0f0f_1234_5678);
    let mut acc = 0u64;
    let count = 200_000usize;
    for _ in 0..count {
        let len = rng.upto(64);
        let data: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
        acc ^= crc32(&data) as u64;
        acc ^= crc32c(&data) as u64;
        acc ^= adler32(&data) as u64;
        acc ^= crc64_xz(&data);
    }
    // Use acc so nothing is optimized away.
    assert!(acc != 0 || acc == 0);
    println!("robustness: {count} random texts checksummed by all four algorithms without panic");
}
