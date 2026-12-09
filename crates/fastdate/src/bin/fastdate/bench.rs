//! Throughput measurements on this machine (single thread). `--quick` is the gate
//! (smaller loops, best of 3); the full run prints the table for README.md.
use fastdate::batch;
use fastdate::civil::{civil_from_days, days_from_civil};
use fastdate::{Offset, Timestamp, httpdate, rfc3339};
use std::hint::black_box;
use std::process::ExitCode;
use std::time::Instant;

/// Howard Hinnant's civil_from_days (public domain), the usual baseline.
#[inline(never)]
fn hinnant(z: i64) -> (i64, u8, u8) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    (y + (m <= 2) as i64, m, d)
}

#[inline(never)]
fn joffe(z: i64) -> (i64, u8, u8) {
    civil_from_days(z)
}

/// Values per pass: small enough to stay in L1/L2, so the numbers measure the code
/// rather than memory bandwidth.
const WORKING_SET: usize = 8192;

/// Best per-value time over `reps` timings, each running `f` (one pass over the
/// working set) `passes` times.
fn best<F: FnMut() -> u64>(reps: usize, passes: usize, mut f: F) -> f64 {
    let mut b = f64::MAX;
    for _ in 0..reps {
        let t = Instant::now();
        for _ in 0..passes {
            black_box(f());
        }
        b = b.min(t.elapsed().as_nanos() as f64 / (passes * WORKING_SET) as f64);
    }
    b
}

