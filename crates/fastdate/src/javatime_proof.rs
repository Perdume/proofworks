//! OP-10, Java part: the proof that `LocalDate.ofEpochDay` and `toEpochDay` (the
//! transcription in [`crate::javatime`]) agree with the proleptic Gregorian calendar
//! on their whole domain, `PROOF.md` part IV. Computes every field of
//! `proofs/javatime.cert`; `research/fastdate/javatime/check_javatime.py` computes
//! the same fields independently.
//!
//! The reduction: with `zeroDay = 146097*Q + p`, the negative branch of `ofEpochDay`
//! moves `zeroDay` to exactly `p` with `adjust = 400*Q`, and in the non-negative branch
//! `yearEst = (400*zeroDay + 591) / 146097 = 400*Q + yearEst(p)` and `doyEst` depends
//! only on `p` (all divisions of non-negative values, no overflow). `toEpochDay` adds
//! exactly 146097 per 400 years inside each sign branch of its leap-day count. So one
//! era of residues (and one era of dates on each side of year 0) decides everything.

use crate::gotime_proof::{Calendar, SplitMix};
use crate::javatime::{self, JAVA, JavaConsts, LeapRule};
use crate::proof::PERIOD;
use crate::sha256::{self, Sha256};
use std::format;
use std::string::String;
use std::vec::Vec;

fn pick(seed: u64, max: u64) -> u64 {
    if max == 0 { 0 } else { 1 + SplitMix(seed).next() % max }
}

fn hexd(h: Sha256) -> String {
    let mut hex = [0u8; 64];
    String::from(sha256::hex(&h.finish(), &mut hex))
}

fn ymd(y: i128, m: impl core::fmt::Display, d: impl core::fmt::Display) -> String {
    format!("{y}-{m:0>2}-{d:0>2}")
}

const HEADER: &str = "\
# java.time LocalDate.ofEpochDay / toEpochDay: full-domain certificate (OP-10, PROOF.md part IV).
# Re-derive with either checker; both print the same fields:
#   cargo run --release -p fastdate --bin fastdate -- check-javatime crates/fastdate/proofs/javatime.cert
#   python3 research/fastdate/javatime/check_javatime.py crates/fastdate/proofs/javatime.cert
# Ranges are inclusive. Dates are proleptic Gregorian (ISO), astronomical years.
";

#[derive(Debug, Default)]
pub struct Derivation {
    pub fields: Vec<(String, String)>,
    pub mismatches: Vec<String>,
    pub evaluations: u64,
}

impl Derivation {
    fn put(&mut self, k: &str, v: impl core::fmt::Display) {
        self.fields.push((k.into(), format!("{v}")));
    }
    fn bad(&mut self, s: String) {
        if self.mismatches.len() < 20 {
            self.mismatches.push(s);
        }
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.fields.iter().find(|f| f.0 == k).map(|f| f.1.as_str())
    }
    pub fn text(&self) -> String {
        let mut s = String::from(HEADER);
        let mut h = Sha256::new();
        for (k, v) in &self.fields {
            let line = format!("{k} = {v}\n");
            h.update(line.as_bytes());
            s.push_str(&line);
        }
        s.push_str(&format!("digest = {}\n", hexd(h)));
        s
    }
}

pub const RULES: [(LeapRule, &str); 2] = [(LeapRule::Textbook, "jdk21"), (LeapRule::Mask16, "jdk25+")];

/// SHA-256 of the pinned JDK excerpts and of the constants read out of them, which the
/// certificate names (`research/fastdate/javatime/upstream/SHA256SUMS`). They are written
/// out because the files are outside the crate: a package built from its own tarball
/// (`make publish-check`) does not have them. The test below hashes the files again.
const UPSTREAM: [(&str, &str); 4] = [
    ("jdk-21.0.13", "a0d7799e5224a0d277947d204f34d6984e15b2e040872770c964c2a3fe02ad2c"),
    ("jdk-25.0.5", "dfada527a22c8be8cdea0998b3b3d9244501ed7499c2b765efb3056c382c60e8"),
    ("jdk-27.0.1", "a3ca2988ae2b6d856d667b5a6bf2d1dd3bc9b1f71646471cdb7c6fc19a578fec"),
    ("constants", "8ad5e28394e083229237ee64d84e6f9834889826c3ef45f77f1896421c9e5417"),
];

