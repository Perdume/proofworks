//! Line-by-line Rust transcriptions of the algorithms in Joffe's repositories (time of
//! day, safe-date, 32-bit ordinal), with C++ integer semantics made explicit
//! (`wrapping_*` where the C++ wraps, `as u32` where it truncates). Pinned sources and
//! licences: `research/fastdate/joffe-series/SOURCES.md` (time of day: MIT, Copyright
//! (c) 2026 Ben Joffe, and Consroe's and Neri's functions from the same repository;
//! safe-date and ordinal: BSL-1.0 and MIT, Copyright (c) 2025 Ben Joffe, 2022 Cassio
//! Neri). `research/fastdate/joffe-series/fetch.sh` compiles the original headers and
//! compares their outputs with these on 1,183,745 inputs each (`fastdate series-digest`).

/// (hour, minute, second) or (hour, minute, second, sub-unit).
pub type Hms = (u32, u32, u32, u32);

// ---------------------------------------------------------------- time of day
// fast-world-calendars time/algorithms/{benjoffe,consroe,neri}.hpp

pub fn time_benjoffe_v1(time: u32) -> Hms {
    let tmin = time / 60;
    let hour = time / 3600;
    (hour, tmin.wrapping_sub(hour.wrapping_mul(60)), time.wrapping_sub(tmin.wrapping_mul(60)), 0)
}

pub fn time_benjoffe_v1_fp(time: u32) -> Hms {
    let tmin = ((time as u64 * 71_582_789) >> 32) as u32;
    let hour = ((time as u64 * 1_193_047) >> 32) as u32;
    (hour, tmin.wrapping_sub(hour.wrapping_mul(60)), time.wrapping_sub(tmin.wrapping_mul(60)), 0)
}

pub fn time_benjoffe_v2(time: u32) -> Hms {
    let hprd = time as u64 * 1_193_047;
    let mlow = time.wrapping_mul(71_582_789);
    let hour = (hprd >> 32) as u32;
    let hlow = hprd as u32;
    let minute = ((hlow as u64 * 60) >> 32) as u32;
    let second = ((mlow as u64 * 60) >> 32) as u32;
    (hour, minute, second, 0)
}

const M_MUL64: u64 = ((1u64 << 32) / 60 + 1) << 32;
const H_MUL64: u64 = ((1u64 << 32) / 3600 + 1) << 32;

pub fn time_benjoffe_v2_64(time: u32) -> Hms {
    let hprd = time as u128 * H_MUL64 as u128;
    let mlow = (time as u64).wrapping_mul(M_MUL64);
    let hour = (hprd >> 64) as u32;
    let hlow = hprd as u64;
    let minute = ((hlow as u128 * 60) >> 64) as u32;
    let second = ((mlow as u128 * 60) >> 64) as u32;
    (hour, minute, second, 0)
}

pub fn time_benjoffe_v3(time: u32) -> Hms {
    let tmin = ((time as u64 * 71_582_789) >> 32) as u32;
    let hour = ((time as u64 * 1_193_047) >> 32) as u32;
    let second = time.wrapping_add(tmin << 2) & 63;
    let minute = tmin.wrapping_add(hour << 2) & 63;
    (hour, minute, second, 0)
}

pub fn time_benjoffe_v3b(time: u32) -> Hms {
    let hprd = time as u64 * 1_193_047;
    let mprd = time as u64 * 71_582_789;
    let hour = (hprd >> 32) as u32;
    let hlow = hprd as u32;
    let mlow = mprd as u32;
    let minute = ((hlow as u64 * 60) >> 32) as u32;
    let second = (mlow >> 26).wrapping_sub(mlow >> 30);
    (hour, minute, second, 0)
}

pub fn time_benjoffe_v3c(time: u32) -> Hms {
    let hprd = time as u64 * 1_193_047;
    let mprd = time as u64 * 71_582_789;
    let mlow = mprd as u32;
    let tmin = (mprd >> 32) as u32;
    let hour = (hprd >> 32) as u32;
    let minute = tmin.wrapping_add(hour << 2) & 63;
    let second = (mlow >> 26).wrapping_sub(mlow >> 30);
    (hour, minute, second, 0)
}

