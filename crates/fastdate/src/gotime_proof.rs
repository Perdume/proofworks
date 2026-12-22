//! OP-10: the proof that Go's date conversions (the transcription in [`crate::gotime`])
//! agree with the proleptic Gregorian calendar on Go's whole supported range, and
//! the exact limits of that range. `PROOF.md` part III has the argument; this
//! module computes every field of `proofs/gotime.cert`. The Python checker
//! `research/fastdate/gotime/check_gotime.py` computes the same fields from its own
//! transcription and calendar.
//!
//! The reduction: in `absDays.split` the only division of the 64-bit day count is
//! the exact `d / 146097` (and `d % 146097`), so for `days = 146097*q + p` the
//! intermediate state is `(century - 4q, cd) = (c(p), cd(p))`, independent of `q`,
//! as long as `4*days + 3` does not wrap. Year, month and day are therefore those of
//! `p` with the year moved by `400q`, which is what the calendar does too. One era of
//! 146,097 residues covers the whole range. `dateToAbsDays` is the same in reverse
//! (its divisions by 100 and 4 are exact too), and the `time.Time` paths add offsets
//! modulo 2^64, which only decides where the range ends.

use crate::gotime::{self, GO, GoConsts, GoTime, SECONDS_PER_DAY};
use crate::proof::{Era, PERIOD};
use crate::sha256::{self, Sha256};
use std::format;
use std::string::String;
use std::vec::Vec;

const TWO64: i128 = 1 << 64;

/// The proleptic Gregorian calendar on `i128`, built only from the walked era.
pub struct Calendar {
    era: Era,
    /// `index[(y*12 + m-1)*31 + d-1] = w + 1` for the walked day `w` (0 = no such date).
    index: Vec<u32>,
    /// Day number of 1970-01-01 counted from 0000-03-01.
    unix_epoch: i128,
}

impl core::fmt::Debug for Calendar {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Calendar({:?})", self.era)
    }
}

impl Default for Calendar {
    fn default() -> Self {
        Self::new()
    }
}

impl Calendar {
    pub fn new() -> Calendar {
        let era = Era::walk();
        let mut index = std::vec![0u32; 401 * 12 * 31];
        for w in 0..PERIOD as usize {
            let (y, m, d) = era.at(w);
            index[(y as usize * 12 + m as usize - 1) * 31 + d as usize - 1] = w as u32 + 1;
        }
        let mut cal = Calendar { era, index, unix_epoch: 0 };
        cal.unix_epoch = cal.march0(1970, 1, 1).expect("1970-01-01");
        cal
    }

    pub fn era(&self) -> &Era {
        &self.era
    }

    /// Days from 0000-03-01 to (y, m, d), or `None` if that is not a date.
    pub fn march0(&self, y: i128, m: u8, d: u8) -> Option<i128> {
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        let k = (y - (m < 3) as i128).div_euclid(400);
        let yr = (y - 400 * k) as usize; // 0..=400
        match self.index[(yr * 12 + m as usize - 1) * 31 + d as usize - 1] {
            0 => None,
            w => Some(PERIOD as i128 * k + w as i128 - 1),
        }
    }

    /// The date `a` days after 0000-03-01.
    pub fn from_march0(&self, a: i128) -> (i128, u8, u8) {
        let k = a.div_euclid(PERIOD as i128);
        let (y, m, d) = self.era.at(a.rem_euclid(PERIOD as i128) as usize);
        (400 * k + y as i128, m, d)
    }

    /// Day of the year, 1-based.
    pub fn yday(&self, a: i128) -> i128 {
        let (y, _, _) = self.from_march0(a);
        a - self.march0(y, 1, 1).expect("January 1") + 1
    }

    /// Day of the week, Sunday = 0 (1970-01-01 was a Thursday).
    pub fn weekday(&self, a: i128) -> i64 {
        (a - self.unix_epoch + 4).rem_euclid(7) as i64
    }

    /// ISO 8601 (year, week): the year and week of that week's Thursday.
    pub fn iso_week(&self, a: i128) -> (i128, i64) {
        let iso_wd = (self.weekday(a) + 6) % 7 + 1; // Monday = 1 .. Sunday = 7
        let thu = a - iso_wd as i128 + 4;
        (self.from_march0(thu).0, ((self.yday(thu) - 1) / 7 + 1) as i64)
    }