/// Derives every certificate field for the constants `c`; `quick` stops at the first
/// mismatch (mutation test).
pub fn derive(c: &JavaConsts, cal: &Calendar, quick: bool) -> Derivation {
    let mut out = Derivation::default();
    let mut evals = 0u64;
    let unix0 = cal.unix_epoch(); // March-0 day of 1970-01-01
    out.put("format", "fastdate-javatime-1");
    out.put("jdk_releases", "jdk-21.0.13, jdk-25.0.5, jdk-27.0.1 (same epoch-day arithmetic; leap test textbook in 21, mask16 in 25+)");
    for (name, sha256) in UPSTREAM {
        out.put(&format!("sha256_{name}"), sha256);
    }
    for (k, v) in [
        ("days_per_cycle", c.days_per_cycle),
        ("days_0000_to_1970", c.days_0000_to_1970),
        ("march_shift", c.march_shift),
        ("year_est_mul", c.year_est_mul),
        ("year_est_add", c.year_est_add),
        ("month_mul", c.month_mul as i64),
        ("month_add", c.month_add as i64),
        ("month_div", c.month_div as i64),
        ("dom_mul", c.dom_mul as i64),
        ("dom_add", c.dom_add as i64),
        ("dom_div", c.dom_div as i64),
        ("jan_doy", c.jan_doy as i64),
        ("to_month_mul", c.to_month_mul),
        ("to_month_sub", c.to_month_sub),
        ("to_month_div", c.to_month_div),
        ("epoch_day_min", c.epoch_day_min),
        ("epoch_day_max", c.epoch_day_max),
        ("year_min", c.year_min),
        ("year_max", c.year_max),
    ] {
        out.put(&format!("const_{k}"), v);
    }

    // ---- J1: ofEpochDay ----
    let shift = c.days_0000_to_1970 - c.march_shift; // epochDay -> zeroDay
    let (zmin, zmax) = ((c.epoch_day_min + shift) as i128, (c.epoch_day_max + shift) as i128);
    let per = PERIOD as i128;
    let mut h = Sha256::new();
    let mut bad = 0u64;
    let base_of = |p: i128| javatime::of_epoch_day_traced(c, (p - shift as i128) as i64);
    for p in 0..per {
        let q_max = (zmax - p).div_euclid(per);
        let q_min = -((p - zmin).div_euclid(per)); // smallest q with 146097q + p >= zmin
        let base = base_of(p);
        let qs = [0, pick(p as u64, q_max as u64) as i128, q_max, -(pick(p as u64 + (1 << 32), (-q_min) as u64) as i128), q_min];
        for (k, q) in qs.into_iter().enumerate() {
            let z = per * q + p;
            let e = z - shift as i128;
            let got = javatime::of_epoch_day_traced(c, e as i64);
            let want = cal.from_march0(unix0 + e); // the calendar's date of epoch day e
            evals += 1;
            let right = match (got, base) {
                (Some(((y, m, d), t)), Some((_, t0))) => {
                    // the lemma's invariant
                    let inv = if z < 0 {
                        t.zero_day == t0.zero_day && t.adjust as i128 == 400 * q && t.year_est == t0.year_est
                    } else {
                        t.zero_day as i128 - per * q == t0.zero_day as i128 && t.year_est as i128 - 400 * q == t0.year_est as i128 && t.adjust == 0
                    };
                    inv && (y as i128, m as u8, d as u8) == want
                }
                _ => false,
            };
            if !right {
                bad += 1;
                out.bad(format!("j1: epochDay {e} (p {p}, q {q}): java {got:?}, calendar {want:?}"));
                if quick {
                    out.mismatches.truncate(1);
                    return out;
                }
            }
            if k == 0
                && let Some(((y, m, d), _)) = got
            {
                h.update(&y.to_le_bytes());
                h.update(&[m as u8, d as u8]);
            }
        }
    }
    let emin_date = cal.from_march0(unix0 + c.epoch_day_min as i128);
    let emax_date = cal.from_march0(unix0 + c.epoch_day_max as i128);
    out.put("j1_epoch_days", format!("{} ..= {}", c.epoch_day_min, c.epoch_day_max));
    out.put("j1_dates", format!("{} ..= {}", ymd(emin_date.0, emin_date.1, emin_date.2), ymd(emax_date.0, emax_date.1, emax_date.2)));
    out.put("j1_residues", PERIOD);
    out.put("j1_mismatches", bad);
    out.put("j1_outputs_sha256", hexd(h));
    let outside = [c.epoch_day_min - 1, c.epoch_day_max + 1, i64::MIN, i64::MAX];
    let rejected = outside.iter().filter(|&&e| javatime::of_epoch_day(c, e).is_none()).count();
    out.put("j1_outside_rejected", format!("{rejected} of {} (epochDay min-1, max+1, Long.MIN_VALUE, Long.MAX_VALUE throw)", outside.len()));
    evals += outside.len() as u64;

    // ---- J2: of + toEpochDay, both leap tests ----
    let mut bad = 0u64;
    let mut hs = [Sha256::new(), Sha256::new()];
    let len = |y: i64, m: u8| -> u8 {
        match m {
            4 | 6 | 9 | 11 => 30,
            2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
            2 => 28,
            _ => 31,
        }
    };
    let mut idx = 0u64;
    for y0 in 0..400i64 {
        for m in 1..=12u8 {
            for d in 1..=len(y0, m) {
                idx += 1;
                let up = ((c.year_max - y0) / 400) as u64;
                let down = ((y0 - 400 - c.year_min) / 400) as u64;
                let ys = [
                    y0,
                    y0 + 400 * pick(idx + (2 << 32), up) as i64,
                    y0 + 400 * up as i64,
                    y0 - 400,
                    y0 - 400 - 400 * pick(idx + (3 << 32), down) as i64,
                    y0 - 400 - 400 * down as i64,
                ];
                for (k, y) in ys.into_iter().enumerate() {
                    let want = cal.march0(y as i128, m, d).expect("date") - unix0;
                    for (r, (rule, _)) in RULES.iter().enumerate() {
                        let got = javatime::of(c, *rule, y, m as i64, d as i64).map(|dt| javatime::to_epoch_day(c, *rule, dt));
                        evals += 1;
                        if got.map(|g| g as i128) != Some(want) {
                            bad += 1;
                            out.bad(format!("j2 {r}: {}: java {got:?}, calendar {want}", ymd(y as i128, m, d)));
                            if quick {
                                out.mismatches.truncate(1);
                                return out;
                            }
                        }
                        if k == 0 || k == 3 {
                            hs[r].update(&got.unwrap_or(i64::MIN).to_le_bytes());
                        }
                    }
                }
            }
        }
    }
    out.put("j2_dates", format!("{} ..= {}", ymd(c.year_min as i128, 1, 1), ymd(c.year_max as i128, 12, 31)));
    out.put("j2_residues", format!("{idx} dates x 2 sign branches x 2 leap tests"));
    out.put("j2_mismatches", bad);
    let [h0, h1] = hs;
    out.put("j2_outputs_sha256_jdk21", hexd(h0));
    out.put("j2_outputs_sha256_jdk25", hexd(h1));
    let mut rej = 0;
    for rule in [LeapRule::Textbook, LeapRule::Mask16] {
        for (y, m, d) in [(c.year_min - 1, 12, 31), (c.year_max + 1, 1, 1), (1900, 2, 29), (2023, 4, 31), (2024, 13, 1), (2024, 0, 1), (2024, 1, 0)] {
            rej += javatime::of(c, rule, y, m, d).is_none() as u32;
        }
    }
    out.put("j2_invalid_rejected", format!("{rej} of 14 (years out of range, Feb 29 of 1900, April 31, month 13 and 0, day 0; both leap tests)"));

    // ---- leap tests: every long, by period 400 ----
    let mut lbad = 0u64;
    for y in (-400i64..400).chain([i64::MIN, i64::MIN + 1, i64::MAX, i64::MAX - 1]) {
        let truth = y.rem_euclid(4) == 0 && (y.rem_euclid(100) != 0 || y.rem_euclid(400) == 0);
        for (rule, _) in RULES {
            evals += 1;
            if javatime::is_leap(rule, y) != truth {
                lbad += 1;
            }
        }
    }
    out.put(
        "leap_tests",
        format!("textbook (jdk21) and mask16 (jdk25+) equal the Gregorian rule on years -400..=399 and the four extreme longs: {lbad} mismatches"),
    );
    if lbad > 0 {
        out.bad(String::from("leap tests differ"));
    }

    // ---- side conditions ----
    let side = [
        ("DAYS_PER_CYCLE is the era length", c.days_per_cycle == PERIOD as i64),
        ("DAYS_0000_TO_1970 matches the calendar", cal.march0(0, 1, 1).map(|a| unix0 - a) == Some(c.days_0000_to_1970 as i128)),
        ("zeroDay counts from 0000-03-01", cal.march0(0, 3, 1).and_then(|a| cal.march0(0, 1, 1).map(|b| a - b)) == Some(c.march_shift as i128)),
        ("400 * zeroDay + 591 does not overflow", (c.year_est_mul as i128) * zmax + c.year_est_add as i128 <= i64::MAX as i128),
        ("the yearEst step is 400 years per era", c.year_est_mul == 400),
        ("EPOCH_DAY range is the LocalDate range", emin_date == (c.year_min as i128, 1, 1) && emax_date == (c.year_max as i128, 12, 31)),
        ("years fit an int", c.year_min >= i32::MIN as i64 && c.year_max <= i32::MAX as i64),
        ("every residue's zeroDay range has both branches", zmin < -per && zmax > per),
    ];
    let ok = side.iter().all(|s| s.1);
    out.put("side_conditions", if ok { String::from("ok") } else { format!("FAILED: {:?}", side.iter().filter(|s| !s.1).map(|s| s.0).collect::<Vec<_>>()) });
    out.evaluations = evals;
    out
}

