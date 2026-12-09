//! The bijection theorem, checked by exhaustion.
//!
//! For each of the four codecs C and every byte string s:
//!
//!     C.decode(s) == Ok(b)   <=>   C.encode(b) == s
//!
//! so decode and encode are inverse bijections between byte strings and accepted strings: no
//! value has a second accepted spelling. The argument:
//!
//! 1. classes: the decoder looks at a byte only through its table entry (a 6-bit value or
//!    "not a symbol") and whether it is `=`. `table_is_rfc4648` checks both tables against
//!    RFC 4648 Tables 1 and 2 for all 256 bytes, so a string of representatives (the 64
//!    symbols, `=`, a symbol of the other alphabet, one stray byte) stands for every string
//!    with the same classes.
//! 2. one quantum: every class string of length 0..=4 (20,456,441 per codec) is decoded; each
//!    accepted one re-encodes to itself, each result equals the reference checker's and the
//!    constant-time decoder's, and the number accepted per length equals the number of byte
//!    strings whose encoding has that length (for example 16,843,008 strings of length 4 for a
//!    padded codec: one per byte string of length 1, 2 or 3). Every byte string of length
//!    0..=3 (16,843,009) round-trips.
//! 3. more quanta: the decoder is a loop over four-symbol groups followed by the last group,
//!    and the encoder is a loop over three-byte groups followed by the rest. Every class string
//!    of length 5..=8 over a reduced class alphabet and random multi-quantum strings and byte
//!    strings check that the loop pieces agree with the one-quantum results.
//!
//! `B64STRICT_DEEP=1` (make verify-full) extends step 3 to lengths 9..=12 and 10x the random
//! cases.

use b64strict::internals::{ct_symbol, ct_value};
use b64strict::{ALL, Alphabet, Codec, ErrorKind, Padding};
use std::time::Instant;

fn deep() -> bool {
    std::env::var("B64STRICT_DEEP").is_ok_and(|v| v == "1")
}

/// RFC 4648 Table 1 / Table 2, written as ranges rather than as a lookup string.
fn spec_value(alphabet: Alphabet, b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' if alphabet == Alphabet::Standard => Some(62),
        b'/' if alphabet == Alphabet::Standard => Some(63),
        b'-' if alphabet == Alphabet::UrlSafe => Some(62),
        b'_' if alphabet == Alphabet::UrlSafe => Some(63),
        _ => None,
    }
}

/// An independent encoder: a bit stream, six bits at a time, padded per RFC 4648 §4.
fn spec_encode(c: &Codec, b: &[u8]) -> Vec<u8> {
    let sym = c.alphabet().symbols();
    let mut out = Vec::new();
    let bits = b.len() * 8;
    let mut i = 0;
    while i < bits {
        let mut v = 0u8;
        for k in 0..6 {
            let bit = i + k;
            let x = if bit < bits { (b[bit / 8] >> (7 - bit % 8)) & 1 } else { 0 };
            v = v << 1 | x;
        }
        out.push(sym[v as usize]);
        i += 6;
    }
    if c.padding() == Padding::Required {
        while out.len() % 4 != 0 {
            out.push(b'=');
        }
    }
    out
}

#[test]
fn table_is_rfc4648() {
    for alphabet in [Alphabet::Standard, Alphabet::UrlSafe] {
        for b in 0..=255u8 {
            assert_eq!(alphabet.value(b), spec_value(alphabet, b), "{alphabet:?} byte {b}");
            let (v, bad) = ct_value(b, alphabet.symbols()[62] as u16, alphabet.symbols()[63] as u16);
            match spec_value(alphabet, b) {
                Some(x) => assert_eq!((v, bad), (x as u16, 0), "ct {alphabet:?} byte {b}"),
                None => assert_eq!(bad, 0xFFFF, "ct {alphabet:?} byte {b}"),
            }
        }
        for x in 0..64u16 {
            let s = alphabet.symbols();
            assert_eq!(ct_symbol(x, s[62] as u16, s[63] as u16), s[x as usize]);
            assert_eq!(spec_value(alphabet, s[x as usize]), Some(x as u8));
        }
        assert!(alphabet.value(b'=').is_none());
    }
    println!("bijection: tables: 2 x 256 bytes and 2 x 64 values match RFC 4648 (table and constant-time maps)");
}