    /// Days from 0000-03-01 to the Unix epoch.
    pub fn unix_epoch(&self) -> i128 {
        self.unix_epoch
    }
}

/// splitmix64, the same generator as the Python checker and the Go harness.
#[derive(Clone, Debug)]
pub struct SplitMix(pub u64);

impl SplitMix {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// `q` in `1..=max` from a seed (`0` if `max == 0`).
fn pick(seed: u64, max: u64) -> u64 {
    if max == 0 { 0 } else { 1 + SplitMix(seed).next() % max }
}

pub fn ymd(y: i128, m: impl core::fmt::Display, d: impl core::fmt::Display) -> String {
    format!("{y}-{m:0>2}-{d:0>2}")
}

pub fn ymd_hms(cal: &Calendar, abs_sec: i128, abs0: i128) -> String {
    // abs0: day number (from 0000-03-01) of absolute day 0
    let day = abs_sec.div_euclid(SECONDS_PER_DAY as i128);
    let s = abs_sec.rem_euclid(SECONDS_PER_DAY as i128);
    let (y, m, d) = cal.from_march0(abs0 + day);
    format!("{}T{:02}:{:02}:{:02}Z", ymd(y, m, d), s / 3600, s % 3600 / 60, s % 60)
}

/// What the derivation found; `fields` is the certificate body.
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
        let mut hex = [0u8; 64];
        s.push_str(&format!("digest = {}\n", sha256::hex(&h.finish(), &mut hex)));
        s
    }
}

const HEADER: &str = "\
# Go time package date conversions: full-range certificate (OP-10, PROOF.md part III).
# Re-derive with either checker; both print the same fields:
#   cargo run --release -p fastdate --bin fastdate -- check-gotime crates/fastdate/proofs/gotime.cert
#   python3 research/fastdate/gotime/check_gotime.py crates/fastdate/proofs/gotime.cert
# Ranges are inclusive. Dates are proleptic Gregorian, astronomical years (year 0 exists).
";

fn hexd(h: Sha256) -> String {
    let mut hex = [0u8; 64];
    String::from(sha256::hex(&h.finish(), &mut hex))
}

/// Largest `days` for which `4*days + 3` does not wrap.
pub const K1_HI: u64 = (u64::MAX - 3) / 4;
/// `ISOWeek` looks at up to 3 days later.
pub const K1_ISO_HI: u64 = K1_HI - 3;

/// The four kernel outputs for one `absDays`: date, year day, weekday, ISO week.
pub fn kernel(c: &GoConsts, days: u64) -> [i64; 7] {
    let (y, m, d) = gotime::date(c, days);
    let (y2, yd) = gotime::year_yday(c, days);
    let wd = gotime::weekday(c, days);
    let (iy, iw) = if days <= K1_ISO_HI { gotime::iso_week(c, days) } else { (0, 0) };
    // `date` and `yearYday` must agree on the year (they share `split`)
    if y2 != y {
        return [i64::MIN; 7];
    }
    [y, m, d, yd, wd, iy, iw]
}

/// The same outputs from the calendar, for the absolute day `a` (any `i128`).
pub fn truth(cal: &Calendar, abs0: i128, a: i128, iso: bool) -> [i128; 7] {
    let x = abs0 + a;
    let (y, m, d) = cal.from_march0(x);
    let (iy, iw) = if iso { cal.iso_week(x) } else { (0, 0) };
    [y, m as i128, d as i128, cal.yday(x), cal.weekday(x) as i128, iy, iw as i128]
}

fn same(g: &[i64; 7], t: &[i128; 7]) -> bool {
    g.iter().zip(t.iter()).all(|(a, b)| *a as i128 == *b)
}

/// SHA-256 of the pinned Go excerpts and of the constants read out of them, which the
/// certificate names (`research/fastdate/gotime/upstream/SHA256SUMS`). They are written
/// out because the files are outside the crate: a package built from its own tarball
/// (`make publish-check`) does not have them. The test below hashes the files again.
const UPSTREAM: [(&str, &str); 3] = [
    ("go1.24.7", "5df1052213f969bc3b01d786925eee8ceacec786b3758fb35d47aabeae8a3eb5"),
    ("go1.27.5", "010533df3a6e70f50eb1868f8fac2c641832f0f17c0a38bcaf812ee885482923"),
    ("constants", "a6d1ebaf23cff8bd098d1f0d72729e820f38735ca6fbf5c907b165fde3d1a314"),
];

