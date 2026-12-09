//! fastdate CLI: everyday conversions and linting, plus proof certificate
//! generation/checking, exhaustive checks and benchmarks.
//!
//!   fastdate conv [VALUE...]                         epoch s/ms/us/ns, RFC 3339 or HTTP-date -> all forms
//!   fastdate lint [--http] [--abnf ...] [FILE...]    every line must be one valid date-time
//!   fastdate scan [--strict-space] [--allow-local] [FILE...]   find invalid RFC 3339 in any text
//!   fastdate db-check [--db LIST] [DATE...]           can PostgreSQL/SQLite/DuckDB/MariaDB store DATE, and how they print it
//!   fastdate gen-cert  [--threads N]                 closed-form prover, prints the certificate
//!   fastdate check-cert [--threads N] FILE           black-box checker, re-derives and compares
//!   fastdate exhaustive [--lo D] [--hi D] [--threads N]
//!   fastdate bench [--quick]                         scalar/batch throughput (see bench.rs)
use fastdate::civil::{JOFFE64, MAX_DAYS, MIN_DAYS, civil_from_days};
use fastdate::proof::{self, Domain, Era, Method, PERIOD, ymd_string};
use fastdate::sha256;
use std::process::ExitCode;
use std::time::Instant;

mod bench;
#[path = "../../cli_std.rs"]
mod cli;
mod gotime;
mod javatime;
mod series;
mod tools;

pub(crate) const USAGE: &str = "\
fastdate - date/time kernel with a full-range proof: everyday conversion and
linting, plus certificate generation and checking, exhaustive checks, benchmarks

usage:
  fastdate conv [VALUE...]                      epoch s/ms/us/ns, RFC 3339 or HTTP-date -> all forms
                                                (no VALUE: lines of standard input, or now on a terminal)
  fastdate lint [--http] [RFC-OPTION...] [FILE...]   every non-empty line must be one valid date-time
  fastdate scan [--strict-space] [--allow-local] [FILE...]   find invalid RFC 3339 in any text
  fastdate db-check [--db LIST] [DATE...]       whether PostgreSQL, SQLite, DuckDB and MariaDB store
                                                DATE (YYYY-MM-DD, -YYYY-MM-DD or YYYY-MM-DD BC), the
                                                integer they keep and the text they print; LIST is
                                                e.g. postgres,sqlite (default: all four)
  fastdate gen-cert [--threads N]               closed-form prover, prints the certificate
  fastdate check-cert [--threads N] [FILE]      black-box checker, re-derives and compares
  fastdate exhaustive [--lo D] [--hi D] [--threads N]
  fastdate bench [--quick]                      scalar/batch throughput
  fastdate simd-proof | mutants | margins | variants [--threads N]

Joffe's date and time series (PROOF.md part II):
  fastdate series [--quick] [ARTICLE]           derive the range table (TSV)
  fastdate series-verify [--quick] [TSV]        compare with proofs/series.tsv
  fastdate series-cert | check-series [CERT]    64-bit certificate: prove / re-derive
  fastdate series-mutants | ord64-range | series-digest
  fastdate series-bench [--quick]               same-process speed of the proved replacements

Go's time package, go1.24 .. go1.27 (PROOF.md part III):
  fastdate gotime-cert | check-gotime [CERT]    full-range certificate: derive / re-derive
  fastdate gotime-mutants | gotime-boundaries   constant mutants / the harness's boundary cases
  fastdate gotime-model random N SEED [--print] | lines FILE
                                                the transcription on harness cases
  fastdate gotime-exhaustive LO HI              absDays LO..=HI against a stepped calendar

java.time.LocalDate epoch days, JDK 21 .. 27 (PROOF.md part IV):
  fastdate javatime-cert | check-javatime [CERT]
                                                full-range certificate: derive / re-derive
  fastdate javatime-mutants | javatime-boundaries
                                                constant mutants / the harness's boundary cases
  fastdate javatime-model random N SEED [--jdk21] [--print] | lines FILE [--jdk21]
                                                the transcription on harness cases
  fastdate javatime-exhaustive LO HI            epochDay LO..=HI against a stepped calendar

