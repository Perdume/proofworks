//! Real yyjson 0.13.0 and yy_double.c (compiled from the pinned sources)
//! against floatproof's yy models and certificates.
//!
//!   floatproof-harness-c table          both C pow10 tables == the model's table
//!   floatproof-harness-c cert DIR       every value the yy certificates name (S, K first, I lines):
//!                                       C == model exactly, C == certified digits, writer text too
//!   floatproof-harness-c random N       N seeded random f64 bit patterns through both C versions
//!   floatproof-harness-c f32            every positive finite f32 through yyjson's f32 path

use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use floatproof::reference::Decimal;
use floatproof::yy::{Table, Target, to_decimal_with};

unsafe extern "C" {
    fn fp_yyjson_f64(raw: u64, sig: *mut u64, exp: *mut i32);
    fn fp_yyjson_f32(raw: u32, sig: *mut u32, exp: *mut i32);
    fn fp_yyjson_write_f64(raw: u64, buf: *mut u8) -> usize;
    fn fp_yyjson_write_f32(raw: u32, buf: *mut u8) -> usize;
    fn fp_yyjson_pow10_table() -> *const u64;
    fn fp_yyjson_pow10_table_len() -> usize;
    fn fp_yy_f64(raw: u64, sig: *mut u64, exp: *mut i32);
    fn fp_yy_write_f64(raw: u64, buf: *mut u8) -> usize;
    fn fp_yy_pow10_table() -> *const u64;
}

/// The C conversion's raw (sig_dec, exp_dec) for a positive finite nonzero input.
fn c_dec(target: Target, bits: u64) -> (u64, i32) {
    let (mut s, mut e) = (0u64, 0i32);
    // SAFETY: the wrappers only write through the two out-pointers.
    unsafe {
        match target {
            Target::YyjsonF64 => fp_yyjson_f64(bits, &mut s, &mut e),
            Target::YyF64 => fp_yy_f64(bits, &mut s, &mut e),
            Target::YyjsonF32 => {
                let mut s32 = 0u32;
                fp_yyjson_f32(bits as u32, &mut s32, &mut e);
                s = s32 as u64;
            }
        }
    }
    (s, e)
}

/// The JSON writer's text for any bit pattern.
fn c_text(target: Target, bits: u64) -> String {
    let mut buf = [0u8; 64];
    // SAFETY: the writers need at most 40 bytes.
    let n = unsafe {
        match target {
            Target::YyjsonF64 => fp_yyjson_write_f64(bits, buf.as_mut_ptr()),
            Target::YyF64 => fp_yy_write_f64(bits, buf.as_mut_ptr()),
            Target::YyjsonF32 => fp_yyjson_write_f32(bits as u32, buf.as_mut_ptr()),
        }
    };
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

/// Significant digits and exponent of a writer's text ("-1.25e-7", "100.0", "0.001").
fn parse_text(t: &str) -> Option<(bool, Decimal)> {
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t),
    };
    let (mant, exp) = match t.split_once('e') {
        Some((m, e)) => (m, e.parse::<i32>().ok()?),
        None => (t, 0),
    };
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    let all: String = format!("{int}{frac}");
    if all.is_empty() || !all.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Leading zeros carry no digits; trailing zeros move into the exponent.
    let core = all.trim_start_matches('0');
    let trimmed = core.trim_end_matches('0');
    let exp = exp - frac.len() as i32 + (core.len() - trimmed.len()) as i32;
    if trimmed.is_empty() {
        return Some((neg, Decimal { digits: 0, exp: 0 }));
    }
    if trimmed.len() > 19 {
        return None;
    }
    Some((
        neg,
        Decimal {
            digits: trimmed.parse().ok()?,
            exp,
        },
    ))
}

fn model(table: &Table, target: Target, bits: u64) -> (u64, i32) {
    to_decimal_with(&|e| table.get(e), target, bits)
}

/// One input: C == model exactly; C (normalized) == `want` if given; the
/// writer prints the same digits and the text parses back to the input.
fn check_one(table: &Table, target: Target, bits: u64, want: Option<Decimal>, bad: &AtomicU64) {
    let c = c_dec(target, bits);
    let m = model(table, target, bits);
    let got = Decimal {
        digits: c.0,
        exp: c.1,
    }
    .normalized();
    let text = c_text(target, bits);
    let parsed = parse_text(&text);
    let back_ok = if target.is_f32() {
        text.parse::<f32>()
            .map(|f| f.to_bits() as u64 == bits)
            .unwrap_or(false)
    } else {
        text.parse::<f64>()
            .map(|f| f.to_bits() == bits)
            .unwrap_or(false)
    };
    let ok = c == m && want.is_none_or(|w| w == got) && parsed == Some((false, got)) && back_ok;
    if !ok && bad.fetch_add(1, Ordering::Relaxed) < 10 {
        println!(
            "  MISMATCH {} {bits:#x}: C {c:?} model {m:?} want {want:?} text {text:?}",
            target.name()
        );
    }
}

