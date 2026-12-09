//! `fastdate series`: the OP-09 checks of Joffe's article series.
use fastdate::ordinal::{ORDINAL64, ORDINAL64_PUBLISHED, ordinal64_with};
use fastdate::series::{self, Mode, Outcome, ord64};
use std::process::ExitCode;
use std::time::Instant;

pub fn table(quick: bool, threads: usize, only: Option<&str>) -> ExitCode {
    let t = Instant::now();
    let mode = if quick { Mode::Quick } else { Mode::Full };
    println!("{}", Outcome::HEADER);
    for o in series::all_of(mode, threads, only) {
        println!("{}", o.line());
    }
    eprintln!("series: {:.1} s on {threads} threads", t.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}

pub fn ord64_range(threads: usize) -> ExitCode {
    let era = ord64::OrdEra::walk();
    for (name, k) in [("published", ORDINAL64_PUBLISHED), ("fastdate", ORDINAL64)] {
        let t = Instant::now();
        let (lo, hi) = ord64::maximal_range(&k, &era, threads);
        let show = |d: i128| {
            let tr = ordinal64_with(&k, d as i64);
            format!("{d}: got ({}, {}, {}) want {:?}", tr.year, tr.ordinal, tr.leap, series::ordinal_ref(d))
        };
        println!("{name}: eras {} maximal range {lo}..={hi} ({} days) [{:.1} s]", k.eras, hi - lo + 1, t.elapsed().as_secs_f64());
        println!("  below: {}", show(lo - 1));
        println!("  lo:    {}", show(lo));
        println!("  hi:    {}", show(hi));
        println!("  above: {}", show(hi + 1));
    }
    ExitCode::SUCCESS
}

pub fn gen_cert(threads: usize) -> ExitCode {
    let t = Instant::now();
    let (text, _, _) = fastdate::series::cert::generate(threads, false);
    print!("{text}");
    eprintln!("series-cert: {:.1} s on {threads} threads", t.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}

pub fn check_cert(path: &str, threads: usize) -> ExitCode {
    let Ok(file) = std::fs::read_to_string(path) else {
        eprintln!("check-series: cannot read {path}");
        return ExitCode::FAILURE;
    };
    let t = Instant::now();
    let (text, outs, errors) = fastdate::series::cert::generate(threads, true);
    let mut ok = errors.is_empty();
    for e in errors.iter().take(20) {
        eprintln!("check-series: {e}");
    }
    if text != file {
        ok = false;
        for (a, b) in file.lines().zip(text.lines()) {
            if a != b {
                eprintln!("check-series: certificate has `{a}`, checker derived `{b}`");
                break;
            }
        }
        if file.lines().count() != text.lines().count() {
            eprintln!("check-series: {} lines in the certificate, {} derived", file.lines().count(), text.lines().count());
        }
    }
    let exact = outs.iter().filter(|o| o.verdict() == "exact").count();
    println!(
        "check-series: {} 64-bit results ({} claims exact, {} without a claim), every class and piece end evaluated, {} errors, certificate {}, {:.1} s: {}",
        outs.len(),
        exact,
        outs.iter().filter(|o| o.claim.is_none()).count(),
        errors.len(),
        if text == file { "matches" } else { "DIFFERS" },
        t.elapsed().as_secs_f64(),
        if ok { "PROVED" } else { "FAILED" }
    );
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Non-vacuity: change each constant of every 64-bit item by one unit, re-run the
/// prover and the black-box check on the mutant, and report what happens to the
/// claimed range. The prover and the checker must agree on every mutant.
pub fn mutants(threads: usize) -> ExitCode {
    use fastdate::dow::DowFn;
    use fastdate::leap::Fuzzy;
    use fastdate::series::cert::{Item, black_box};
    use fastdate::series::{DowEntry, LeapEntry, LeapFn, affine};
    let t = Instant::now();
    let mut ok = true;
    let mut broken = 0;
    let mut total = 0;
    let mut slack = Vec::new();
    for item in fastdate::series::cert::items64() {
        let variants: Vec<(String, Item)> = match item {
            Item::Dow(e) => {
                let mut v = Vec::new();
                for (cname, delta) in [("m", 1i64), ("m", -1), ("z", 1), ("z", -1)] {
                    let mut f: DowFn = e.f;
                    if cname == "m" {
                        f.m = f.m.wrapping_add(delta as u64)
                    } else {
                        f.z = f.z.wrapping_add(delta as u64)
                    }
                    let leaked: &'static DowEntry = Box::leak(Box::new(DowEntry { f, ..*e }));
                    v.push((format!("{cname}{delta:+}"), Item::Dow(leaked)));
                }
                v
            }
            Item::Leap(e) => {
                let LeapFn::Fuzzy(k) = e.f else { continue };
                let mut v = Vec::new();
                for (cname, delta) in [("mul", 1i64), ("mul", -1), ("bias", 1), ("bias", -1), ("cut", 1), ("cut", -1)] {
                    let mut k2: Fuzzy = k;
                    match cname {
                        "mul" => k2.mul = k2.mul.wrapping_add(delta as u64),
                        "bias" => k2.bias = k2.bias.wrapping_add(delta as u64),
                        _ => k2.cut = k2.cut.wrapping_add(delta as u64),
                    }
                    let leaked: &'static LeapEntry = Box::leak(Box::new(LeapEntry { f: LeapFn::Fuzzy(k2), ..*e }));
                    v.push((format!("{cname}{delta:+}"), Item::Leap(leaked)));
                }
                v
            }
        };
        let base = affine::prove(&item.form(), |s| item.interval(s)).0;
        let claim = item.claim().unwrap_or((base.lo, base.hi));
        for (label, m) in variants {
            total += 1;
            let f = m.form();
            let (r, classes) = affine::prove(&f, |s| m.interval(s));
            let errs = black_box(&m, &f, &r, &classes);
            if !errs.is_empty() {
                ok = false;
                eprintln!("  {} {label}: checker rejects the prover: {}", item.name(), errs[0]);
            }
            let holds = r.lo <= claim.0 && claim.1 <= r.hi;
            if holds {
                slack.push(format!("{} {label}", item.name()));
            } else {
                broken += 1;
            }
        }
    }
    // the 64-bit ordinal algorithm: each constant +-1 on the proved window
    let era = ord64::OrdEra::walk();
    let (lo, hi) = ord64::maximal_range(&ORDINAL64, &era, threads);
    for (cname, delta) in [("cen_mul", 1i64), ("cen_mul", -1), ("jul_mul", 1), ("jul_mul", -1), ("cen_cut", 1), ("cen_cut", -1)] {
        total += 1;
        let mut k = ORDINAL64;
        match cname {
            "cen_mul" => k.cen_mul = k.cen_mul.wrapping_add(delta as u64),
            "jul_mul" => k.jul_mul = k.jul_mul.wrapping_add(delta as u64),
            _ => k.cen_cut = k.cen_cut.wrapping_add(delta as u64),
        }
        let (r1, e2) = ord64::residues(&k);
        if r1 <= 0 || e2 <= 0 {
            // outside the lemmas: find a counterexample directly near the range ends
            let near = |c: i128| (c - 1_000_000..=c + 1_000_000).filter(move |d| (lo..=hi).contains(d));
            let bad = near(lo).chain(near(hi)).chain(near(0)).find(|&d| {
                let tr = ordinal64_with(&k, d as i64);
                (tr.year as i128, tr.ordinal as u32, tr.leap) != series::ordinal_ref(d)
            });
            let bad = bad.is_some();
            println!("  ordinal64 {cname}{delta:+}: outside the lemmas (r1 = {r1}, e2 = {e2}); counterexample at a range end or near 0: {bad}");
            if bad {
                broken += 1
            } else {
                slack.push(format!("ordinal64 {cname}{delta:+}"))
            }
            continue;
        }
        let (l2, h2) = ord64::maximal_range(&k, &era, threads);
        let rep = ord64::check(&k, &era, l2, h2, threads);
        if !rep.wrong.is_empty() || !rep.black_box_failures.is_empty() {
            ok = false;
        }
        let holds = l2 <= lo && hi <= h2;
        println!("  ordinal64 {cname}{delta:+}: maximal range {l2}..={h2} ({})", if holds { "still contains the proved range" } else { "smaller" });
        if holds { slack.push(format!("ordinal64 {cname}{delta:+}")) } else { broken += 1 }
    }
    println!("series-mutants: {total} single-unit mutants, {broken} break the claimed/proved range, {} keep it:", slack.len());
    for s in &slack {
        println!("  keeps: {s}");
    }
    println!(
        "series-mutants: prover and checker {} on every mutant, {:.1} s: {}",
        if ok { "agree" } else { "DISAGREE" },
        t.elapsed().as_secs_f64(),
        if ok { "PASS" } else { "FAIL" }
    );
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Digest of every transcribed function on the input set of `xcheck.cpp`
/// (research/fastdate/joffe-series/xcheck_gen.py); `fetch.sh` diffs the two.
pub fn digest() -> ExitCode {
    use fastdate::series::{LEAP_TABLE, NS_TABLE, TOD_TABLE, dow_table::DOW_TABLE, transcribed as tr};
    fn fnv(mut h: u64, v: u64) -> u64 {
        for i in 0..8 {
            h ^= (v >> (8 * i)) & 255;
            h = h.wrapping_mul(1_099_511_628_211);
        }
        h
    }
    fn run(f: impl Fn(u64) -> u64) -> u64 {
        let mut h = 1_469_598_103_934_665_603u64;
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        for v in -65_536i64..=65_536 {
            h = fnv(h, f(v as u64));
        }
        for _ in 0..1 << 20 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            h = fnv(h, f(x));
        }
        for k in 0..64 {
            for d in -32i64..32 {
                h = fnv(h, f((1u64 << k).wrapping_add(d as u64)));
            }
        }
        h
    }
    let out = |name: &str, h: u64| println!("{name}\t{h:016x}");
    for e in DOW_TABLE.iter() {
        let b = e.bits as u32;
        out(
            e.name,
            run(|v| {
                let low = if b == 64 { v } else { v & ((1u64 << b) - 1) };
                let pat = if e.f.signed && b < 64 && low >> (b - 1) == 1 { low | !((1u64 << b) - 1) } else { low };
                fastdate::dow::dow_eval(&e.f, pat) as u64
            }),
        );
    }
    for (name, f, scale, _, _) in TOD_TABLE.iter() {
        if *scale == 1 {
            out(
                name,
                run(|v| {
                    let (h, m, s, _) = f(v as u32);
                    ((h as u64) << 40) ^ ((m as u64) << 20) ^ s as u64
                }),
            );
        }
    }
    for (name, f, scale, _, _) in TOD_TABLE.iter() {
        if *scale != 1 {
            out(
                name,
                run(|v| {
                    let (h, m, s, u) = f(v as u32);
                    ((h as u64) << 40) ^ ((m as u64) << 30) ^ ((s as u64) << 20) ^ u as u64
                }),
            );
        }
    }
    for (name, f, _) in NS_TABLE.iter() {
        out(
            name,
            run(|v| {
                let (h, m, s, u) = f(v);
                ((h as u64) << 52) ^ ((m as u64) << 44) ^ ((s as u64) << 36) ^ u as u64
            }),
        );
    }
    let ymd = |(y, m, d): (i32, u32, u32)| ((y as u32 as u64) << 32) ^ ((m << 8) as u64) ^ d as u64;
    out("article2_to_date", run(|v| ymd(tr::article2_to_date(v as i32))));
    out("article2_l1_to_date", run(|v| ymd(tr::article2_l1_to_date(v as i32))));
    let arm = cfg!(target_arch = "aarch64");
    out("fast32_v1_wide_to_date", run(|v| ymd(tr::fast32_v1_wide_to_date(v as i32, arm))));
    out(
        "article2_to_rata_die",
        run(|v| tr::article2_to_rata_die(((v >> 9) as i32) % 6_000_000, 1 + (v & 15) as u32 % 12, 1 + ((v >> 4) & 31) as u32 % 28) as u32 as u64),
    );
    out(
        "ordinal32",
        run(|v| {
            let (y, o, l) = fastdate::ordinal::ordinal32(v as i32);
            ((y as u32 as u64) << 32) ^ ((o as u64) << 1) ^ l as u64
        }),
    );
    out(
        "ordinal64_published_i32",
        run(|v| {
            let t = ordinal64_with(&ORDINAL64_PUBLISHED, v as i32 as i64);
            ((t.year as i32 as u32 as u64) << 32) ^ ((t.ordinal as u64) << 1) ^ t.leap as u64
        }),
    );
    let names = [
        "isleap32_benjoffe",
        "u_isleap32_benjoffe",
        "isleap16_benjoffe",
        "isleap64_benjoffe",
        "huffner_u32",
        "huffner_i16_bias32800",
        "huffner_u64",
        "dns_v3_unrolled",
    ];
    let idx = [1usize, 2, 3, 4, 5, 6, 7, 0];
    for (name, i) in names.iter().zip(idx) {
        let e = &LEAP_TABLE[i];
        let b = e.bits as u32;
        out(
            name,
            run(|v| {
                let low = if b == 64 { v } else { v & ((1u64 << b) - 1) };
                let y = if e.signed && b < 64 && low >> (b - 1) == 1 {
                    (low | !((1u64 << b) - 1)) as i64 as i128
                } else if e.signed {
                    low as i64 as i128
                } else {
                    low as i128
                };
                e.eval(y) as u64
            }),
        );
    }
    ExitCode::SUCCESS
}

/// `fastdate series-verify [--quick] FILE`: recompute the outcomes (quick: proofs and
/// small domains; full: everything) and compare them with the committed table. In
/// quick mode every row that is not recomputed is spot-checked instead: its recorded
/// counterexamples must be wrong, and 2^16 inputs inside each end of its recorded
/// range plus 2^16 spread over it must be right.
pub fn verify(path: &str, quick: bool, threads: usize) -> ExitCode {
    let Ok(file) = std::fs::read_to_string(path) else {
        eprintln!("series-verify: cannot read {path}");
        return ExitCode::FAILURE;
    };
    let t = Instant::now();
    let committed: Vec<Vec<&str>> = file.lines().skip(1).map(|l| l.split('\t').collect()).collect();
    let key = |r: &Vec<&str>| (r[0].to_string(), r[1].to_string());
    let mode = if quick { Mode::Quick } else { Mode::Full };
    let outs = series::all(mode, threads);
    let mut ok = true;
    let mut recomputed = std::collections::HashSet::new();
    for o in &outs {
        let line = o.line();
        let f: Vec<&str> = line.split('\t').collect();
        recomputed.insert(key(&f));
        let Some(c) = committed.iter().find(|c| key(c) == key(&f)) else {
            eprintln!("series-verify: {} is not in {path}", o.name);
            ok = false;
            continue;
        };
        // domain, claim, proved, fails, verdict must agree; full mode: the whole line
        let same = if quick { [2, 3, 5, 6, 7, 9].iter().all(|&i| c[i] == f[i]) } else { *c == f };
        if !same {
            eprintln!("series-verify: {} differs:\n  committed {}\n  derived   {}", o.name, c.join("\t"), line);
            ok = false;
        }
    }
    if !quick && recomputed.len() != committed.len() {
        eprintln!("series-verify: {} rows committed, {} derived", committed.len(), recomputed.len());
        ok = false;
    }
    let mut spot = 0;
    if quick {
        for c in committed.iter().filter(|c| !recomputed.contains(&key(c))) {
            match series::spot_check(c[0], c[1], c[5], c[7]) {
                Ok(n) => spot += n,
                Err(e) => {
                    eprintln!("series-verify: {}: {e}", c[1]);
                    ok = false;
                }
            }
        }
    }
    let verdicts = |v: &str| committed.iter().filter(|c| c[9] == v).count();
    println!(
        "series-verify: {} rows ({} exact, {} holds, {} FAILS, {} without a claim); {} recomputed, {} spot-checked with {spot} evaluations, {:.1} s: {}",
        committed.len(),
        verdicts("exact"),
        verdicts("holds, range is wider"),
        verdicts("FAILS"),
        verdicts("no claim"),
        outs.len(),
        committed.len() - recomputed.len().min(committed.len()),
        t.elapsed().as_secs_f64(),
        if ok { "PASS" } else { "FAIL" }
    );
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
