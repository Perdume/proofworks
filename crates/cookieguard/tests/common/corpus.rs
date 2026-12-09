//! The `Cookie` header corpus the parser models are checked on.
//!
//! The same function feeds the real parsers (`cargo run --example corpus`,
//! then research/cookieguard/oracles/run.py) and the models (tests/models.rs),
//! so the corpus itself is not checked in, only the digests of what the real
//! parsers made of it (tests/data/oracle-record.tsv).
//!
//! Headers hold no CTL other than HTAB: an HTTP server rejects the others
//! before any cookie parser sees them (RFC 9110 §5.5).
#![allow(dead_code)]

/// Bytes for the exhaustive part: every header of up to 4 of these.
pub const SMALL: &[u8] = b"a=; \"\t,$%";

/// Tokens for the random part.
pub const TOKENS: &[&[u8]] = &[
    b"a",
    b"b",
    b"ab",
    b"x1",
    b"A",
    b"0",
    b"1",
    b"12",
    b"=",
    b"==",
    b";",
    b"; ",
    b";;",
    b" ",
    b"  ",
    b"\t",
    b"\"",
    b"\\",
    b",",
    b", ",
    b"$",
    b"$Version",
    b"$Version=1",
    b"$Path",
    b"$Domain",
    b"path",
    b"Path",
    b"domain",
    b"expires",
    b"Expires",
    b"max-age",
    b"secure",
    b"HttpOnly",
    b"samesite",
    b"version",
    b"comment",
    b"%",
    b"%41",
    b"%2",
    b"%zz",
    b"%3B",
    b"%3b",
    b"%20",
    b"%00",
    b"%25",
    b"%E2%80%80",
    b"%C3%A9",
    b"%FF",
    b"+",
    b".",
    b"[",
    b"]",
    b"[x]",
    b"[]",
    b"a[",
    b"(",
    b")",
    b"{",
    b"}",
    b"/",
    b":",
    b"?",
    b"@",
    b"<",
    b">",
    b"!",
    b"#",
    b"&",
    b"'",
    b"*",
    b"^",
    b"_",
    b"`",
    b"|",
    b"~",
    b"-",
    b"__Host-",
    b"__Secure-",
    b"__host-",
    b"__HOST-",
    b"__Secure-x",
    b"\\\"",
    b"\\073",
    b"\\12",
    b"\\n",
    b"\xa0",
    b"\x85",
    b"\xe2\x80\x80",
    b"\xc2\xa0",
    b"\xe3\x80\x80",
    b"\xef\xbb\xbf",
    b"\xe9",
    b"\xff",
    b"\x80",
    b"\xc3\xa9",
    b"Mon, 01 Jan 2024 00:00:00 GMT",
    b"Thu, 01-Jan-1970 00:00:00 GMT",
    b"Wed, 09 Jun 2021 10:18:14 GMT",
    b"this",
    b"GLOBALS",
    b"__proto__",
    b"constructor",
    b"sid",
    b"SID",
    b"\"a b\"",
    b"\"a;b\"",
    b"\"\"",
    b"a b",
    b"x.y",
    b"x y",
    b"q=\"",
    b"\"=",
];

/// A small deterministic generator (xorshift64*).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Every header of up to `max` bytes over `SMALL`, then `random` headers of
/// 1 to 10 tokens, then `pairs` headers of well-formed-looking pairs with one
/// random token mixed in.
pub fn corpus(max: usize, random: usize, pairs: usize) -> Vec<Vec<u8>> {
    corpus_with(max, random, pairs, 0x6265_6973_2d32_3221)
}

/// [`corpus`] with another seed for the random parts.
pub fn corpus_with(max: usize, random: usize, pairs: usize, seed: u64) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = vec![Vec::new()];
    let mut layer: Vec<Vec<u8>> = vec![Vec::new()];
    for _ in 0..max {
        let mut next = Vec::with_capacity(layer.len() * SMALL.len());
        for h in &layer {
            for &b in SMALL {
                let mut h = h.clone();
                h.push(b);
                next.push(h);
            }
        }
        out.extend(next.iter().cloned());
        layer = next;
    }
    let mut rng = Rng::new(seed);
    for _ in 0..random {
        let n = 1 + rng.below(10);
        let mut h = Vec::new();
        for _ in 0..n {
            h.extend_from_slice(TOKENS[rng.below(TOKENS.len())]);
        }
        out.push(h);
    }
    const NAMES: &[&[u8]] =
        &[b"a", b"b", b"sid", b"__Host-sid", b"__Secure-x", b"x.y", b"a b", b"$Version", b"path", b"0"];
    const VALUES: &[&[u8]] = &[b"1", b"", b"v", b"\"q\"", b"%41", b"a=b", b"x y", b"1,2", b"\xc3\xa9"];
    for _ in 0..pairs {
        let n = 1 + rng.below(4);
        let mut h = Vec::new();
        for i in 0..n {
            if i > 0 {
                h.extend_from_slice(if rng.below(4) == 0 { b";" } else { b"; " });
            }
            h.extend_from_slice(NAMES[rng.below(NAMES.len())]);
            h.push(b'=');
            h.extend_from_slice(VALUES[rng.below(VALUES.len())]);
        }
        let at = rng.below(h.len() + 1);
        let t = TOKENS[rng.below(TOKENS.len())];
        h.splice(at..at, t.iter().copied());
        out.push(h);
    }
    out
}

/// The corpus the gate uses.
pub fn standard() -> Vec<Vec<u8>> {
    corpus(4, 60_000, 20_000)
}

/// The corpus of `make verify-full`: every header of up to 5 bytes over
/// `SMALL`, and 520,000 random headers from another seed (586,430 headers).
pub fn deep() -> Vec<Vec<u8>> {
    corpus_with(5, 400_000, 120_000, 0x7665_7269_6679_2d66)
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