pub fn run(quick: bool) -> ExitCode {
    let total: usize = if quick { 4_000_000 } else { 40_000_000 };
    let reps = if quick { 5 } else { 9 };
    let n = WORKING_SET;
    let passes = total / n;
    // log-like timestamps: 2020..2030 with a stride, plus their day numbers
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let ts: Vec<i64> = (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            1_577_836_800 + (x % 315_576_000) as i64
        })
        .collect();
    let days: Vec<i64> = ts.iter().map(|t| t.div_euclid(86_400)).collect();
    let mut rows: Vec<(&str, f64)> = vec![];

    let baseline = best(reps, passes, || days.iter().map(|&d| hinnant(black_box(d)).0 as u64).sum());
    rows.push(("civil_from_days: Hinnant (baseline)", baseline));
    rows.push(("civil_from_days: Joffe64 (proved)", best(reps, passes, || days.iter().map(|&d| joffe(black_box(d)).0 as u64).sum())));
    let ymd: Vec<(i64, u8, u8)> = days.iter().map(|&d| civil_from_days(d)).collect();
    rows.push(("days_from_civil", best(reps, passes, || ymd.iter().map(|&(y, m, d)| days_from_civil(black_box(y), m, d) as u64).sum())));
    let mut b20 = [0u8; 20];
    let fmt_utc = best(reps, passes, || {
        let mut acc = 0u64;
        for &t in &ts {
            rfc3339::format_utc_secs(black_box(t), &mut b20).unwrap();
            acc += b20[18] as u64;
        }
        acc
    });
    rows.push(("rfc3339::format_utc_secs (20 B)", fmt_utc));
    rows.push((
        "rfc3339::format nanos +05:30",
        best(reps, passes, || {
            let mut acc = 0u64;
            for &t in &ts {
                let s = rfc3339::format(Timestamp::new(black_box(t), 123_456_789).unwrap(), Offset::Fixed(330), rfc3339::Precision::Nanos).unwrap();
                acc += s.len() as u64;
            }
            acc
        }),
    ));
    let strs: Vec<[u8; 20]> = ts
        .iter()
        .map(|&t| {
            let mut b = [0u8; 20];
            rfc3339::format_utc_secs(t, &mut b).unwrap();
            b
        })
        .collect();
    let parse_utc = best(reps, passes, || strs.iter().map(|s| rfc3339::parse_timestamp(black_box(s)).unwrap().secs() as u64).sum());
    rows.push(("rfc3339::parse_timestamp (20 B)", parse_utc));
    let strs_frac: Vec<rfc3339::Rfc3339> =
        ts.iter().map(|&t| rfc3339::format(Timestamp::new(t, 123_456_789).unwrap(), Offset::Fixed(-480), rfc3339::Precision::Nanos).unwrap()).collect();
    rows.push((
        "rfc3339::parse nanos -08:00 (35 B)",
        best(reps, passes, || strs_frac.iter().map(|s| rfc3339::parse(black_box(s.as_bytes())).unwrap().nanos as u64).sum()),
    ));
    let mut b29 = [0u8; 29];
    rows.push((
        "httpdate::format (29 B)",
        best(reps, passes, || {
            let mut acc = 0u64;
            for &t in &ts {
                httpdate::format(black_box(t), &mut b29).unwrap();
                acc += b29[24] as u64;
            }
            acc
        }),
    ));
    let hstrs: Vec<[u8; 29]> = ts
        .iter()
        .map(|&t| {
            let mut b = [0u8; 29];
            httpdate::format(t, &mut b).unwrap();
            b
        })
        .collect();
    rows.push((
        "httpdate::parse_imf_fixdate",
        best(reps, passes, || hstrs.iter().map(|s| httpdate::parse_imf_fixdate(black_box(s)).unwrap().hour as u64).sum()),
    ));
    let mut out = vec![0u8; 20 * n];
    let batch_scalar = best(reps, passes, || {
        batch::format_rfc3339_utc_scalar(black_box(&ts), &mut out).unwrap();
        out[n] as u64
    });
    rows.push(("batch::format_rfc3339_utc (scalar loop)", batch_scalar));
    let batch_best = best(reps, passes, || {
        batch::format_rfc3339_utc(black_box(&ts), &mut out).unwrap();
        out[n] as u64
    });
    rows.push((batch::kernel_name(), batch_best));

    println!("fastdate bench: {total} values per timing ({n}-value working set), best of {reps}, ns per value");
    for (name, v) in &rows {
        println!("  {name:<44} {v:>7.2}");
    }
    let speedup = batch_scalar / batch_best;
    println!("  batch speedup over the scalar batch loop: {speedup:.2}x ({:.2}x over format_utc_secs)", fmt_utc / batch_best);
    if quick {
        // Gates are ratios to the Hinnant baseline timed in the same run, so they
        // hold on any machine: absolute floors (8 ns / 14 ns, set on a 4 vCPU
        // 2.3 GHz Xeon where the baseline is ~5.9 ns) failed on GitHub runners
        // that are ~1.45x slower across the board, baseline included. The
        // ratios keep the old headroom: format 0.61x and parse 1.72x on the
        // Xeon, 0.62x and 1.70-1.76x on the runners. The SIMD threshold depends
        // on the kernel the CPU (or FASTDATE_SIMD) selects.
        let kernel = batch::kernel_name();
        let (min_speedup, label) = if kernel.contains("AVX-512") {
            (1.8, "batch AVX-512 >= 1.8x scalar batch")
        } else if kernel.contains("AVX2") {
            (1.3, "batch AVX2 >= 1.3x scalar batch")
        } else {
            (0.0, "batch (no SIMD on this CPU)")
        };
        println!(
            "  relative to the Hinnant baseline: format {:.2}x, parse {:.2}x",
            fmt_utc / baseline,
            parse_utc / baseline
        );
        let checks = [
            ("scalar RFC 3339 format <= 1.35x baseline", fmt_utc <= 1.35 * baseline),
            ("RFC 3339 parse (20 B) <= 2.4x baseline", parse_utc <= 2.4 * baseline),
            (label, speedup >= min_speedup),
        ];
        let mut ok = true;
        for (name, pass) in checks {
            println!("  gate: {name}: {}", if pass { "ok" } else { "FAIL" });
            ok &= pass;
        }
        if !ok {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
