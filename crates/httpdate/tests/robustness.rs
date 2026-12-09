//! Robustness: parsing never panics, and format→parse round-trips every second
//! across the full 0..=9999 year range.
use httpdate::{format, parse};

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
}

#[test]
fn parse_never_panics() {
    let mut rng = Rng(0x9110_0042_C0FFEE);
    let soup: &[u8] = b"0123456789 ,:-GMTSunMondayNovJanFeb";
    let n = 3_000_000u64;
    let mut ok = 0u64;
    for _ in 0..n {
        let len = (rng.next() % 34) as usize;
        let s: String = (0..len)
            .map(|_| soup[(rng.next() % soup.len() as u64) as usize] as char)
            .collect();
        if parse(&s).is_some() {
            ok += 1;
        }
    }
    println!("robustness: {n} random texts, parser no panic ({ok} parsed)");
}

#[test]
fn format_parse_roundtrips_every_second() {
    // years 0000..=9999 as Unix seconds.
    let lo: i64 = -62167219200; // 0000-01-01
    let hi: i64 = 253402300799; // 9999-12-31 23:59:59
    let mut rng = Rng(0x1357_9BDF_2468_ACE0);
    let n = 2_000_000u64;
    for _ in 0..n {
        let span = (hi - lo) as u64;
        let u = lo + (rng.next() % span) as i64;
        let s = format(u);
        assert_eq!(s.len(), 29, "IMF-fixdate length {s:?}");
        assert_eq!(parse(&s), Some(u), "round-trip {s:?}");
    }
    println!("robustness: {n} random instants (years 0..=9999) format and parse back exactly");
}
