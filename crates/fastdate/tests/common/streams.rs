// Deterministic input streams shared by tests/differential.rs and the oracle
// harness (research/fastdate/oracle/), which formats the same inputs with chrono
// and jiff. Keep both sides in sync by editing only this file.
#![allow(dead_code)]
use fastdate::rfc3339::{MAX_SECS, MIN_SECS};

pub const N: usize = 1_000_000;

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn secs(&mut self) -> i64 {
        MIN_SECS + (self.next() % (MAX_SECS - MIN_SECS + 1) as u64) as i64
    }
}

/// UTC second counts over 0000..=9999.
pub fn utc_secs() -> Vec<i64> {
    let mut r = Rng(0x0123_4567_89AB_CDEF);
    (0..N).map(|_| r.secs()).collect()
}

/// (secs, nanos, offset minutes) whose local time stays in 0000..=9999; offsets
/// cover -23:59..=+23:59 including +00:00.
pub fn nanos_offset() -> Vec<(i64, u32, i16)> {
    let mut r = Rng(0x0BAD_C0DE_1234_5678);
    let mut v = Vec::with_capacity(N);
    while v.len() < N {
        let (s, ns, off) = (r.secs(), (r.next() % 1_000_000_000) as u32, (r.next() % 2879) as i16 - 1439);
        let local = s + off as i64 * 60;
        if (MIN_SECS..=MAX_SECS).contains(&local) {
            v.push((s, ns, off));
        }
    }
    v
}

/// (secs, nanos) with nanos drawn so that 0, 3, 6 and 9 significant digits all occur.
pub fn sub_second() -> Vec<(i64, u32)> {
    let mut r = Rng(0x5EED_5EED_0000_0001);
    (0..N)
        .map(|_| {
            let s = r.secs();
            let ns = match r.next() % 5 {
                0 => 0,
                1 => (r.next() % 1000) as u32 * 1_000_000,
                2 => (r.next() % 1_000_000) as u32 * 1000,
                3 => (r.next() % 1_000_000_000) as u32,
                _ => (r.next() % 10) as u32 * 100_000_000,
            };
            (s, ns)
        })
        .collect()
}

/// Day counts over -262000-01-01 ..= 262000-12-31 (inside chrono's NaiveDate range).
pub fn civil_days() -> Vec<i64> {
    const LO: i64 = -96_413_063; // -262000-01-01
    const HI: i64 = 94_974_372; // 262000-12-31
    let mut r = Rng(0xDA7E_DA7E_DA7E_DA7E);
    (0..N).map(|_| LO + (r.next() % (HI - LO + 1) as u64) as i64).collect()
}
