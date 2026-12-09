//! Shared helpers: a small deterministic PRNG and input shapes.
#![allow(dead_code, clippy::should_implement_trait)]

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

/// An input of one of several shapes (random, two-letter, runs, text, periodic, sparse).
pub fn sample(r: &mut Rng, max: usize) -> Vec<u8> {
    let sizes = [
        0usize, 1, 2, 3, 4, 257, 258, 259, 1000, 32767, 32768, 32769, 65535, 65536, 70000,
    ];
    let n = if r.below(3) == 0 {
        sizes[r.below(sizes.len() as u64) as usize].min(max)
    } else {
        r.below(max as u64 + 1) as usize
    };
    match r.below(7) {
        0 => r.bytes(n),
        1 => (0..n)
            .map(|_| if r.below(2) == 0 { b'a' } else { b'b' })
            .collect(),
        2 => vec![r.next() as u8; n],
        3 => {
            let words: [&[u8]; 9] = [
                "보고서".as_bytes(),
                "매출".as_bytes(),
                b" ",
                b"\n",
                b"the ",
                b"zip",
                b"2026",
                b"<row r=\"1\">",
                b"</c>",
            ];
            let mut v = Vec::with_capacity(n + 16);
            while v.len() < n {
                v.extend_from_slice(words[r.below(9) as usize]);
            }
            v.truncate(n);
            v
        }
        4 => {
            let k = 1 + r.below(300) as usize;
            let seed = r.bytes(k);
            (0..n).map(|i| seed[i % k]).collect()
        }
        5 => {
            let mut v = r.bytes(n);
            // long-distance repeats near the 32 KiB window edge
            if n > 40000 {
                let src = r.below(1000) as usize;
                let dst = src + 32768 - r.below(3) as usize;
                for i in 0..300.min(n - dst) {
                    v[dst + i] = v[src + i];
                }
            }
            v
        }
        _ => (0..n)
            .map(|_| if r.below(8) == 0 { r.next() as u8 } else { 0 })
            .collect(),
    }
}