pub fn time_benjoffe_v3_64(time: u32) -> Hms {
    let tmin = ((time as u128 * M_MUL64 as u128) >> 64) as u64;
    let hour = ((time as u128 * H_MUL64 as u128) >> 64) as u32;
    let second = ((time as u64).wrapping_add(tmin << 2) & 63) as u32;
    let minute = (tmin.wrapping_add((hour << 2) as u64) & 63) as u32;
    (hour, minute, second, 0)
}

pub fn time_benjoffe_v3_64b(time: u32) -> Hms {
    let mprd = time as u128 * M_MUL64 as u128;
    let hour = ((time as u128 * H_MUL64 as u128) >> 64) as u32;
    let tmin = (mprd >> 64) as u64;
    let mlow = mprd as u64;
    let second = (mlow >> 58).wrapping_sub(mlow >> 62) as u32;
    let minute = (tmin.wrapping_add((hour << 2) as u64) & 63) as u32;
    (hour, minute, second, 0)
}

pub fn time_benjoffe_v4(time: u32) -> Hms {
    let hour = time.wrapping_mul(37_283) >> 27;
    let tsec = time.wrapping_sub(hour.wrapping_mul(3600));
    let mins = tsec.wrapping_mul(2185) >> 17;
    let secs = tsec.wrapping_sub(mins.wrapping_mul(60));
    (hour, mins, secs, 0)
}

pub fn time_benjoffe_leap0(time: u32) -> Hms {
    let is_leap = (time == 86_400) as u32;
    let (h, m, s, _) = time_benjoffe_v2(time.wrapping_sub(is_leap));
    (h, m, s.wrapping_add(is_leap), 0)
}

pub fn time_benjoffe_leap1(time: u32) -> Hms {
    let tinc = time.wrapping_add(1);
    let tmin = ((tinc as u64 * 143_163_919) >> 33) as u32;
    let hour = ((tinc as u64 * 2_386_065) >> 33) as u32;
    (hour, tmin.wrapping_sub(hour.wrapping_mul(60)), time.wrapping_sub(tmin.wrapping_mul(60)), 0)
}

pub fn time_benjoffe_leap2(time: u32) -> Hms {
    let tmin = ((time as u64 * 71_582_788 + 0x59F0) >> 32) as u32;
    let hour = ((time as u64 * 1_193_046 + 0x9C00) >> 32) as u32;
    (hour, tmin.wrapping_sub(hour.wrapping_mul(60)), time.wrapping_sub(tmin.wrapping_mul(60)), 0)
}

pub fn time_benjoffe_ds1(time: u32) -> Hms {
    let tmin = ((time as u64 * 7_158_279) >> 32) as u32;
    let hour = ((time as u64 * 477_219) >> 34) as u32;
    let secs = ((time as u64 * 429_496_730) >> 32) as u32;
    (hour, tmin.wrapping_sub(hour.wrapping_mul(60)), secs.wrapping_sub(tmin.wrapping_mul(60)), time.wrapping_sub(secs.wrapping_mul(10)))
}

pub fn time_benjoffe_cs1(time: u32) -> Hms {
    let tmin = ((time as u64 * 11_453_247) >> 36) as u32;
    let hour = ((time as u64 * 3_054_199) >> 40) as u32;
    let secs = ((time as u64 * 42_949_673) >> 32) as u32;
    (hour, tmin.wrapping_sub(hour.wrapping_mul(60)), secs.wrapping_sub(tmin.wrapping_mul(60)), time.wrapping_sub(secs.wrapping_mul(100)))
}

pub fn time_benjoffe_cs2(t_centi: u32) -> Hms {
    // `t_centi * 42949673ll` is a signed 64-bit product (no overflow for u32 input).
    let wide = t_centi as i64 * 42_949_673;
    let time = (wide >> 32) as u64;
    let milli = (((wide as u32) as i64 * 100) >> 32) as u32;
    let prd0 = 1_193_047u64.wrapping_mul(time);
    let prd1 = 71_582_789u64.wrapping_mul(time);
    let hour = (prd0 >> 32) as u32;
    let minute = (((prd0 as u32) as i64 * 60) >> 32) as u32;
    let second = (((prd1 as u32) as i64 * 60) >> 32) as u32;
    (hour, minute, second, milli)
}

