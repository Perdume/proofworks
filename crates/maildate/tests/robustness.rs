//! Robustness for `maildate`: no input panics, and every accepted date
//! round-trips through `format` exactly.
use maildate::{format, parse, parse_tz};

/// xorshift64* PRNG.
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
    fn upto(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn random_texts_never_panic() {
    let mut rng = Rng(0xA1B2_C3D4_E5F6_0718);
    // A vocabulary skewed toward date-like tokens so the parser's deep paths
    // (swaps, dash-split, merged time+tz, zone table) are all exercised.
    let vocab: &[&str] = &[
        "Mon,", "Tue", "Sunday,", "Xyz,", "Jan", "feb", "DECEMBER", "May", "01", "2", "31",
        "32", "0", "1970", "06", "99", "68", "69", "2006", "9999", "10000", "15:04:05", "0:0",
        "23:59:60", "24:00:00", "00.00.00", "+0000", "-0000", "+0530", "-0700", "+9999", "GMT",
        "EST", "pdt", "Z", "FOO", "(comment)", "-", "06-Nov-94", ",", ":", "", "15:04:05-0700",
    ];
    let count = 500_000usize;
    let mut accepted = 0usize;
    for _ in 0..count {
        let n = rng.upto(8);
        let mut parts: Vec<&str> = Vec::with_capacity(n);
        for _ in 0..n {
            parts.push(vocab[rng.upto(vocab.len())]);
        }
        let s = parts.join(" ");
        if let Some((unix, off)) = parse_tz(&s) {
            accepted += 1;
            // A parse that succeeds must have a self-consistent one-value parse.
            assert_eq!(parse(&s), Some(unix));
            // Offset, when known, is a whole number of minutes within ±24h.
            if let Some(o) = off {
                assert!(o.abs() < 86400 && o % 60 == 0, "bad offset {o} for {s:?}");
            }
        }
    }
    println!("robustness: {count} random token sequences, parser never panics ({accepted} parsed)");
}

#[test]
fn format_then_parse_is_identity() {
    // Every instant with a year in 100..=9999 formats to a valid RFC 5322 UTC
    // date-time that parses back to the same second. (Below year 100 the
    // 2-digit-year pivot is ambiguous — "0001" parses as 2001 — so round-trip
    // holds for years >= 100, which covers every realistic email date.)
    let mut rng = Rng(0x0F1E_2D3C_4B5A_6978);
    const LO: i64 = -59011459200; // 0100-01-01T00:00:00Z
    const HI: i64 = 253402300799; // 9999-12-31T23:59:59Z
    let span = (HI - LO) as u64;
    let trials = 1_000_000usize;
    for _ in 0..trials {
        let t = LO + (rng.next() % span) as i64;
        let s = format(t);
        assert_eq!(parse(&s), Some(t), "round-trip failed for t={t} ({s:?})");
        assert_eq!(parse_tz(&s), Some((t, Some(0))), "zone not +0000 for {s:?}");
    }
    // Endpoints and common instants explicitly.
    for &t in &[LO, HI, 0, -1, 1, 1136214245] {
        assert_eq!(parse(&format(t)), Some(t));
    }
    println!("robustness: {trials} instants (years 0100..=9999) format and parse back exactly");
}