/// Derives every certificate field for the constants `c`. `quick` stops at the
/// first mismatch (for the mutation test).
pub fn derive(c: &GoConsts, cal: &Calendar, quick: bool) -> Derivation {
    let mut out = Derivation::default();
    let ay = c.absolute_years as i128;
    // absolute day 0 is March 1 of year -absoluteYears
    let abs0 = cal.march0(-ay, 3, 1).expect("March 1");

    out.put("format", "fastdate-gotime-1");
    out.put("go_releases", "go1.24.0 ..= go1.27.5 (date arithmetic unchanged; excerpts of go1.24.7 and go1.27.5 pinned)");
    for (name, sha256) in UPSTREAM {
        out.put(&format!("sha256_{name}"), sha256);
    }
    for (k, v) in [
        ("absolute_years", c.absolute_years as i128),
        ("march_thru_december", c.march_thru_december as i128),
        ("split_div", c.split_div as i128),
        ("split_mod", c.split_mod as i128),
        ("cyear_mul", c.cyear_mul as i128),
        ("ayday_div", c.ayday_div as i128),
        ("amonth_mul", c.amonth_mul as i128),
        ("amonth_add", c.amonth_add as i128),
        ("amonth_shift", c.amonth_shift as i128),
        ("mday_div", c.mday_div as i128),
        ("ayday_from_amonth_mul", c.ayday_from_amonth_mul as i128),
        ("ayday_from_amonth_sub", c.ayday_from_amonth_sub as i128),
        ("ayday_from_amonth_shift", c.ayday_from_amonth_shift as i128),
        ("cday_mul", c.cday_mul as i128),
        ("centurydays_mul", c.centurydays_mul as i128),
        ("yday_offset", c.yday_offset as i128),
        ("weekday_mod", c.weekday_mod as i128),
        ("unix_to_internal_years", c.unix_to_internal_years as i128),
    ] {
        out.put(&format!("const_{k}"), v);
    }
    out.put("unix_to_absolute", c.unix_to_absolute());
    let mut h = Sha256::new();
    for w in 0..PERIOD as usize {
        let (y, m, d) = cal.era().at(w);
        h.update(&[(y >> 8) as u8, y as u8, m, d]);
    }
    out.put("era_walk_sha256", hexd(h));

    // ---- K1: absDays -> date, yearYday, weekday, ISOWeek ----
    let mut h = Sha256::new();
    let mut evals = 0u64;
    let mut bad = 0u64;
    for p in 0..PERIOD {
        let q_max = (K1_HI - p) / PERIOD;
        let q_iso = (K1_ISO_HI - p) / PERIOD;
        let base = gotime::split(c, p);
        for (k, q) in [0, pick(p, q_max), q_max, q_iso].into_iter().enumerate() {
            let days = PERIOD * q + p;
            let g = kernel(c, days);
            let mut t = truth(cal, abs0, days as i128, days <= K1_ISO_HI);
            if days > K1_ISO_HI {
                t[5] = 0;
                t[6] = 0;
            }
            // the invariant of the lemma: (century - 4q, cd) does not depend on q
            let s = gotime::split(c, days);
            let inv = s.century.wrapping_sub(4 * q) == base.century && s.cd == base.cd;
            evals += 1;
            if !same(&g, &t) || !inv {
                bad += 1;
                out.bad(format!("k1: days {days} (p {p}, q {q}): go {g:?}, calendar {t:?}, invariant {inv}"));
                if quick {
                    out.mismatches.truncate(1);
                    return out;
                }
            }
            if k == 0 {
                for v in [g[0] as i128 + ay, g[1] as i128, g[2] as i128, g[3] as i128, g[4] as i128, g[5] as i128 + ay, g[6] as i128] {
                    h.update(&(v as i64).to_le_bytes());
                }
            }
        }
    }
    out.put("k1_days", format!("0 ..= {K1_HI}"));
    out.put("k1_iso_week_days", format!("0 ..= {K1_ISO_HI}"));
    out.put("k1_reachable_days", format!("0 ..= {} (floor((2^64 - 1) / 86400), every absSeconds)", u64::MAX / SECONDS_PER_DAY as u64));
    out.put("k1_residues", PERIOD);
    out.put("k1_evaluations", evals);
    out.put("k1_mismatches", bad);
    out.put("k1_outputs_sha256", hexd(h));
    let wrong = K1_HI + 1;
    let g = gotime::date(c, wrong);
    let t = truth(cal, abs0, wrong as i128, false);
    out.put("k1_first_wrong", format!("{wrong}: go {}, calendar {}", ymd(g.0 as i128, g.1, g.2), ymd(t[0], t[1], t[2])));
    evals += 1;

    // ---- K2: dateToAbsDays ----
    let c_max = (u64::MAX / c.centurydays_mul) as i128;
    let mut h = Sha256::new();
    let mut bad = 0u64;
    let mut last = (i128::MIN, 0u8, 0u8);
    for w in 0..PERIOD as usize {
        let (yr, m, d) = cal.era().at(w);
        let r = yr as i128 - (m < 3) as i128; // March-based year in the era, 0..=399
        let q_max = ((c_max - r / 100) / 4) as u64;
        for (k, q) in [0, pick(w as u64 + (1 << 32), q_max), q_max].into_iter().enumerate() {
            let year = yr as i128 - ay + 400 * q as i128;
            let g = gotime::date_to_abs_days(c, year as i64, m as i64, d as i64);
            let want = PERIOD as i128 * q as i128 + w as i128;
            evals += 1;
            if g as i128 != want {
                bad += 1;
                out.bad(format!("k2: {}: go {g}, calendar {want}", ymd(year, m, d)));
                if quick {
                    out.mismatches.truncate(1);
                    return out;
                }
            }
            if k == 0 {
                h.update(&g.to_le_bytes());
            }
            if k == 2 && (year, m, d) > last {
                last = (year, m, d);
            }
        }
    }
    out.put("k2_dates", format!("{} ..= {}", ymd(-ay, 3, 1), ymd(last.0, last.1, last.2)));
    out.put("k2_residues", PERIOD);
    out.put("k2_mismatches", bad);
    out.put("k2_outputs_sha256", hexd(h));
    let above = (100 * (c_max + 1) - ay, 3u8, 1u8);
    let g = gotime::date_to_abs_days(c, above.0 as i64, 3, 1);
    let want = cal.march0(above.0, 3, 1).unwrap() - abs0;
    out.put("k2_first_wrong_above", format!("{}: go {g}, calendar {want}", ymd(above.0, 3, 1)));
    let g = gotime::date_to_abs_days(c, -ay as i64, 2, 29);
    out.put("k2_first_wrong_below", format!("{}: go {g}, calendar -1", ymd(-ay, 2, 29)));

    // ---- T1: time.Unix(s, 0).In(loc) -> Date, YearDay, Weekday, ISOWeek, Clock ----
    let u2a = c.unix_to_absolute() as i128;
    let lo = -u2a; // absoluteToUnix
    let side = [
        ("unixToAbsolute is a whole number of days", u2a % SECONDS_PER_DAY as i128 == 0),
        ("absoluteToUnix is an int64", lo >= i64::MIN as i128),
        ("MaxInt64 + unixToAbsolute < 2^64", i64::MAX as i128 + u2a < TWO64),
        ("every absSeconds/86400 is in the K1 range", (u64::MAX / SECONDS_PER_DAY as u64) <= K1_ISO_HI),
        ("absoluteYears is a multiple of 400", c.absolute_years.is_multiple_of(400)),
        ("absolute day 0 is March 1, -absoluteYears", abs0 - cal.unix_epoch() == lo / SECONDS_PER_DAY as i128),
        // the lemmas: the divisions by the era length are exact, the weekday has period 146097
        ("split divides by the era length", c.split_div == PERIOD && c.split_mod == PERIOD),
        ("dateToAbsDays multiplies by the era length", c.centurydays_mul == PERIOD),
        ("7 divides the era length", PERIOD.is_multiple_of(c.weekday_mod) && c.weekday_mod == 7),
    ];
    let ok = side.iter().all(|s| s.1);
    let unix0 = cal.unix_epoch();
    let abs_to_unix_days = abs0 - unix0; // absolute day 0 in Unix days
    let instant = |s: i128| ymd_hms(cal, s, unix0);
    out.put("t1_unix_seconds", format!("{lo} ..= {}", i64::MAX));
    out.put("t1_instants", format!("{} ..= {}", instant(lo), instant(i64::MAX as i128)));
    out.put("t1_epoch", format!("absolute day 0 = Unix day {abs_to_unix_days} = {}", ymd_hms(cal, lo, unix0)));
    let mut bad = 0u64;
    let mut check_t1 = |s: i64, o: i64, out: &mut Derivation| {
        let t = GoTime::unix(c, s, 0, if o == 0 { None } else { Some(o) });
        let local = s as i128 + o as i128;
        let a = (local + u2a).div_euclid(86400);
        let tr = truth(cal, abs0, a, true);
        let (y, m, d) = t.ymd(c);
        let (iy, iw) = t.iso_week(c);
        let g = [y, m, d, t.year_day(c), t.weekday(c), iy, iw];
        let sod = (local + u2a).rem_euclid(86400);
        let clk = t.clock(c);
        let good = same(&g, &tr) && clk == ((sod / 3600) as i64, (sod % 3600 / 60) as i64, (sod % 60) as i64);
        evals += 1;
        let inside = local >= lo && local + u2a < TWO64;
        if good != inside {
            bad += 1;
            out.bad(format!("t1: unix {s} offset {o}: go {g:?} {clk:?}, calendar {tr:?}, inside {inside}"));
        }
    };
    for s in [lo, lo + 1, lo + 86399, lo + 86400, 0, i64::MAX as i128 - 1, i64::MAX as i128, lo - 1, lo - 86400, i64::MIN as i128] {
        check_t1(s as i64, 0, &mut out);
    }
    for o in [-50400i64, -3600, 3600, 50400] {
        for s in [lo - o as i128 - 1, lo - o as i128, i64::MAX as i128] {
            if s >= i64::MIN as i128 && s <= i64::MAX as i128 {
                check_t1(s as i64, o, &mut out);
            }
        }
    }
    let gy_lo = GoTime::unix(c, i64::MIN, 0, None).ymd(c).0;
    let gy_hi = GoTime::unix(c, (lo - 1) as i64, 0, None).ymd(c).0;
    let ty_lo = cal.from_march0(unix0 + (i64::MIN as i128).div_euclid(86400)).0;
    let ty_hi = cal.from_march0(unix0 + (lo - 1).div_euclid(86400)).0;
    out.put(
        "t1_below",
        format!(
            "{} int64 seconds below the range, calendar years {ty_lo} ..= {ty_hi}: all wrong (the absolute seconds wrap, Go's years are positive)",
            lo - i64::MIN as i128
        ),
    );
    out.put("t1_boundary_mismatches", bad);
    if gy_lo <= 0 || gy_hi < gy_lo || ty_hi >= 0 {
        out.bad(format!("t1: below the range Go gives years {gy_lo} ..= {gy_hi}, the calendar {ty_lo} ..= {ty_hi}"));
    }

    // ---- T2: time.Date(...).Unix() ----
    let t2 = |y: i128, m: u8, d: u8, s: i64| -> (i64, i128) {
        let g = GoTime::date(c, y as i64, m as i64, d as i64, 0, 0, s, 0, None).unix_sec(c);
        let want = (cal.march0(y, m, d).unwrap() - unix0) * 86400 + s as i128;
        (g, want)
    };
    let mut bad = 0u64;
    // the first era and the last representable era, every date at midnight
    let last_day = (i64::MAX as i128).div_euclid(86400) + unix0; // March-0 day of the last instant
    let last_q = (last_day - abs0) / PERIOD as i128 - 1;
    for q in [0i128, last_q] {
        for w in 0..PERIOD as usize {
            let (yr, m, d) = cal.era().at(w);
            let (g, want) = t2(yr as i128 - ay + 400 * q, m, d, 0);
            evals += 1;
            if g as i128 != want {
                bad += 1;
                out.bad(format!("t2: {}: go {g}, calendar {want}", ymd(yr as i128 - ay + 400 * q, m, d)));
                if quick {
                    out.mismatches.truncate(1);
                    return out;
                }
            }
        }
    }
    // the ends: first and last instant, and one second outside each
    let (ly, lm, ld) = cal.from_march0(last_day);
    let last_s = (i64::MAX as i128).rem_euclid(86400) as i64;
    let ends = [(-ay, 3u8, 1u8, 0i64, true), (ly, lm, ld, last_s, true), (-ay, 2, 29, 86399, false), (ly, lm, ld, last_s + 1, false)];
    for (y, m, d, s, inside) in ends {
        let (g, want) = t2(y, m, d, s);
        evals += 1;
        if (g as i128 == want) != inside {
            bad += 1;
            out.bad(format!("t2 end: {} +{s}s: go {g}, calendar {want}", ymd(y, m, d)));
        }
    }
    out.put("t2_instants", format!("{} ..= {}", instant(lo), instant(i64::MAX as i128)));
    out.put("t2_mismatches", bad);
    // before the absolute epoch: the error of dateToAbsDays modulo 2^57 decides
    let mut h = Sha256::new();
    let mut coincide = 0u64;
    let mut bad = 0u64;
    for w in 0..PERIOD as usize {
        let (yr, m, d) = cal.era().at(w);
        let year = yr as i128 - ay - 400; // the 400 years just below the epoch
        let delta = |y: i128| -> i128 {
            let g = gotime::date_to_abs_days(c, y as i64, m as i64, d as i64) as i128;
            (g - (cal.march0(y, m, d).unwrap() - abs0)).rem_euclid(TWO64)
        };
        let d0 = delta(year);
        evals += 1;
        if d0 % (1 << 57) == 0 {
            coincide += 1;
        }
        h.update(&((d0 % (1 << 62)) as u64).to_le_bytes());
        let j_max = ((year - i64::MIN as i128) / 400) as u64;
        for j in [1, pick(w as u64 + (2 << 32), j_max), j_max] {
            let dj = delta(year - 400 * j as i128);
            evals += 1;
            if (dj - d0).rem_euclid(1 << 62) != 0 {
                bad += 1;
                out.bad(format!("t2 period: {} - 400*{j}: delta {dj} vs {d0}", ymd(year, m, d)));
            }
        }
        // and the Unix() that time.Date returns there is wrong
        let (g, want) = t2(year, m, d, 0);
        if g as i128 == want {
            coincide += 1;
        }
    }
    out.put("t2_pre_epoch_residues", PERIOD);
    out.put("t2_pre_epoch_correct", coincide);
    out.put("t2_pre_epoch_period_mismatches", bad);
    out.put("t2_pre_epoch_delta_sha256", hexd(h));
    out.put("side_conditions", if ok { String::from("ok") } else { format!("FAILED: {:?}", side.iter().filter(|s| !s.1).collect::<Vec<_>>()) });
    out.evaluations = evals;
    out
}