pub fn time_benjoffe_ms1(t_milli: u32) -> Hms {
    let time = (t_milli / 1000) as u64;
    let milli = t_milli % 1000;
    let tmin = ((time * 71_582_789) >> 32) as u32;
    let hour = ((time * 1_193_047) >> 32) as u32;
    let second = (time.wrapping_add((tmin << 2) as u64) & 63) as u32;
    let minute = tmin.wrapping_add(hour << 2) & 63;
    (hour, minute, second, milli)
}

pub fn time_benjoffe_ms2(t_milli: u32) -> Hms {
    let time = ((t_milli as u64 * 274_877_907) >> 38) as u32;
    let tmin = ((t_milli as u64 * 1_172_812_403) >> 46) as u32;
    let hour = ((t_milli as u64 * 2_501_999_793) >> 53) as u32;
    (hour, tmin.wrapping_sub(hour.wrapping_mul(60)), time.wrapping_sub(tmin.wrapping_mul(60)), t_milli.wrapping_sub(time.wrapping_mul(1000)))
}

pub fn time_consroe_1(time: u32) -> Hms {
    const MUL_H: u64 = (1u64 << 32) / 3600 + 1;
    const MUL_M: u64 = (1u64 << 25) / 60 + 1;
    const MUL: u64 = (MUL_H << 32) + MUL_M;
    let prd = time as u128 * MUL as u128;
    let lo = prd as u64;
    let hi = (prd >> 64) as u64;
    let tmin = lo >> 25;
    let hour = hi as u32;
    let minute = (tmin.wrapping_add(4u32.wrapping_mul(hour) as u64) % 64) as u32;
    let second = ((time as u64).wrapping_add(4u64.wrapping_mul(tmin)) % 64) as u32;
    (hour, minute, second, 0)
}

pub fn time_consroe_2(time: u32) -> Hms {
    const MUL_H: u64 = (1u64 << 33) / 3600 + 1;
    const MUL_M: u64 = (1u64 << 32) / 60 + 1;
    const MUL: u64 = (MUL_H << 42) + MUL_M;
    let prd = time as u128 * MUL as u128;
    let lo = prd as u64;
    let hi = (prd >> 64) as u64;
    let tmin = lo >> 32;
    let hour = (hi >> 11) as u32;
    let minute = (tmin.wrapping_add(4u32.wrapping_mul(hour) as u64) % 64) as u32;
    let second = ((time as u64).wrapping_add(4u64.wrapping_mul(tmin)) % 64) as u32;
    (hour, minute, second, 0)
}

pub fn time_neri(t: u32) -> Hms {
    let prd = 71_582_789u64 * t as u64;
    let mins = (prd >> 32) as u32;
    let ss = (prd as u32) / 71_582_789;
    let prd2 = 71_582_789u64 * mins as u64;
    let hh = (prd2 >> 32) as u32;
    let mm = (prd2 as u32) / 71_582_789;
    (hh, mm, ss, 0)
}

pub fn time_neri_fp(t: u32) -> Hms {
    let prd = 71_582_789u64 * t as u64;
    let mins = (prd >> 32) as u32;
    let ss = (((prd as u32) as u64 * 4_026_531_799) >> 58) as u32;
    let prd2 = 71_582_789u64 * mins as u64;
    let hh = (prd2 >> 32) as u32;
    let mm = (((prd2 as u32) as u64 * 4_026_531_799) >> 58) as u32;
    (hh, mm, ss, 0)
}

/// Seconds -> (h, m, s) from `time` the way ns1/ns4/ns5/ns6 finish (`prd0`, `prd1`).
fn hms_from_secs_ns(time: u64) -> (u32, u32, u32) {
    let prd0 = 1_193_047u64.wrapping_mul(time);
    let prd1 = 71_582_789u64.wrapping_mul(time);
    let hour = (prd0 >> 32) as u32;
    let minute = (((prd0 as u32) as i64 * 60) >> 32) as u32;
    let second = (((prd1 as u32) as i64 * 60) >> 32) as u32;
    (hour, minute, second)
}

