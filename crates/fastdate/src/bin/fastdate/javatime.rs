//! OP-10, Java part: the java.time certificate, its mutants, and the model side of
//! the comparison with a real JDK (research/fastdate/javatime/Harness.java).

use fastdate::gotime_proof::{Calendar, SplitMix};
use fastdate::javatime::{self, JAVA, LeapRule};
use fastdate::javatime_proof::{self, MUTANT_NAMES};
use fastdate::sha256::{self, Sha256};
use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::time::Instant;

fn fields(s: &str) -> Vec<(&str, &str)> {
    s.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(|l| l.split_once(" = ").map(|(k, v)| (k.trim(), v.trim()))).collect()
}

pub fn gen_cert() -> ExitCode {
    let t = Instant::now();
    let d = javatime_proof::derive(&JAVA, &Calendar::new(), false);
    print!("{}", d.text());
    for m in &d.mismatches {
        eprintln!("javatime-cert: {m}");
    }
    eprintln!("javatime-cert: {} evaluations, {} mismatches, {:.2} s", d.evaluations, d.mismatches.len(), t.elapsed().as_secs_f64());
    if d.mismatches.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

pub fn check_cert(path: &str) -> ExitCode {
    let file = match std::fs::read_to_string(path) {
        Ok(f) => f,
        Err(e) => crate::cli::fatal(format_args!("check-javatime: {path}: {e}")),
    };
    let t = Instant::now();
    let d = javatime_proof::derive(&JAVA, &Calendar::new(), false);
    let text = d.text();
    let (want, got) = (fields(&file), fields(&text));
    let mut ok = want == got;
    for (w, g) in want.iter().zip(got.iter()) {
        if w != g {
            eprintln!("check-javatime: certificate says {} = {}, derived {} = {}", w.0, w.1, g.0, g.1);
        }
    }
    for m in &d.mismatches {
        eprintln!("check-javatime: {m}");
        ok = false;
    }
    for (k, v) in [("j1_mismatches", "0"), ("j2_mismatches", "0"), ("side_conditions", "ok")] {
        if d.get(k) != Some(v) {
            eprintln!("check-javatime: {k} = {:?}", d.get(k));
            ok = false;
        }
    }
    println!(
        "check-javatime: {} evaluations (ofEpochDay on 146097 residues, toEpochDay on 146097 dates x 2 signs x 2 leap tests): {} mismatches, certificate {}, {:.2} s: {}",
        d.evaluations,
        d.mismatches.len(),
        if want == got { "matches" } else { "DIFFERS" },
        t.elapsed().as_secs_f64(),
        if ok { "PROVED" } else { "FAILED" }
    );
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

pub fn mutants() -> ExitCode {
    let t = Instant::now();
    let cal = Calendar::new();
    let (mut caught, mut n) = (0, 0);
    for name in MUTANT_NAMES {
        for delta in [-1i64, 1] {
            let d = javatime_proof::derive(&javatime_proof::mutate(name, delta), &cal, true);
            n += 1;
            let verdict = match d.mismatches.first() {
                Some(m) => {
                    caught += 1;
                    format!("counterexample  {m}")
                }
                None if d.get("side_conditions") != Some("ok") => {
                    format!("no counterexample, side conditions fail: {}", d.get("side_conditions").unwrap_or("?").trim_start_matches("FAILED: "))
                }
                None => String::from("equivalent on the whole domain"),
            };
            println!("{name} {delta:+}: {verdict}");
        }
    }
    eprintln!("javatime-mutants: {caught} of {n} mutants give a counterexample, {:.1} s", t.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}

/// `javatime-exhaustive LO HI`: every epoch day in LO..=HI against a stepped calendar.
pub fn exhaustive(args: &[String]) -> ExitCode {
    let n = |i: usize| args.get(i).and_then(|s| s.parse::<i64>().ok());
    let (Some(lo), Some(hi)) = (n(0), n(1)) else {
        crate::cli::usage_error("javatime-exhaustive needs LO HI");
    };
    if lo > hi || lo < JAVA.epoch_day_min || hi > JAVA.epoch_day_max {
        crate::cli::usage_error(format_args!("javatime-exhaustive: need {} <= LO <= HI <= {}", JAVA.epoch_day_min, JAVA.epoch_day_max));
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let t = Instant::now();
    let (count, bad) = javatime_proof::exhaustive(&Calendar::new(), lo, hi, threads);
    println!(
        "javatime-exhaustive: epochDay {lo}..={hi}: {count} days of ofEpochDay and toEpochDay (both leap tests) against a stepped calendar, {bad} mismatches, {:.1} s on {threads} threads",
        t.elapsed().as_secs_f64()
    );
    if bad == 0 && count == (hi - lo + 1) as u64 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Harness cases: `E epochDay`, `T year month day`, `L year`.
fn run(line: &str, rule: LeapRule) -> Option<String> {
    let w: Vec<&str> = line.split_whitespace().collect();
    let n = |i: usize| w.get(i).and_then(|s| s.parse::<i64>().ok());
    let c = &JAVA;
    match (w.first().copied(), w.len()) {
        (Some("E"), 2) => {
            let e = n(1)?;
            Some(match javatime::of_epoch_day(c, e) {
                Some((y, m, d)) => format!("E {e} -> {y} {m} {d}"),
                None => format!("E {e} -> ERR"),
            })
        }
        (Some("T"), 4) => {
            let (y, m, d) = (n(1)?, n(2)?, n(3)?);
            // the harness passes ints; the cases stay inside int
            Some(match javatime::of(c, rule, y, m, d) {
                Some(dt) => format!("T {y} {m} {d} -> {}", javatime::to_epoch_day(c, rule, dt)),
                None => format!("T {y} {m} {d} -> ERR"),
            })
        }
        (Some("L"), 2) => {
            let y = n(1)?;
            Some(format!("L {y} -> {}", javatime::is_leap(rule, y) as u8))
        }
        _ => None,
    }
}

/// The random cases; Harness.java generates the same.
pub fn random_case(r: &mut SplitMix) -> String {
    let (a, b, c) = (r.next(), r.next(), r.next());
    let (emin, emax) = (JAVA.epoch_day_min, JAVA.epoch_day_max);
    match a % 3 {
        0 => {
            let e = match (a >> 8) % 6 {
                0 => b as i64,
                1 => emin + ((b as i64) >> 40),
                2 => emax + ((b as i64) >> 40),
                3 => (b as i64) >> 25,
                4 => (b as i64) >> 44,
                _ => emin + (b % (emax - emin + 1) as u64) as i64,
            };
            format!("E {e}")
        }
        1 => {
            let y = match (a >> 8) % 5 {
                0 => ((b >> 32) as i32) as i64,
                1 => -999_999_999 + (b % 1000) as i64 - 1,
                2 => 999_999_999 - (b % 1000) as i64 + 1,
                3 => (b as i64) % 1_000_000_000,
                _ => (b as i64) >> 50,
            };
            let (mut m, d) = (1 + (c % 12) as i64, 1 + ((c >> 8) % 31) as i64);
            if (a >> 16) % 16 == 0 {
                m = (c % 15) as i64 - 1;
            }
            format!("T {y} {m} {d}")
        }
        _ => format!("L {}", b as i64),
    }
}

fn rule_arg(args: &[String]) -> LeapRule {
    if args.iter().any(|a| a == "--jdk21") { LeapRule::Textbook } else { LeapRule::Mask16 }
}

/// `javatime-model random N SEED [--jdk21] [--print]` or `javatime-model lines FILE [--jdk21]`.
pub fn model(args: &[String]) -> ExitCode {
    let rule = rule_arg(args);
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    match args.first().map(String::as_str) {
        Some("random") => {
            let n: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10_000_000);
            let seed: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            let print = args.iter().any(|a| a == "--print");
            let mut r = SplitMix(seed);
            let mut h = Sha256::new();
            for _ in 0..n {
                let line = run(&random_case(&mut r), rule).expect("generated case");
                h.update(line.as_bytes());
                h.update(b"\n");
                if print {
                    writeln!(out, "{line}").ok();
                }
            }
            let mut hex = [0u8; 64];
            writeln!(out, "cases {n} seed {seed} sha256 {}", sha256::hex(&h.finish(), &mut hex)).ok();
        }
        Some("lines") => {
            let path = args.get(1).map(String::as_str).unwrap_or("-");
            let f = match std::fs::File::open(path) {
                Ok(f) => f,
                Err(e) => crate::cli::fatal(format_args!("javatime-model: {path}: {e}")),
            };
            for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
                if line.trim().is_empty() || line.starts_with('#') {
                    continue;
                }
                match run(&line, rule) {
                    Some(s) => writeln!(out, "{s}").ok(),
                    None => crate::cli::fatal(format_args!("javatime-model: cannot parse {line:?}")),
                };
            }
        }
        _ => crate::cli::usage_error("javatime-model needs 'random N SEED' or 'lines FILE'"),
    }
    out.flush().ok();
    ExitCode::SUCCESS
}

/// Boundary cases for the harness: the ends of the epoch-day and year ranges with
/// neighbours, both sides of year 0 and of the Unix epoch, leap days and invalid dates.
pub fn boundaries() -> ExitCode {
    let c = &JAVA;
    let mut lines = vec![String::from("# fastdate javatime-boundaries (E epochDay | T year month day | L year)")];
    for e in [c.epoch_day_min, c.epoch_day_max, 0, -1, 1, -719_528, -719_529, -719_468, -719_469, 11_016, i64::MIN, i64::MAX] {
        for de in [-2i64, -1, 0, 1, 2] {
            lines.push(format!("E {}", e.saturating_add(de)));
        }
    }
    for (y, m, d) in [
        (c.year_min, 1, 1),
        (c.year_min - 1, 12, 31),
        (c.year_max, 12, 31),
        (c.year_max + 1, 1, 1),
        (0, 2, 29),
        (0, 3, 1),
        (-1, 12, 31),
        (-100, 2, 29),
        (-400, 2, 29),
        (-401, 3, 1),
        (1900, 2, 29),
        (2000, 2, 29),
        (2023, 4, 31),
        (2024, 0, 1),
        (2024, 13, 1),
        (2024, 1, 0),
        (1970, 1, 1),
        (999_999_600, 2, 29),
        (-999_999_600, 2, 29),
    ] {
        lines.push(format!("T {y} {m} {d}"));
    }
    for y in [0i64, 100, 200, 300, 400, -100, -400, 1900, 2000, 2100, i64::MIN, i64::MAX, i64::MIN + 400, -16, 16, 1 << 40] {
        lines.push(format!("L {y}"));
    }
    let mut out = std::io::stdout().lock();
    for l in lines {
        writeln!(out, "{l}").ok();
    }
    ExitCode::SUCCESS
}