FILE '-' or no FILE reads standard input. RFC-OPTION: --abnf, --no-lowercase,
--allow-space, --any-leap-second, --no-leap-second, --exact-fraction.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success / all valid / proved, 1 an invalid value or a failed
check, 2 usage or I/O error
";

struct Args {
    threads: usize,
    rest: Vec<String>,
    lo: Option<i64>,
    hi: Option<i64>,
    quick: bool,
}

fn parse_args(it: impl Iterator<Item = String>) -> Args {
    let mut a = Args { threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4), rest: vec![], lo: None, hi: None, quick: false };
    let mut it = it.peekable();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--threads" => {
                a.threads = it.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| cli::usage_error("--threads needs a number"))
            }
            "--lo" => a.lo = Some(it.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| cli::usage_error("--lo needs DAYS"))),
            "--hi" => a.hi = Some(it.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| cli::usage_error("--hi needs DAYS"))),
            "--quick" => a.quick = true,
            _ => {
                cli::reject_option(&x);
                a.rest.push(x)
            }
        }
    }
    a
}

fn era_of(days: i64) -> i64 {
    (days as i128 + 719_468).div_euclid(PERIOD as i128) as i64
}

/// The certificate text. Everything in it is re-derived by `check-cert`.
fn cert_text(dom: &Domain, era: &Era, rep: &proof::Report, inverse_eras: &[i64], inverse_bad: usize) -> String {
    let k = &dom.k;
    let (r1, e2) = dom.residues();
    let mut hexbuf = [0u8; 64];
    let below = MIN_DAYS - 1;
    let above = MAX_DAYS + 1;
    let show = |d: i64| {
        let (y, m, dd) = civil_from_days(d);
        let (cy, cm, cd) = era.civil(d as i128);
        format!("{d} gives {} calendar {}", ymd_string(y as i128, m, dd), ymd_string(cy, cm, cd))
    };
    let (miny, minm, mind) = era.civil(MIN_DAYS as i128);
    let (maxy, maxm, maxd) = era.civil(MAX_DAYS as i128);
    let mut s = String::new();
    s += "# fastdate proof certificate (format 1). Regenerate: fastdate gen-cert; check: fastdate check-cert FILE\n";
    s += "# Claim: civil_from_days(d) is the proleptic Gregorian date of d for every d in [min_days, max_days],\n";
    s += "# days_from_civil inverts it there, and both neighbours of the interval are counterexamples.\n";
    s += "# Method: PROOF.md section 2. rev = d_shift - d = 146097*q + p; (A,B,C) = (cen-4q, hi-400q, ypt) is constant\n";
    s += "# on each piece (p, q_lo..=q_hi); pieces_sha256 hashes the 44-byte records of all pieces in (p, q) order.\n";
    s += "format = 1\n";
    s += "algorithm = joffe64 (https://benjoffe.com/fast-date-64, x64 constants)\n";
    s += &format!("eras = {}\nc1 = {}\nc2 = {}\nc3 = {}\n", k.eras, k.c1, k.c2, k.c3);
    s += &format!("ypt_mul = {}\nbump_lim = {}\nshift_lo = {}\nshift_hi = {}\n", k.ypt_mul, k.bump_lim, k.shift_lo, k.shift_hi);
    s += &format!("d_shift = {}\ny_shift = {}\nr1 = {r1}\ne2 = {e2}\n", k.d_shift(), k.y_shift());
    s += &format!("min_days = {MIN_DAYS}\nmax_days = {MAX_DAYS}\n");
    s += &format!("min_date = {}\nmax_date = {}\n", ymd_string(miny, minm, mind), ymd_string(maxy, maxm, maxd));
    s += &format!("days = {}\nrev_max = {}\nq_max = {}\n", dom.rev_max as u128 + 1, dom.rev_max, dom.rev_max / PERIOD);
    s += &format!("side_conditions = {}\n", if dom.side_conditions().is_ok() { "ok" } else { "FAIL" });
    s += &format!("pieces = {}\npieces_sha256 = {}\n", rep.pieces, sha256::hex(&rep.sha256, &mut hexbuf));
    s += &format!("mismatches = {}\n", rep.mismatches.len());
    s += &format!("roundtrip_failures_at_piece_ends = {}\n", rep.inverse_failures.len());
    s += &format!("inverse_eras = {inverse_eras:?}\ninverse_failures = {inverse_bad}\n");
    s += &format!("below_min = {}\nabove_max = {}\n", show(below), show(above));
    s
}