pub fn time_benjoffe_ns1(t_nano: u64) -> Hms {
    let time = (t_nano / 1_000_000_000) as u32;
    let nano = (t_nano % 1_000_000_000) as u32;
    let (h, m, s) = hms_from_secs_ns(time as u64);
    (h, m, s, nano)
}

pub fn time_benjoffe_ns2(t_nano: u64) -> Hms {
    let tmin = (t_nano / 60_000_000_000) as u32;
    let hour = (t_nano / 3_600_000_000_000) as u32;
    let time = (t_nano / 1_000_000_000) as u32;
    let nano = t_nano.wrapping_sub(time.wrapping_mul(1_000_000_000) as u64) as u32;
    (hour, tmin.wrapping_sub(hour.wrapping_mul(60)), time.wrapping_sub(tmin.wrapping_mul(60)), nano)
}

pub fn time_benjoffe_ns3(t_nano: u64) -> Hms {
    const S: u64 = u64::MAX / (1_000_000_000 >> 9) + 1;
    const M: u64 = u64::MAX / (60_000_000_000 >> 11) + 1;
    const H: u64 = u64::MAX / (3_600_000_000_000 >> 13) + 1;
    let time = (((t_nano >> 9) as u128 * S as u128) >> 64) as u32;
    let tmin = (((t_nano >> 11) as u128 * M as u128) >> 64) as u32;
    let hour = (((t_nano >> 13) as u128 * H as u128) >> 64) as u32;
    let nano = t_nano.wrapping_sub(time.wrapping_mul(1_000_000_000) as u64) as u32;
    (hour, tmin.wrapping_sub(hour.wrapping_mul(60)), time.wrapping_sub(tmin.wrapping_mul(60)), nano)
}

pub fn time_benjoffe_ns4(t_nano: u64) -> Hms {
    const M: u64 = u64::MAX / (1_000_000_000 >> 9) + 1;
    let low = t_nano >> 9;
    let time = ((low as u128 * M as u128) >> 64) as u64;
    let nano = t_nano.wrapping_sub(time.wrapping_mul(1_000_000_000)) as u32;
    let (h, m, s) = hms_from_secs_ns(time);
    (h, m, s, nano)
}

pub fn time_benjoffe_ns5(t_nano: u64) -> Hms {
    let low = t_nano >> 9;
    let time = (low.wrapping_mul(2199).wrapping_add(low.wrapping_mul(99_881_871) >> 32) >> 32) as u32;
    let nano = t_nano.wrapping_sub((time as u64).wrapping_mul(1_000_000_000)) as u32;
    let (h, m, s) = hms_from_secs_ns(time as u64);
    (h, m, s, nano)
}

pub fn time_benjoffe_ns6(t_nano: u64) -> Hms {
    let low = t_nano >> 9;
    let time = (low.wrapping_mul(36_028_797).wrapping_add(low.wrapping_mul(39) >> 11) >> 46) as u32;
    let nano = t_nano.wrapping_sub((time as u64).wrapping_mul(1_000_000_000)) as u32;
    let (h, m, s) = hms_from_secs_ns(time as u64);
    (h, m, s, nano)
}

/// The quotients a nanosecond function computes from `t` (`time` ~ t/1e9, `tmin` ~
/// t/6e10, `hour` ~ t/3.6e12), in exact integer arithmetic before any cast to `u32`,
/// and whether the function's own `u64` arithmetic wrapped on the way (`PROOF.md`
/// section 10). Each quotient is a non-decreasing function of `t`, and so is every
/// product whose wrap is reported, so "no wrap at t" implies "no wrap below t".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NsQuot {
    pub time: u128,
    pub tmin: Option<u128>,
    pub hour: Option<u128>,
    pub wraps: bool,
}

const fn exact_ns(t: u64) -> NsQuot {
    NsQuot { time: t as u128 / 1_000_000_000, tmin: None, hour: None, wraps: false }
}

pub fn quot_ns1(t: u64) -> NsQuot {
    exact_ns(t)
}