/// One mutation of one constant.
#[derive(Clone, Copy, Debug)]
pub struct Mutant {
    pub name: &'static str,
    pub delta: i64,
}

pub fn mutate(m: Mutant) -> GoConsts {
    let mut c = GO;
    let d = m.delta;
    match m.name {
        "absolute_years" => c.absolute_years = c.absolute_years.wrapping_add(d as u64),
        "march_thru_december" => c.march_thru_december = c.march_thru_december.wrapping_add(d as u32),
        "split_div" => c.split_div = c.split_div.wrapping_add(d as u64),
        "split_mod" => c.split_mod = c.split_mod.wrapping_add(d as u64),
        "cyear_mul" => c.cyear_mul = c.cyear_mul.wrapping_add(d as u32),
        "ayday_div" => c.ayday_div = c.ayday_div.wrapping_add(d as u32),
        "amonth_mul" => c.amonth_mul = c.amonth_mul.wrapping_add(d as u32),
        "amonth_add" => c.amonth_add = c.amonth_add.wrapping_add(d as u32),
        "amonth_shift" => c.amonth_shift = c.amonth_shift.wrapping_add(d as u32),
        "mday_div" => c.mday_div = c.mday_div.wrapping_add(d as u32),
        "ayday_from_amonth_mul" => c.ayday_from_amonth_mul = c.ayday_from_amonth_mul.wrapping_add(d as u32),
        "ayday_from_amonth_sub" => c.ayday_from_amonth_sub = c.ayday_from_amonth_sub.wrapping_add(d as u32),
        "ayday_from_amonth_shift" => c.ayday_from_amonth_shift = c.ayday_from_amonth_shift.wrapping_add(d as u32),
        "cday_mul" => c.cday_mul = c.cday_mul.wrapping_add(d as u32),
        "centurydays_mul" => c.centurydays_mul = c.centurydays_mul.wrapping_add(d as u64),
        "yday_offset" => c.yday_offset += d,
        "weekday_mod" => c.weekday_mod = c.weekday_mod.wrapping_add(d as u64),
        "unix_to_internal_years" => c.unix_to_internal_years += d,
        other => panic!("unknown constant {other}"),
    }
    c
}