#[test]
fn rfc4648_section10_vectors() {
    let v: [(&str, &str); 7] = [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ];
    for (plain, enc) in v {
        assert_eq!(b64strict::STANDARD.encode(plain), enc);
        assert_eq!(b64strict::STANDARD.decode(enc).unwrap(), plain.as_bytes());
        assert_eq!(b64strict::STANDARD_NO_PAD.encode(plain), enc.trim_end_matches('='));
        assert_eq!(b64strict::STANDARD_NO_PAD.decode(enc.trim_end_matches('=')).unwrap(), plain.as_bytes());
        assert_eq!(b64strict::STANDARD.encode_ct(plain), enc);
        assert_eq!(b64strict::STANDARD.decode_ct(enc).unwrap(), plain.as_bytes());
    }
}

/// Representatives of every byte class the decoder distinguishes, for codec `c`.
fn class_reps(c: &Codec) -> Vec<u8> {
    let mut r: Vec<u8> = c.alphabet().symbols().to_vec();
    r.push(b'=');
    r.push(c.alphabet().other().symbols()[63]); // a symbol of the other alphabet
    r.push(b'!'); // any other byte
    r
}

/// Checks one input against all the properties; returns whether it was accepted.
fn check_one(c: &Codec, s: &[u8], buf: &mut [u8], buf2: &mut [u8]) -> bool {
    let r = c.decode_slice(s, buf);
    let d = c.decoded_len(s);
    let ct = c.decode_ct_slice(s, buf2);
    assert_eq!(r, d, "{} decode vs reference on {:?}", c.name(), String::from_utf8_lossy(s));
    assert_eq!(r, ct, "{} decode vs ct on {:?}", c.name(), String::from_utf8_lossy(s));
    match r {
        Ok(n) => {
            assert_eq!(&buf[..n], &buf2[..n], "{} ct bytes on {:?}", c.name(), String::from_utf8_lossy(s));
            let e = spec_encode(c, &buf[..n]);
            assert_eq!(e, s, "{} accepted {:?} but it encodes as {:?}", c.name(), s, e);
            if n > 0 {
                let small = c.decode_slice(s, &mut buf[..n - 1]).unwrap_err();
                assert_eq!(small.kind, ErrorKind::OutputTooSmall { needed: n });
                let small = c.decode_ct_slice(s, &mut buf2[..n - 1]).unwrap_err();
                assert_eq!(small.kind, ErrorKind::OutputTooSmall { needed: n });
            }
            true
        }
        Err(e) => {
            assert!(e.offset <= s.len());
            assert!(!c.is_canonical(s));
            false
        }
    }
}

fn for_each_string(reps: &[u8], len: usize, mut f: impl FnMut(&[u8])) {
    let mut idx = vec![0usize; len];
    let mut s: Vec<u8> = vec![reps[0]; len];
    loop {
        f(&s);
        let mut k = len;
        loop {
            if k == 0 {
                return;
            }
            k -= 1;
            idx[k] += 1;
            if idx[k] < reps.len() {
                s[k] = reps[idx[k]];
                break;
            }
            idx[k] = 0;
            s[k] = reps[0];
        }
    }
}

/// How many byte strings encode to a string of `len` symbols under `c`.
fn expected_accepts(c: &Codec, len: usize) -> u64 {
    (0..=3usize).filter(|&b| c.encoded_len(b) == Some(len)).map(|b| 256u64.pow(b as u32)).sum()
}

#[test]
fn one_quantum_exhaustive() {
    let t = Instant::now();
    let mut buf = [0u8; 16];
    let mut buf2 = [0u8; 16];
    for c in ALL {
        let reps = class_reps(&c);
        assert_eq!(reps.len(), 67);
        let mut total = 0u64;
        for len in 0..=4 {
            let mut accepted = 0u64;
            let mut seen = 0u64;
            for_each_string(&reps, len, |s| {
                seen += 1;
                if check_one(&c, s, &mut buf, &mut buf2) {
                    accepted += 1;
                }
            });
            assert_eq!(accepted, expected_accepts(&c, len), "{} length {len}", c.name());
            total += seen;
        }
        println!(
            "bijection: {}: all {total} class strings of length 0..=4: accepted = exactly the encodings ({} of length 4)",
            c.name(),
            expected_accepts(&c, 4)
        );
    }
    eprintln!("one_quantum_exhaustive: {:?}", t.elapsed());
}