pub fn quot_ns2(t: u64) -> NsQuot {
    let t = t as u128;
    NsQuot { time: t / 1_000_000_000, tmin: Some(t / 60_000_000_000), hour: Some(t / 3_600_000_000_000), wraps: false }
}

pub fn quot_ns3(t: u64) -> NsQuot {
    const S: u128 = (u64::MAX / (1_000_000_000 >> 9) + 1) as u128;
    const M: u128 = (u64::MAX / (60_000_000_000 >> 11) + 1) as u128;
    const H: u128 = (u64::MAX / (3_600_000_000_000 >> 13) + 1) as u128;
    let t = t as u128;
    NsQuot { time: ((t >> 9) * S) >> 64, tmin: Some(((t >> 11) * M) >> 64), hour: Some(((t >> 13) * H) >> 64), wraps: false }
}

pub fn quot_ns4(t: u64) -> NsQuot {
    const M: u128 = (u64::MAX / (1_000_000_000 >> 9) + 1) as u128;
    NsQuot { time: (((t >> 9) as u128) * M) >> 64, tmin: None, hour: None, wraps: false }
}

/// `((low*a + ((low*b) >> s)) >> r)` with `low = t >> 9`, exactly, and whether `u64` wraps.
const fn mul_add_shift(t: u64, a: u128, b: u128, s: u32, r: u32) -> NsQuot {
    let low = (t >> 9) as u128;
    let pb = low * b;
    let sum = low * a + (pb >> s);
    let lim = 1u128 << 64;
    NsQuot { time: sum >> r, tmin: None, hour: None, wraps: pb >= lim || low * a >= lim || sum >= lim }
}

pub fn quot_ns5(t: u64) -> NsQuot {
    mul_add_shift(t, 2199, 99_881_871, 32, 32)
}

pub fn quot_ns6(t: u64) -> NsQuot {
    mul_add_shift(t, 36_028_797, 39, 11, 46)
}

/// `time_ref`/`time_ref_frac` of `time_test.cpp`: `scale` sub-units per second.
pub fn time_ref(t: u64, scale: u64) -> Hms {
    let s = t / scale;
    ((s / 3600) as u32, (s % 3600 / 60) as u32, (s % 60) as u32, (t % scale) as u32)
}

/// `time_ref_leap` of `time_test.cpp`: 86400 is 23:59:60, 86401 is deliberately invalid.
pub fn time_ref_leap(t: u64) -> Hms {
    match t {
        86_400 => (23, 59, 60, 0),
        86_401 => (0, 0, 0, 0),
        _ => time_ref(t, 1),
    }
}

// ---------------------------------------------------------------- safe date (32-bit)
// fast-date-benchmarks algorithms/benjoffe_article_2.hpp, benjoffe_article_2_l1.hpp,
// benjoffe_fast32_v1_wide.hpp

pub fn article2_to_date(day_number: i32) -> (i32, u32, u32) {
    const K: u32 = (719_162 + 306 - 3845 - 146_097 * 4) * 4 + 3;
    const L: u32 = 14_695 * 400;
    const SHIFT_0: u32 = 7 * 146_097;
    const SHIFT_1: u32 = 7 * 400;
    let d0 = (day_number as u32).wrapping_add(2_147_483_648);
    let bucket = d0 >> 20;
    let days = d0.wrapping_sub(SHIFT_0.wrapping_mul(bucket));
    let qds = days.wrapping_mul(4).wrapping_add(K);
    let cen = qds / 146_097;
    let jul = qds.wrapping_sub(cen & !3).wrapping_add(cen.wrapping_mul(4));
    let yrs = jul / 1461;
    let rem = jul % 1461 / 4;
    let n = rem.wrapping_mul(2141).wrapping_add(197_913);
    let m = n / 65_536;
    let d = n % 65_536 / 2141;
    let bump = (rem >= 306) as u32;
    let day = d + 1;
    let month = if bump == 1 { m.wrapping_sub(12) } else { m };
    let year = yrs.wrapping_add(bucket.wrapping_mul(SHIFT_1)).wrapping_add(bump).wrapping_sub(L) as i32;
    (year, month, day)
}