pub const MUTANT_NAMES: [&str; 17] = [
    "days_per_cycle",
    "days_0000_to_1970",
    "march_shift",
    "year_est_mul",
    "year_est_add",
    "month_mul",
    "month_add",
    "month_div",
    "dom_mul",
    "dom_add",
    "dom_div",
    "jan_doy",
    "to_month_mul",
    "to_month_sub",
    "to_month_div",
    "epoch_day_min",
    "epoch_day_max",
];

pub fn mutate(name: &str, delta: i64) -> JavaConsts {
    let mut c = JAVA;
    let d32 = delta as i32;
    match name {
        "days_per_cycle" => c.days_per_cycle += delta,
        "days_0000_to_1970" => c.days_0000_to_1970 += delta,
        "march_shift" => c.march_shift += delta,
        "year_est_mul" => c.year_est_mul += delta,
        "year_est_add" => c.year_est_add += delta,
        "month_mul" => c.month_mul += d32,
        "month_add" => c.month_add += d32,
        "month_div" => c.month_div += d32,
        "dom_mul" => c.dom_mul += d32,
        "dom_add" => c.dom_add += d32,
        "dom_div" => c.dom_div += d32,
        "jan_doy" => c.jan_doy += d32,
        "to_month_mul" => c.to_month_mul += delta,
        "to_month_sub" => c.to_month_sub += delta,
        "to_month_div" => c.to_month_div += delta,
        "epoch_day_min" => c.epoch_day_min += delta,
        "epoch_day_max" => c.epoch_day_max += delta,
        other => panic!("unknown constant {other}"),
    }
    c
}