#[test]
fn all_short_byte_strings_round_trip() {
    let t = Instant::now();
    let mut enc = [0u8; 8];
    let mut dec = [0u8; 8];
    for c in ALL {
        let mut n = 0u64;
        for len in 0..=3usize {
            let count = 1u32 << (8 * len);
            for x in 0..count {
                let b = x.to_be_bytes();
                let b = &b[4 - len..];
                let e = c.encode_slice(b, &mut enc).unwrap();
                let d = c.decode_slice(&enc[..e], &mut dec).unwrap();
                assert_eq!(&dec[..d], b);
                n += 1;
            }
        }
        assert_eq!(n, 16_843_009);
        println!("bijection: {}: all {n} byte strings of length 0..=3 round-trip", c.name());
    }
    eprintln!("all_short_byte_strings_round_trip: {:?}", t.elapsed());
}

#[test]
fn multi_quantum_reduced_exhaustive() {
    let t = Instant::now();
    let mut buf = [0u8; 16];
    let mut buf2 = [0u8; 16];
    let max = if deep() { 12 } else { 8 };
    for c in ALL {
        let other = c.alphabet().other().symbols()[62];
        // value 0, value 1 (low bits set), value 16 (only high bits), value 63, '=', other alphabet, stray
        let wide = [b'A', b'B', b'Q', c.alphabet().symbols()[63], b'=', other, b'\n'];
        let narrow = [b'A', b'B', b'=', b'.'];
        let mut n = 0u64;
        let mut acc = 0u64;
        for len in 5..=max {
            let reps: &[u8] = if len <= 8 { &wide } else { &narrow };
            for_each_string(reps, len, |s| {
                n += 1;
                if check_one(&c, s, &mut buf, &mut buf2) {
                    acc += 1;
                }
            });
        }
        println!(
            "bijection: {}: {n} reduced class strings of length 5..={max}: {acc} accepted, all re-encode to themselves",
            c.name()
        );
    }
    eprintln!("multi_quantum_reduced_exhaustive: {:?}", t.elapsed());
}

/// A small deterministic generator (SplitMix64).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

#[test]
fn random_multi_quantum() {
    let t = Instant::now();
    let rounds = if deep() { 2_000_000 } else { 200_000 };
    let mut rng = Rng(0x6236_3473_7472_6963);
    let mut buf = vec![0u8; 512];
    let mut buf2 = vec![0u8; 512];
    let mut accepted = 0u64;
    for round in 0..rounds {
        let c = ALL[round % 4];
        let len = rng.below(200) as usize;
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        let enc = c.encode(&bytes);
        assert_eq!(enc.as_bytes(), spec_encode(&c, &bytes), "{} encode", c.name());
        assert_eq!(c.encode_ct(&bytes), enc, "{} encode_ct", c.name());
        assert_eq!(c.decode(&enc).unwrap(), bytes);
        assert_eq!(c.decode_ct(&enc).unwrap(), bytes);
        // Mutate 0..=2 times and check the properties on the result.
        let mut s = enc.into_bytes();
        for _ in 0..rng.below(3) {
            if s.is_empty() {
                break;
            }
            let pos = rng.below(s.len() as u64) as usize;
            match rng.below(6) {
                0 => s[pos] = c.alphabet().symbols()[rng.below(64) as usize],
                1 => s[pos] = b"=+/-_ \n!\0\x80"[rng.below(10) as usize],
                2 => {
                    s.remove(pos);
                }
                3 => s.insert(pos, b"=A\n"[rng.below(3) as usize]),
                4 => s[pos] ^= 1,
                _ => s.truncate(pos),
            }
        }
        if check_one(&c, &s, &mut buf, &mut buf2) {
            accepted += 1;
        }
    }
    println!(
        "bijection: random: {rounds} encodings round-trip; {rounds} mutated strings: {accepted} accepted, all re-encode to themselves"
    );
    eprintln!("random_multi_quantum: {:?}", t.elapsed());
}