/// `to_rata_die` shared by article_2, article_2_l1 and fast32_v1_wide.
pub fn article2_to_rata_die(year: i32, month: u32, day: u32) -> i32 {
    let bump = (month <= 2) as u32;
    let yrs = (year.wrapping_add(5_880_000) as u32).wrapping_sub(bump);
    let cen = yrs / 100;
    let shift: i32 = if bump == 1 { 8829 } else { -2919 };
    let year_days = yrs.wrapping_mul(365).wrapping_add(yrs / 4).wrapping_sub(cen).wrapping_add(cen / 4);
    let month_days = (979i32.wrapping_mul(month as i32).wrapping_add(shift) as u32) / 32;
    year_days.wrapping_add(month_days).wrapping_add(day).wrapping_sub(2_148_345_369) as i32
}

pub fn article2_l1_to_date(day_number: i32) -> (i32, u32, u32) {
    const OFFSETS: [i32; 16] = [
        719_468,
        -536_040_910,
        -1_072_801_288,
        -1_609_561_666,
        -2_147_206_316,
        1_611_000_602,
        1_074_240_224,
        537_479_846,
        0,
        -1_469_600,
        -2_939_200,
        -4_408_800,
        5_878_400,
        4_408_800,
        2_939_200,
        1_469_600,
    ];
    let uday = day_number as u32;
    let bucket = (uday >> 29) as usize;
    let d_off = OFFSETS[bucket] as u32;
    let y_off = OFFSETS[bucket + 8] as u32;
    let days = (day_number as u32).wrapping_add(d_off);
    let qds = days.wrapping_mul(4).wrapping_add(3);
    let cen = qds / 146_097;
    let jul = qds.wrapping_sub(cen & !3).wrapping_add(cen.wrapping_mul(4));
    let yrs = jul / 1461;
    let rem = jul % 1461 / 4;
    let n = rem.wrapping_mul(2141).wrapping_add(197_913);
    let m = n / 65_536;
    let d = n % 65_536 / 2141;
    let bump = (rem >= 306) as u32;
    let month = if bump == 1 { m.wrapping_sub(12) } else { m };
    let year = yrs.wrapping_sub(y_off).wrapping_add(bump) as i32;
    (year, month, d + 1)
}

/// `benjoffe_fast32_v1_wide::to_date`; `arm` selects the `IS_ARM` branch.
pub fn fast32_v1_wide_to_date(day_number: i32, arm: bool) -> (i32, u32, u32) {
    const D_SHIFT: u32 = 146_097 * 6 - 719_162 - 307 + 3845;
    const Y_SHIFT: u32 = 14_693 * 400 + 1;
    const BUCK_Y: u32 = 400;
    const BUCK_D: u32 = 146_097;
    const C1: u32 = 3_853_261_555;
    const C2: u32 = 3_010_298_776;
    const C3: u32 = 2_006_057;
    let d0 = (day_number as u32).wrapping_add(2_147_483_648);
    let bucket = d0 >> 17;
    let rev = bucket.wrapping_mul(BUCK_D).wrapping_sub(d0).wrapping_add(D_SHIFT);
    let cen = ((rev as u64 * C1 as u64) >> 47) as u32;
    let jul = rev.wrapping_add(cen).wrapping_sub(cen / 4);
    let yrs = ((jul as u64 * C2 as u64) >> 40) as u32;
    let rem = jul.wrapping_sub(yrs.wrapping_mul(1461) / 4);
    let (shift, mut bump) = if arm {
        (979_360u32, 0u32)
    } else {
        let bump = (rem <= 59) as u32;
        (if bump == 1 { 192_928 } else { 979_360 }, bump)
    };
    let n = shift.wrapping_sub(rem.wrapping_mul(2141));
    let m = n / 65_536;
    let d = (((n % 65_536) as u64 * C3 as u64) >> 32) as u32;
    let month = if arm {
        bump = (m > 12) as u32;
        if bump == 1 { m.wrapping_sub(12) } else { m }
    } else {
        m
    };
    let year = BUCK_Y.wrapping_mul(bucket).wrapping_sub(Y_SHIFT).wrapping_sub(yrs).wrapping_add(bump) as i32;
    (year, month, d + 1)
}