fn table_gate() -> bool {
    let t = Table::new();
    // SAFETY: both tables are static arrays of the reported length.
    let (yyjson, yy) = unsafe {
        let n = fp_yyjson_pow10_table_len();
        (
            std::slice::from_raw_parts(fp_yyjson_pow10_table(), n),
            std::slice::from_raw_parts(fp_yy_pow10_table(), n),
        )
    };
    let mut bad = 0;
    for (i, e10) in (-343..=324).enumerate() {
        let (hi, lo) = t.get(e10);
        if yyjson[2 * i] != hi || yyjson[2 * i + 1] != lo || yy[2 * i] != hi || yy[2 * i + 1] != lo
        {
            bad += 1;
        }
    }
    println!(
        "table: {} entries of pow10_sig_table (yyjson.c and yy_double.c) vs the model's table: {bad} differences",
        yyjson.len() / 2
    );
    bad == 0 && yyjson.len() == 2 * 668
}

fn cert_gate(dir: &str) -> bool {
    let table = Table::new();
    let mut ok = true;
    for target in Target::ALL {
        let path = format!("{dir}/{}.cert", target.name());
        let text = std::fs::read_to_string(&path).expect("read certificate");
        let sb = target.sig_bits();
        let bad = AtomicU64::new(0);
        let mut n = 0u64;
        let t0 = Instant::now();
        for line in text.lines() {
            let f: Vec<&str> = line.split(' ').collect();
            let bits_of = |tag: &str, sig: u64| -> u64 {
                if tag == "sub" {
                    sig
                } else {
                    (tag.parse::<u64>().unwrap() << sb) | (sig - (1 << sb))
                }
            };
            let dec = |s: &str| -> Decimal {
                let (d, e) = s.split_once('e').unwrap();
                Decimal {
                    digits: d.parse().unwrap(),
                    exp: e.parse().unwrap(),
                }
            };
            match f[0] {
                "S" => {
                    let sig = u64::from_str_radix(f[2].trim_start_matches("0x"), 16).unwrap();
                    check_one(&table, target, bits_of(f[1], sig), Some(dec(f[3])), &bad);
                    n += 1;
                }
                "K" => {
                    let first = u64::from_str_radix(f[3].trim_start_matches("first="), 16).unwrap();
                    check_one(&table, target, bits_of(f[1], first), None, &bad);
                    n += 1;
                }
                "I" => {
                    let raw: u64 = f[1].parse().unwrap();
                    check_one(&table, target, raw << sb, Some(dec(f[2])), &bad);
                    n += 1;
                }
                _ => {}
            }
        }
        let b = bad.load(Ordering::Relaxed);
        println!(
            "cert {}: {n} named values (S, K first, I): real C == model, C == certified digits, writer text parses back: {b} mismatches ({:.1}s)",
            target.name(),
            t0.elapsed().as_secs_f64()
        );
        ok &= b == 0;
    }
    ok
}

fn random_gate(count: u64) -> bool {
    let table = Table::new();
    let bad = AtomicU64::new(0);
    let mut s = 0x5eed_f00d_cafe_1234u64;
    let mut neg_text_bad = 0u64;
    for _ in 0..count {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let bits = s & 0x7fff_ffff_ffff_ffff;
        if bits == 0 || bits >= 0x7ff0_0000_0000_0000 {
            continue;
        }
        for target in [Target::YyjsonF64, Target::YyF64] {
            check_one(&table, target, bits, None, &bad);
        }
        // The sign only adds a '-'.
        if s >> 63 == 1
            && c_text(Target::YyjsonF64, bits | 1 << 63)
                != format!("-{}", c_text(Target::YyjsonF64, bits))
        {
            neg_text_bad += 1;
        }
    }
    let b = bad.load(Ordering::Relaxed);
    println!(
        "random: {count} seeded f64 bit patterns through yyjson 0.13.0 and yy_double.c: C == model, writer parses back: {b} mismatches, {neg_text_bad} sign mismatches"
    );
    b == 0 && neg_text_bad == 0
}

fn f32_gate() -> bool {
    let table = Table::new();
    let bad = AtomicU64::new(0);
    let next = AtomicU64::new(1);
    let t0 = Instant::now();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    const END: u64 = 0x7f80_0000;
    const CHUNK: u64 = 1 << 20;
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let lo = next.fetch_add(CHUNK, Ordering::Relaxed);
                    if lo >= END {
                        break;
                    }
                    for bits in lo..(lo + CHUNK).min(END) {
                        let c = c_dec(Target::YyjsonF32, bits);
                        let m = model(&table, Target::YyjsonF32, bits);
                        if c != m && bad.fetch_add(1, Ordering::Relaxed) < 10 {
                            println!("  MISMATCH f32 {bits:#x}: C {c:?} model {m:?}");
                        }
                        // The writer on a sample (every 251st pattern): digits and round trip.
                        if bits % 251 == 0 {
                            check_one(&table, Target::YyjsonF32, bits, None, &bad);
                        }
                    }
                }
            });
        }
    });
    let b = bad.load(Ordering::Relaxed);
    println!(
        "f32: all {} positive finite nonzero f32 through yyjson 0.13.0 f32_bin_to_dec == model (writer on every 251st): {b} mismatches ({:.1}s)",
        END - 1,
        t0.elapsed().as_secs_f64()
    );
    b == 0
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ok = match args.first().map(String::as_str) {
        Some("table") => table_gate(),
        Some("cert") => cert_gate(args.get(1).map(String::as_str).unwrap_or("proofs")),
        Some("random") => random_gate(
            args.get(1)
                .and_then(|a| a.parse().ok())
                .unwrap_or(1_000_000),
        ),
        Some("f32") => f32_gate(),
        _ => {
            eprintln!("usage: floatproof-harness-c table | cert DIR | random N | f32");
            false
        }
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