fn prove(method: Method, threads: usize) -> (String, proof::Report, f64) {
    let dom = Domain::joffe64();
    let era = Era::walk();
    let t = Instant::now();
    let rep = proof::run(&dom, &era, method, threads);
    let secs = t.elapsed().as_secs_f64();
    let eras = [era_of(MIN_DAYS), era_of(MIN_DAYS) + 1, 4, era_of(MAX_DAYS) - 1, era_of(MAX_DAYS)];
    let bad = proof::check_inverse_eras(&era, &eras);
    (cert_text(&dom, &era, &rep, &eras, bad.len()), rep, secs)
}

fn fields(s: &str) -> Vec<(&str, &str)> {
    s.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(|l| l.split_once(" = ").map(|(k, v)| (k.trim(), v.trim()))).collect()
}

/// Non-vacuity of the proof and a regression test of the margins in PROOF.md 2.7:
/// changes just past a constant's margin must be caught, changes just inside it must
/// still prove, and for every mutant the prover and the checker must produce the same
/// pieces (digest) and the same failing pieces.
fn mutants(threads: usize) -> ExitCode {
    let era = Era::walk();
    let base = Domain::joffe64();
    // (constant index, delta, expected to fail)
    const CASES: [(usize, i64, bool); 16] = [
        (0, -1, true),
        (1, 1, true),
        (2, -(1 << 40), false),
        (2, 1 << 40, false),
        (3, -373, false),
        (3, -374, true),
        (3, 21, false),
        (3, 22, true),
        (4, -63, true),
        (4, 460, false),
        (4, 461, true),
        (5, -960, true),
        (5, 168, true),
        (6, -14, false),
        (6, -15, true),
        (6, 238, true),
    ];
    let names = ["c1", "c2", "c3", "ypt_mul", "bump_lim", "shift_lo", "shift_hi"];
    let t = Instant::now();
    let mut ok = true;
    for (i, delta, expect_fail) in CASES {
        let dom = Domain { k: with_delta(&base.k, i, delta), rev_max: base.rev_max };
        if let Err(e) = dom.side_conditions() {
            println!("  {}{delta:+}: outside the lemma ({e})", names[i]);
            ok = false;
            continue;
        }
        let a = proof::run(&dom, &era, Method::ClosedForm, threads);
        let b = proof::run(&dom, &era, Method::BlackBox, threads);
        let agree = a.sha256 == b.sha256 && a.mismatches == b.mismatches;
        let as_expected = a.mismatches.is_empty() != expect_fail;
        ok &= agree && as_expected;
        let first = a.mismatches.first().map(|m| {
            format!(", first at days {} gives {} calendar {}", m.days, ymd_string(m.got.0 as i128, m.got.1, m.got.2), ymd_string(m.want.0, m.want.1, m.want.2))
        });
        println!(
            "  {}{delta:+}: {} failing pieces, {}, {}{}",
            names[i],
            a.mismatches.len(),
            if agree { "prover and checker agree" } else { "PROVER AND CHECKER DISAGREE" },
            if as_expected { "as expected" } else { "UNEXPECTED" },
            first.unwrap_or_default()
        );
    }
    println!("mutants: {} cases, {:.1} s: {}", CASES.len(), t.elapsed().as_secs_f64(), if ok { "PASS" } else { "FAIL" });
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn with_delta(k: &fastdate::civil::Joffe64Params, i: usize, delta: i64) -> fastdate::civil::Joffe64Params {
    let mut k = *k;
    let f = match i {
        0 => &mut k.c1,
        1 => &mut k.c2,
        2 => &mut k.c3,
        3 => &mut k.ypt_mul,
        4 => &mut k.bump_lim,
        5 => &mut k.shift_lo,
        _ => &mut k.shift_hi,
    };
    *f = f.wrapping_add_signed(delta);
    k
}

/// For each constant and direction, the largest change that keeps the algorithm
/// correct on the whole published range (closed form; the first failing change is
/// confirmed by the black-box checker).
fn margins(threads: usize) -> ExitCode {
    let era = Era::walk();
    let base = Domain::joffe64();
    let names = ["c1", "c2", "c3", "ypt_mul", "bump_lim", "shift_lo", "shift_hi"];
    let t = Instant::now();
    let fails = |delta: i64, i: usize| -> Option<bool> {
        let dom = Domain { k: with_delta(&base.k, i, delta), rev_max: base.rev_max };
        dom.side_conditions().ok()?;
        Some(!proof::run(&dom, &era, Method::ClosedForm, threads).mismatches.is_empty())
    };
    println!("| constant | value | largest safe decrease | largest safe increase |\n|---|---|---|---|");
    for (i, name) in names.iter().enumerate() {
        let mut cells = vec![];
        for sign in [-1i64, 1] {
            // gallop to the first failing |delta|, then binary search
            let (mut good, mut bad) = (0i64, None);
            let mut d = 1i64;
            while d <= 1 << 40 {
                match fails(sign * d, i) {
                    Some(false) => good = d,
                    Some(true) => {
                        bad = Some((d, "fails"));
                        break;
                    }
                    None => {
                        bad = Some((d, "leaves the lemma"));
                        break;
                    }
                }
                d *= 2;
            }
            let cell = match bad {
                None => format!(">= {good}"),
                Some((mut hi, why)) => {
                    let mut why = why;
                    while hi - good > 1 {
                        let mid = good + (hi - good) / 2;
                        match fails(sign * mid, i) {
                            Some(false) => good = mid,
                            Some(true) => {
                                hi = mid;
                                why = "fails";
                            }
                            None => {
                                hi = mid;
                                why = "leaves the lemma";
                            }
                        }
                    }
                    if why == "fails" {
                        let dom = Domain { k: with_delta(&base.k, i, sign * hi), rev_max: base.rev_max };
                        let b = proof::run(&dom, &era, Method::BlackBox, threads);
                        assert!(!b.mismatches.is_empty(), "checker must agree");
                    }
                    format!("{good} ({}{hi} {why})", if sign < 0 { "-" } else { "+" })
                }
            };
            cells.push(cell);
        }
        let v = [base.k.c1, base.k.c2, base.k.c3, base.k.ypt_mul, base.k.bump_lim, base.k.shift_lo, base.k.shift_hi][i];
        println!("| {name} | {v} | {} | {} |", cells[0], cells[1]);
    }
    eprintln!("margins: {:.1} s", t.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}

/// Variants proved by the same pipeline (both methods, whole published range).
fn variants(threads: usize) -> ExitCode {
    let era = Era::walk();
    let base = Domain::joffe64();
    // day = ((n mod 65536) * C3) >> 64 with the low 32 bits of C3 cleared is
    // ((n mod 65536) * (C3 >> 32)) >> 32: a 32x32->64 multiply instead of 64x64->128
    let mut k = base.k;
    k.c3 = (k.c3 >> 32) << 32;
    let dom = Domain { k, rev_max: base.rev_max };
    let a = proof::run(&dom, &era, Method::ClosedForm, threads);
    let b = proof::run(&dom, &era, Method::BlackBox, threads);
    let ok = dom.side_conditions().is_ok() && a.mismatches.is_empty() && b.mismatches.is_empty() && a.sha256 == b.sha256;
    println!(
        "variants: c3_32 (day = ((n & 0xFFFF) * {}) >> 32): {} pieces, {} + {} mismatches: {}",
        k.c3 >> 32,
        a.pieces,
        a.mismatches.len(),
        b.mismatches.len(),
        if ok { "PROVED" } else { "FAILED" }
    );
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Exhaustive checks of the SIMD kernel (see src/simd.rs).
fn simd_proof(threads: u64) -> ExitCode {
    use fastdate::rfc3339::{MAX_SECS, MIN_SECS};
    use fastdate::{batch, simd};
    let t = Instant::now();
    let consts_bad = simd::check_constants();
    let (n_split, split_bad) = simd::check_day_split(threads);
    // vector kernel vs scalar formatter: every day at 00:00:00 and 23:59:59, then every
    // second of the day on dates around the edges of the range and of leap days
    let days_max = (MAX_SECS - MIN_SECS) / 86_400;
    let mut secs: Vec<i64> = Vec::with_capacity(2 * days_max as usize + 2 + 6 * 86_400);
    for d in 0..=days_max {
        secs.push(MIN_SECS + d * 86_400);
        secs.push(MIN_SECS + d * 86_400 + 86_399);
    }
    for day in [0i64, 59, 60, 730_484, 730_544, days_max] {
        secs.extend((0..86_400).map(|s| MIN_SECS + day * 86_400 + s));
    }
    let mut a = vec![0u8; 20 * secs.len()];
    let mut b = vec![0u8; 20 * secs.len()];
    batch::format_rfc3339_utc(&secs, &mut a).expect("in range");
    batch::format_rfc3339_utc_scalar(&secs, &mut b).expect("in range");
    let diff = a.chunks(20).zip(b.chunks(20)).filter(|(x, y)| x != y).count();
    // out-of-range neighbours are rejected by both paths
    let edge = [MIN_SECS - 1, MAX_SECS + 1, i64::MIN, i64::MAX];
    let rejects = edge.iter().all(|&s| {
        let v = [0, 0, 0, s, 0, 0, 0, 0];
        let mut o = [0u8; 160];
        batch::format_rfc3339_utc(&v, &mut o) == Err(batch::BatchError::OutOfRange { index: 3 })
    });
    let ok = consts_bad == 0 && split_bad == 0 && diff == 0 && rejects;
    println!(
        "simd-proof: constants on all reachable inputs: {consts_bad} failures; day split on {n_split} values: {split_bad} failures; \
         {} kernel vs scalar on {} timestamps: {diff} differences; out-of-range rejected: {rejects}; {:.1} s: {}",
        batch::kernel_name(),
        secs.len(),
        t.elapsed().as_secs_f64(),
        if ok { "PASS" } else { "FAIL" }
    );
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let mut argv = std::env::args().skip(1);
    let Some(cmd) = argv.next() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    };
    match cmd.as_str() {
        "conv" => return tools::conv(&argv.collect::<Vec<_>>()),
        "lint" => return tools::lint(&argv.collect::<Vec<_>>()),
        "scan" => return tools::scan(&argv.collect::<Vec<_>>()),
        "db-check" => return tools::db_check(&argv.collect::<Vec<_>>()),
        "gotime-model" => return gotime::model(&argv.collect::<Vec<_>>()),
        "gotime-cert" => return gotime::gen_cert(),
        "check-gotime" => return gotime::check_cert(argv.next().as_deref().unwrap_or("proofs/gotime.cert")),
        "gotime-mutants" => return gotime::mutants(),
        "gotime-boundaries" => return gotime::boundaries(),
        "gotime-exhaustive" => return gotime::exhaustive(&argv.collect::<Vec<_>>()),
        "javatime-model" => return javatime::model(&argv.collect::<Vec<_>>()),
        "javatime-cert" => return javatime::gen_cert(),
        "check-javatime" => return javatime::check_cert(argv.next().as_deref().unwrap_or("proofs/javatime.cert")),
        "javatime-mutants" => return javatime::mutants(),
        "javatime-boundaries" => return javatime::boundaries(),
        "javatime-exhaustive" => return javatime::exhaustive(&argv.collect::<Vec<_>>()),
        _ => {}
    }
    let a = parse_args(argv);
    match cmd.as_str() {
        "gen-cert" => {
            let (text, rep, secs) = prove(Method::ClosedForm, a.threads);
            print!("{text}");
            eprintln!("gen-cert: closed form, {} pieces, {:.2} s on {} threads", rep.pieces, secs, a.threads);
            if rep.mismatches.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        "check-cert" => {
            let path = a.rest.first().map(String::as_str).unwrap_or("proofs/joffe64.cert");
            let file = match std::fs::read_to_string(path) {
                Ok(f) => f,
                Err(e) => cli::fatal(format_args!("check-cert: {path}: {e}")),
            };
            let (text, rep, secs) = prove(Method::BlackBox, a.threads);
            let (want, got) = (fields(&file), fields(&text));
            let mut ok = want == got;
            if !ok {
                for (w, g) in want.iter().zip(got.iter()) {
                    if w != g {
                        eprintln!("check-cert: certificate says {} = {}, checker derived {} = {}", w.0, w.1, g.0, g.1);
                    }
                }
                if want.len() != got.len() {
                    eprintln!("check-cert: {} fields in certificate, {} derived", want.len(), got.len());
                }
            }
            for m in rep.mismatches.iter().take(5) {
                eprintln!("check-cert: mismatch {m:?}");
                ok = false;
            }
            let get = |k: &str| got.iter().find(|f| f.0 == k).map(|f| f.1).unwrap_or("?");
            for (k, v) in [("side_conditions", "ok"), ("mismatches", "0"), ("roundtrip_failures_at_piece_ends", "0"), ("inverse_failures", "0")] {
                if get(k) != v {
                    eprintln!("check-cert: {k} = {}", get(k));
                    ok = false;
                }
            }
            // the constants in the certificate must be the ones compiled into civil_from_days
            if get("c1") != JOFFE64.c1.to_string() || get("c2") != JOFFE64.c2.to_string() {
                ok = false;
            }
            println!(
                "check-cert: {} pieces ({} evaluations of civil_from_days) cover {} days, {} mismatches, digest {}, {:.2} s on {} threads: {}",
                rep.pieces,
                rep.evals,
                get("days"),
                rep.mismatches.len(),
                if want == got { "matches" } else { "DIFFERS" },
                secs,
                a.threads,
                if ok { "PROVED" } else { "FAILED" }
            );
            if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        "exhaustive" => {
            let lo = a.lo.unwrap_or(i32::MIN as i64).max(MIN_DAYS);
            let hi = a.hi.unwrap_or(i32::MAX as i64).min(MAX_DAYS);
            let era = Era::walk();
            let t = Instant::now();
            let (n, bad) = proof::exhaustive(&era, lo, hi, a.threads);
            println!(
                "exhaustive: days {lo}..={hi}: {n} checked against the walked calendar, {bad} mismatches, {:.1} s on {} threads",
                t.elapsed().as_secs_f64(),
                a.threads
            );
            if bad == 0 && n as i128 == hi as i128 - lo as i128 + 1 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        "bench" => bench::run(a.quick),
        "simd-proof" => simd_proof(a.threads as u64),
        "mutants" => mutants(a.threads),
        "margins" => margins(a.threads),
        "variants" => variants(a.threads),
        "series" => series::table(a.quick, a.threads, a.rest.first().map(String::as_str)),
        "ord64-range" => series::ord64_range(a.threads),
        "series-cert" => series::gen_cert(a.threads),
        "series-mutants" => series::mutants(a.threads),
        "series-digest" => series::digest(),
        "series-bench" => bench::series(a.quick),
        "series-verify" => series::verify(a.rest.first().map(String::as_str).unwrap_or("proofs/series.tsv"), a.quick, a.threads),
        "check-series" => series::check_cert(a.rest.first().map(String::as_str).unwrap_or("proofs/series64.cert"), a.threads),
        c => cli::usage_error(format_args!("unknown command '{c}'")),
    }
}