pub const MUTANT_NAMES: [&str; 18] = [
    "absolute_years",
    "march_thru_december",
    "split_div",
    "split_mod",
    "cyear_mul",
    "ayday_div",
    "amonth_mul",
    "amonth_add",
    "amonth_shift",
    "mday_div",
    "ayday_from_amonth_mul",
    "ayday_from_amonth_sub",
    "ayday_from_amonth_shift",
    "cday_mul",
    "centurydays_mul",
    "yday_offset",
    "weekday_mod",
    "unix_to_internal_years",
];

/// Independent of the proof: every `absDays` in `lo..=hi` through the transcribed
/// `date`, `yearYday` and `weekday` against a calendar stepped one day at a time.
/// Returns (days checked, mismatches).
pub fn exhaustive(cal: &Calendar, lo: u64, hi: u64, threads: usize) -> (u64, u64) {
    let c = &GO;
    let abs0 = cal.march0(-(c.absolute_years as i128), 3, 1).expect("March 1");
    let threads = threads.max(1) as u64;
    let span = hi - lo + 1;
    let chunk = span.div_ceil(threads);
    let results: Vec<(u64, u64)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let a = lo + t * chunk;
                let b = hi.min(a.saturating_add(chunk - 1));
                s.spawn(move || {
                    if a > b || a > hi {
                        return (0, 0);
                    }
                    let start = abs0 + a as i128;
                    let (mut y, mut m, mut d) = cal.from_march0(start);
                    let mut yd = cal.yday(start);
                    let mut wd = cal.weekday(start);
                    let leap = |y: i128| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
                    let len = |y: i128, m: u8| match m {
                        4 | 6 | 9 | 11 => 30,
                        2 if leap(y) => 29,
                        2 => 28,
                        _ => 31,
                    };
                    let (mut n, mut bad) = (0u64, 0u64);
                    let mut days = a;
                    loop {
                        let g = gotime::date(c, days);
                        let (_, gyd) = gotime::year_yday(c, days);
                        let gwd = gotime::weekday(c, days);
                        if g.0 as i128 != y || g.1 != m as i64 || g.2 != d as i64 || gyd as i128 != yd || gwd != wd {
                            bad += 1;
                        }
                        n += 1;
                        if days == b {
                            break;
                        }
                        days += 1;
                        wd = (wd + 1) % 7;
                        d += 1;
                        yd += 1;
                        if d > len(y, m) {
                            d = 1;
                            m += 1;
                            if m > 12 {
                                m = 1;
                                y += 1;
                                yd = 1;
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
        let files: [(&str, &[u8]); 3] = [
            ("go1.24.7", include_bytes!("../../../research/fastdate/gotime/upstream/go1.24.7/excerpt.go")),
            ("go1.27.5", include_bytes!("../../../research/fastdate/gotime/upstream/go1.27.5/excerpt.go")),
            ("constants", include_bytes!("../../../research/fastdate/gotime/upstream/constants.txt")),
        ];
        let hashed = files.map(|(name, bytes)| {
            let mut h = Sha256::new();
            h.update(bytes);
            (name, hexd(h))
        });
        assert_eq!(UPSTREAM.map(|(name, sha256)| (name, String::from(sha256))), hashed);
    }
}