/// Independent of the proof: every epoch day in `lo..=hi` through `ofEpochDay` against
/// a stepped calendar, and the date back through `toEpochDay` under both leap tests.
/// Returns (days checked, mismatches).
pub fn exhaustive(cal: &Calendar, lo: i64, hi: i64, threads: usize) -> (u64, u64) {
    let c = &JAVA;
    let unix0 = cal.unix_epoch();
    let threads = threads.max(1) as i128;
    let span = hi as i128 - lo as i128 + 1;
    let chunk = (span + threads - 1) / threads;
    let results: Vec<(u64, u64)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let a = lo as i128 + t * chunk;
                let b = (hi as i128).min(a + chunk - 1);
                s.spawn(move || {
                    if a > b {
                        return (0, 0);
                    }
                    let (mut y, mut m, mut d) = cal.from_march0(unix0 + a);
                    let leap = |y: i128| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
                    let len = |y: i128, m: u8| match m {
                        4 | 6 | 9 | 11 => 30,
                        2 if leap(y) => 29,
                        2 => 28,
                        _ => 31,
                    };
                    let (mut n, mut bad) = (0u64, 0u64);
                    let mut e = a as i64;
                    loop {
                        let right = match javatime::of_epoch_day(c, e) {
                            Some(g) => g == (y as i32, m as i32, d as i32) && RULES.iter().all(|(rule, _)| javatime::to_epoch_day(c, *rule, g) == e),
                            None => false,
                        };
                        bad += !right as u64;
                        n += 1;
                        if e == b as i64 {
                            break;
                        }
                        e += 1;
                        d += 1;
                        if d > len(y, m) {
                            d = 1;
                            m += 1;
                            if m > 12 {
                                m = 1;
                                y += 1;
                            }
                        }
                    }
                    (n, bad)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("thread")).collect()
    });
    results.into_iter().fold((0, 0), |acc, r| (acc.0 + r.0, acc.1 + r.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upstream_hashes_are_those_of_the_files() {
        let files: [(&str, &[u8]); 4] = [
            ("jdk-21.0.13", include_bytes!("../../../research/fastdate/javatime/upstream/jdk-21.0.13/excerpt.java")),
            ("jdk-25.0.5", include_bytes!("../../../research/fastdate/javatime/upstream/jdk-25.0.5/excerpt.java")),
            ("jdk-27.0.1", include_bytes!("../../../research/fastdate/javatime/upstream/jdk-27.0.1/excerpt.java")),
            ("constants", include_bytes!("../../../research/fastdate/javatime/upstream/constants.txt")),
        ];
        let hashed = files.map(|(name, bytes)| {
            let mut h = Sha256::new();
            h.update(bytes);
            (name, hexd(h))
        });
        assert_eq!(UPSTREAM.map(|(name, sha256)| (name, String::from(sha256))), hashed);
    }
}
