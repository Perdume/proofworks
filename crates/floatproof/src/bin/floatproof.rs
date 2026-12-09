//! floatproof CLI.
//!
//!   floatproof exhaustive [FMT...]     every bit pattern vs the big-integer reference
//!   floatproof dump FMT                TSV: bits, {}, {:?}, {:e} for every bit pattern
//!   floatproof digits FMT              bits, even digits/exp, std digits/exp (finite)
//!   floatproof show FMT HEXBITS...     one value in every style
//!   floatproof zmij-cert gen [DIR]     derive the zmij 1.0.23 certificates into DIR (proofs/)
//!   floatproof zmij-cert check [DIR]   re-derive and compare with the stored ones
//!   floatproof zmij-render gen|check|mutate [DIR]   the writer's class certificate (proofs/zmij_render.cert)
//!   floatproof yy-cert gen [DIR]       derive the yyjson 0.13.0 / yy_double.c certificates into DIR
//!   floatproof yy-cert check [DIR]     re-derive and compare with the stored ones
//!   floatproof yy-cert mutate          every injected yy defect must be rejected
//!   floatproof yy-cert variants        two harmless changes must still certify
//!   floatproof yy-cert explain N       every failure that injected defect N causes
//!   floatproof yy-dec TARGET HEXBITS   one value through a yy model (yyjson_f64, yyjson_f32, yy_f64)
//!   floatproof corpus [DIR] [f32|f64]  boundary-hard f32/f64 corpus with expected outputs (corpus/)
//!
//! FMT is one of f16, bf16, e4m3, e5m2.

use std::io::Write;
use std::process::ExitCode;
use std::time::Instant;

use floatproof::format::{Format, SMALL_FORMATS};
use floatproof::reference::{Ties, shortest_bits_with};
use floatproof::small::by_format;
use floatproof::types::{BF16, E4M3, E5M2, F16};

fn parse_fmt(s: &str) -> Option<Format> {
    SMALL_FORMATS.iter().copied().find(|f| f.name == s)
}

fn styles(fmt: &Format, bits: u32) -> [String; 3] {
    match fmt.name {
        "f16" => {
            let x = F16(bits as u16);
            [format!("{x}"), format!("{x:?}"), format!("{x:e}")]
        }
        "bf16" => {
            let x = BF16(bits as u16);
            [format!("{x}"), format!("{x:?}"), format!("{x:e}")]
        }
        "e4m3" => {
            let x = E4M3(bits as u8);
            [format!("{x}"), format!("{x:?}"), format!("{x:e}")]
        }
        _ => {
            let x = E5M2(bits as u8);
            [format!("{x}"), format!("{x:?}"), format!("{x:e}")]
        }
    }
}

fn exhaustive(fmts: &[Format]) -> bool {
    let mut ok = true;
    for fmt in fmts {
        let t = Instant::now();
        let n = 1u32 << fmt.total_bits();
        let (mut finite, mut bad) = (0u32, 0u32);
        for bits in 0..n {
            for ties in [Ties::Even, Ties::Up] {
                let got = by_format(fmt, bits, ties).decimal();
                let want = shortest_bits_with(fmt, bits as u64, ties);
                finite += (want.is_some() && ties == Ties::Even) as u32;
                if got != want {
                    bad += 1;
                    if bad <= 5 {
                        println!("  MISMATCH {} {bits:#x} {ties:?}: fast {got:?} reference {want:?}", fmt.name);
                    }
                }
            }
        }
        println!(
            "{:5}: {n} bit patterns, {finite} finite, both tie rules, {bad} mismatches against the big-integer reference ({:.2}s)",
            fmt.name,
            t.elapsed().as_secs_f64()
        );
        ok &= bad == 0;
    }
    ok
}

/// Derive the whole certificate of a width on `threads` workers.
fn derive(width: floatproof::zmij::Width, threads: usize) -> (String, Vec<String>, String) {
    use floatproof::cert::{irregular_lines, plan, section};
    let plan = plan(width);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<floatproof::cert::Section>>> = plan.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= plan.len() {
                    break;
                }
                let (raw, lo, hi, tag) = &plan[i];
                let s = section(width, *raw, *lo, *hi, tag);
                *slots[i].lock().unwrap() = Some(s);
            });
        }
    });
    let name = match width {
        floatproof::zmij::Width::F64 => "f64",
        floatproof::zmij::Width::F32 => "f32",
    };
    let mut text = format!(
        "# floatproof certificate v1: zmij 1.0.23 to_decimal<{name}> (serde_json 1.0.157)\n\
         # Derived by `floatproof zmij-cert gen`; re-derived by `floatproof zmij-cert check` and\n\
         # independently by tools/check_cert.py. Line kinds (see PROOF.md):\n\
         #   E tag ...  one binade (tag = raw exponent, or `sub` for subnormals) and its constants\n\
         #   S tag sig digits'e'exp   a significand near a decision cut, checked one by one\n\
         #   K tag y= first= count= ...  a residue class of significands settled together\n\
         #   I raw digits'e'exp   the power of two 2^(raw-offset), irregular path\n"
    );
    let mut failures = Vec::new();
    let (mut sigs, mut classes, mut gaps) = (0u64, 0u64, 0u64);
    let mut class_sigs = floatproof::bigint::Big::zero();
    for slot in &slots {
        let Some(s) = slot.lock().unwrap().take() else { continue };
        text.push_str(&s.text);
        failures.extend(s.failures);
        sigs += s.sigs;
        classes += s.classes;
        gaps += s.gaps;
        class_sigs = class_sigs.add(&s.class_sigs);
    }
    let (irr, irr_fail) = irregular_lines(width);
    text.push_str(&irr);
    failures.extend(irr_fail);
    let summary = format!(
        "{name}: {} sections, {gaps} gap evaluations x 2 parities, {sigs} boundary significands checked one by one, \
         {classes} residue classes covering {class_sigs} significands, {} powers of two, {} failures",
        plan.len(),
        floatproof::zmij::Width::max_raw_exp(width),
        failures.len()
    );
    text.push_str(&format!("T {summary}\n"));
    (text, failures, summary)
}

fn zmij_cert(args: &[String]) -> ExitCode {
    use floatproof::zmij::Width;
    let sub = args.first().map(String::as_str).unwrap_or("");
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    match sub {
        "gen" | "check" => {
            let dir = args.get(1).cloned().unwrap_or_else(|| String::from("proofs"));
            let mut ok = true;
            for (width, file) in [(Width::F32, "zmij_f32.cert"), (Width::F64, "zmij_f64.cert")] {
                let t = Instant::now();
                let (text, failures, summary) = derive(width, threads);
                for f in failures.iter().take(20) {
                    println!("  FAIL {f}");
                }
                let path = format!("{dir}/{file}");
                if sub == "gen" {
                    std::fs::write(&path, &text).expect("write certificate");
                    println!("{summary} -> {path} ({:.1}s, fnv {:016x})", t.elapsed().as_secs_f64(), floatproof::cert::fingerprint(&text));
                } else {
                    let stored = std::fs::read_to_string(&path).unwrap_or_default();
                    let same = stored == text;
                    println!(
                        "{summary}; stored {path} {} ({:.1}s, fnv {:016x})",
                        if same { "matches byte for byte" } else { "DIFFERS" },
                        t.elapsed().as_secs_f64(),
                        floatproof::cert::fingerprint(&text)
                    );
                    ok &= same;
                }
                ok &= failures.is_empty();
            }
            if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        "mutate" => {
            // Every injected defect must be rejected, for both widths together.
            let mut caught = 0;
            for (i, what) in floatproof::zmij::MUTATIONS.iter().enumerate() {
                floatproof::zmij::MUTATION.store(i as u8 + 1, std::sync::atomic::Ordering::Relaxed);
                let n64 = std::panic::catch_unwind(|| derive(Width::F64, threads).1.len()).unwrap_or(usize::MAX);
                let n32 = std::panic::catch_unwind(|| derive(Width::F32, threads).1.len()).unwrap_or(usize::MAX);
                let fmt_n = |n: usize| if n == usize::MAX { String::from("panic") } else { n.to_string() };
                println!("mutation {}: {what}: f64 failures {}, f32 failures {}", i + 1, fmt_n(n64), fmt_n(n32));
                caught += (n64 > 0 || n32 > 0) as usize;
            }
            floatproof::zmij::MUTATION.store(0, std::sync::atomic::Ordering::Relaxed);
            println!("{caught}/{} injected defects rejected", floatproof::zmij::MUTATIONS.len());
            if caught == floatproof::zmij::MUTATIONS.len() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        _ => {
            eprintln!("usage: floatproof zmij-cert gen|check|mutate [DIR]");
            ExitCode::FAILURE
        }
    }
}

fn zmij_render(args: &[String]) -> ExitCode {
    use floatproof::render::{RENDER_MUTATION, RENDER_MUTATIONS};
    use floatproof::render_cert::{F32_LAYOUT, F64_LAYOUT, domain_check, spec_certificate};
    use std::sync::atomic::Ordering;
    let sub = args.first().map(String::as_str).unwrap_or("");
    let dir = args.get(1).cloned().unwrap_or_else(|| String::from("proofs"));
    let path = format!("{dir}/zmij_render.cert");
    let t = Instant::now();
    let mut ok = true;
    for l in [F64_LAYOUT, F32_LAYOUT] {
        let (fails, note) = domain_check(&l);
        println!("domain {note}: {} failures", fails.len());
        for f in fails.iter().take(10) {
            println!("  FAIL {f}");
        }
        ok &= fails.is_empty();
    }
    match sub {
        "gen" | "check" => {
            let (text, failures, runs) = spec_certificate();
            for f in failures.iter().take(20) {
                println!("  FAIL {f}");
            }
            ok &= failures.is_empty();
            let lines = text.lines().filter(|l| !l.starts_with('#') && !l.starts_with('T')).count();
            if sub == "gen" {
                std::fs::write(&path, &text).expect("write certificate");
                println!("zmij-render: {lines} classes, {runs} writer runs, {} failures -> {path} ({:.1}s, fnv {:016x})",
                    failures.len(), t.elapsed().as_secs_f64(), floatproof::cert::fingerprint(&text));
            } else {
                let stored = std::fs::read_to_string(&path).unwrap_or_default();
                let same = stored == text;
                println!("zmij-render: {lines} classes, {runs} writer runs, {} failures; stored {path} {} ({:.1}s, fnv {:016x})",
                    failures.len(), if same { "matches byte for byte" } else { "DIFFERS" }, t.elapsed().as_secs_f64(),
                    floatproof::cert::fingerprint(&text));
                ok &= same;
            }
        }
        "mutate" => {
            let stored = std::fs::read_to_string(&path).unwrap_or_default();
            let mut caught = 0;
            for (i, what) in RENDER_MUTATIONS.iter().enumerate() {
                RENDER_MUTATION.store(i as u8 + 1, Ordering::Relaxed);
                let (text, _, _) = spec_certificate();
                let differ = text.lines().zip(stored.lines()).filter(|(a, b)| a != b).count();
                println!("render mutation {}: {what}: {differ} certificate classes differ", i + 1);
                caught += (differ > 0) as usize;
            }
            RENDER_MUTATION.store(0, Ordering::Relaxed);
            println!("{caught}/{} injected rendering defects rejected", RENDER_MUTATIONS.len());
            ok &= caught == RENDER_MUTATIONS.len();
        }
        _ => {
            eprintln!("usage: floatproof zmij-render gen|check|mutate [DIR]");
            return ExitCode::FAILURE;
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Derive the whole certificate of a yy target on `threads` workers.
fn derive_yy(target: floatproof::yy::Target, threads: usize) -> (String, Vec<String>, String) {
    derive_yy_until(target, threads, false)
}

/// [`derive_yy`]; with `stop_early` the workers stop at the first failure (for
/// the mutation gate, which only needs to know that a defect is rejected).
fn derive_yy_until(target: floatproof::yy::Target, threads: usize, stop_early: bool) -> (String, Vec<String>, String) {
    use floatproof::yycert::{header, irregular_lines, plan, section};
    let plan = plan(target);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<floatproof::cert::Section>>> = plan.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let failed = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= plan.len() || (stop_early && failed.load(std::sync::atomic::Ordering::Relaxed)) {
                    break;
                }
                let (raw, lo, hi, tag) = &plan[i];
                let s = std::panic::catch_unwind(|| section(target, *raw, *lo, *hi, tag)).unwrap_or_else(|_| floatproof::cert::Section {
                    text: format!("E {tag} PANIC\n"),
                    failures: vec![format!("raw {raw}: derivation panicked")],
                    sigs: 0,
                    classes: 0,
                    class_sigs: floatproof::bigint::Big::zero(),
                    gaps: 0,
                });
                if !s.failures.is_empty() {
                    failed.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                *slots[i].lock().unwrap() = Some(s);
            });
        }
    });
    let mut text = String::from(header(target));
    text.push_str(
        "# Derived by `floatproof yy-cert gen`; re-derived by `floatproof yy-cert check` and\n\
         # independently by tools/check_cert_yy.py. Line kinds (see PROOF.md section 10):\n\
         #   E tag ...  one binade (tag = raw exponent, or `sub` for subnormals) and its constants\n\
         #   S tag sig digits'e'exp   a significand near a decision cut or fallback region, checked one by one\n\
         #   K tag y= first= count= ...  a residue class settled together (/f fast path, /s Schubfach, /y yy full path)\n\
         #   I raw digits'e'exp   the power of two 2^(raw-offset)\n",
    );
    let mut failures = Vec::new();
    let (mut sigs, mut classes, mut gaps) = (0u64, 0u64, 0u64);
    let mut class_sigs = floatproof::bigint::Big::zero();
    for slot in &slots {
        let Some(s) = slot.lock().unwrap().take() else { continue };
        text.push_str(&s.text);
        failures.extend(s.failures);
        sigs += s.sigs;
        classes += s.classes;
        gaps += s.gaps;
        class_sigs = class_sigs.add(&s.class_sigs);
    }
    if stop_early && !failures.is_empty() {
        return (text, failures, String::new());
    }
    let (irr, irr_fail) = std::panic::catch_unwind(|| irregular_lines(target))
        .unwrap_or_else(|_| (String::new(), vec![String::from("powers of two: derivation panicked")]));
    text.push_str(&irr);
    failures.extend(irr_fail);
    let summary = format!(
        "{}: {} sections, {gaps} gap evaluations x 2 parities, {sigs} boundary significands checked one by one, \
         {classes} residue classes covering {class_sigs} significands, {} powers of two, {} failures",
        target.name(),
        plan.len(),
        target.max_raw_exp(),
        failures.len()
    );
    text.push_str(&format!("T {summary}\n"));
    (text, failures, summary)
}

fn yy_cert(args: &[String]) -> ExitCode {
    use floatproof::yy::{MUTATION, MUTATIONS, Target};
    let sub = args.first().map(String::as_str).unwrap_or("");
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    match sub {
        "gen" | "check" => {
            let dir = args.get(1).cloned().unwrap_or_else(|| String::from("proofs"));
            let mut ok = true;
            for target in Target::ALL {
                let t = Instant::now();
                let (text, failures, summary) = derive_yy(target, threads);
                for f in failures.iter().take(20) {
                    println!("  FAIL {f}");
                }
                let path = format!("{dir}/{}.cert", target.name());
                if sub == "gen" {
                    std::fs::write(&path, &text).expect("write certificate");
                    println!("{summary} -> {path} ({:.1}s, fnv {:016x})", t.elapsed().as_secs_f64(), floatproof::cert::fingerprint(&text));
                } else {
                    let stored = std::fs::read_to_string(&path).unwrap_or_default();
                    let same = stored == text;
                    println!(
                        "{summary}; stored {path} {} ({:.1}s, fnv {:016x})",
                        if same { "matches byte for byte" } else { "DIFFERS" },
                        t.elapsed().as_secs_f64(),
                        floatproof::cert::fingerprint(&text)
                    );
                    ok &= same;
                }
                ok &= failures.is_empty();
            }
            if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        "mutate" => {
            // Every injected defect must be rejected by at least one target;
            // targets are tried in order and derivation stops at the first failure.
            let mut caught = 0;
            for (i, what) in MUTATIONS.iter().enumerate() {
                MUTATION.store(i as u8 + 1, std::sync::atomic::Ordering::Relaxed);
                let t = Instant::now();
                let mut by = None;
                for target in Target::ALL {
                    let (_, failures, _) = derive_yy_until(target, threads, true);
                    if let Some(f) = failures.first() {
                        by = Some(format!("rejected by {}: {f}", target.name()));
                        break;
                    }
                }
                println!("mutation {}: {what}: {} ({:.1}s)", i + 1, by.as_deref().unwrap_or("NOT REJECTED"), t.elapsed().as_secs_f64());
                caught += by.is_some() as usize;
            }
            MUTATION.store(0, std::sync::atomic::Ordering::Relaxed);
            println!("{caught}/{} injected yy defects rejected", MUTATIONS.len());
            if caught == MUTATIONS.len() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        "variants" | "explain" => {
            // variants: each harmless change must still certify every target.
            // explain N: every failure of mutation N, in full.
            let list: Vec<u8> = if sub == "variants" {
                (0..floatproof::yy::VARIANTS.len() as u8).map(|i| MUTATIONS.len() as u8 + 1 + i).collect()
            } else {
                vec![args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1)]
            };
            let mut ok = true;
            for m in list {
                MUTATION.store(m, std::sync::atomic::Ordering::Relaxed);
                let what = MUTATIONS.iter().chain(floatproof::yy::VARIANTS.iter()).nth(m as usize - 1).copied().unwrap_or("?");
                for target in Target::ALL {
                    let (_, failures, _) = derive_yy(target, threads);
                    println!("{m} {what}: {} failures {}", target.name(), failures.len());
                    if sub == "explain" {
                        for f in &failures {
                            println!("  {f}");
                        }
                    }
                    ok &= failures.is_empty();
                }
            }
            MUTATION.store(0, std::sync::atomic::Ordering::Relaxed);
            if ok || sub == "explain" { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        _ => {
            eprintln!("usage: floatproof yy-cert gen|check [DIR] | mutate | variants | explain N");
            ExitCode::FAILURE
        }
    }
}

fn corpus(args: &[String]) -> ExitCode {
    use floatproof::corpus::binade;
    use floatproof::zmij::Width;
    let dir = args.first().cloned().unwrap_or_else(|| String::from("corpus"));
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let only = args.get(1).map(String::as_str);
    for (width, name) in [(Width::F32, "f32"), (Width::F64, "f64")] {
        if only.is_some_and(|o| o != name) {
            continue;
        }
        let t = Instant::now();
        let plan = floatproof::cert::plan(width);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let slots: Vec<std::sync::Mutex<Vec<floatproof::corpus::Hard>>> = plan.iter().map(|_| std::sync::Mutex::new(Vec::new())).collect();
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= plan.len() {
                        break;
                    }
                    let (raw, lo, hi, _) = &plan[i];
                    *slots[i].lock().unwrap() = binade(width, *raw, *lo, *hi);
                });
            }
        });
        let mut all: Vec<floatproof::corpus::Hard> = slots.into_iter().flat_map(|m| m.into_inner().unwrap()).collect();
        all.sort_by_key(|h| h.bits);
        all.dedup_by_key(|h| h.bits);
        let mut text = format!(
            "# floatproof boundary-hard corpus v1, {name}: {} positive values.\n\
             # Each sits as close as any significand of its binade to a point where the exact\n\
             # shortest decimal changes (interval end or digit midpoint). Columns: bits (hex),\n\
             # shortest round-trip decimal with ties to even (Ryu, serde_json, ECMAScript, Python),\n\
             # the same with ties away from zero (Rust std), point (0 lower end, 1 upper end,\n\
             # 2..11 digit midpoint), side (-1 below, 1 above, 0 on it), closeness in bits.\n",
            all.len()
        );
        let mut ties = 0;
        for h in &all {
            ties += (h.even != h.up) as u32;
            text.push_str(&format!(
                "{:x}\t{}e{}\t{}e{}\t{}\t{}\t{}\n",
                h.bits, h.even.digits, h.even.exp, h.up.digits, h.up.exp, h.point, h.side, h.closeness
            ));
        }
        let path = format!("{dir}/{name}_hard.tsv");
        std::fs::write(&path, &text).expect("write corpus");
        println!(
            "{name}: {} boundary-hard values ({ties} exact ties) -> {path} ({:.1}s, fnv {:016x})",
            all.len(),
            t.elapsed().as_secs_f64(),
            floatproof::cert::fingerprint(&text)
        );
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    match cmd {
        "exhaustive" => {
            let fmts: Vec<Format> =
                if args.len() > 1 { args[1..].iter().filter_map(|s| parse_fmt(s)).collect() } else { SMALL_FORMATS.to_vec() };
            if exhaustive(&fmts) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        "zmij-cert" => zmij_cert(&args[1..]),
        "zmij-render" => zmij_render(&args[1..]),
        "corpus" => corpus(&args[1..]),
        "yy-cert" => yy_cert(&args[1..]),
        "yy-dec" => {
            use floatproof::yy::{Target, to_decimal};
            let target = match args.get(1).map(String::as_str) {
                Some("yyjson_f64") => Target::YyjsonF64,
                Some("yyjson_f32") => Target::YyjsonF32,
                Some("yy_f64") => Target::YyF64,
                _ => {
                    eprintln!("usage: floatproof yy-dec yyjson_f64|yyjson_f32|yy_f64 HEXBITS...");
                    return ExitCode::FAILURE;
                }
            };
            for h in &args[2..] {
                let bits = u64::from_str_radix(h.trim_start_matches("0x"), 16).unwrap_or(0);
                let (d, e) = to_decimal(target, bits);
                println!("{} {bits:#x}: {d}e{e}", target.name());
            }
            ExitCode::SUCCESS
        }
        "dump" => {
            let Some(fmt) = args.get(1).and_then(|s| parse_fmt(s)) else {
                eprintln!("usage: floatproof dump f16|bf16|e4m3|e5m2");
                return ExitCode::FAILURE;
            };
            let out = std::io::stdout();
            let mut out = std::io::BufWriter::new(out.lock());
            for bits in 0..1u32 << fmt.total_bits() {
                let [a, b, c] = styles(&fmt, bits);
                let _ = writeln!(out, "{bits:#06x}\t{a}\t{b}\t{c}");
            }
            ExitCode::SUCCESS
        }
        "digits" => {
            // bits, then (digits, exp) for ties-to-even and for std ties; finite only.
            let Some(fmt) = args.get(1).and_then(|s| parse_fmt(s)) else {
                eprintln!("usage: floatproof digits f16|bf16|e4m3|e5m2");
                return ExitCode::FAILURE;
            };
            let out = std::io::stdout();
            let mut out = std::io::BufWriter::new(out.lock());
            for bits in 0..1u32 << fmt.total_bits() {
                if let (Some((_, a)), Some((_, b))) =
                    (by_format(&fmt, bits, Ties::Even).decimal(), by_format(&fmt, bits, Ties::Up).decimal())
                {
                    let _ = writeln!(out, "{bits}\t{}\t{}\t{}\t{}", a.digits, a.exp, b.digits, b.exp);
                }
            }
            ExitCode::SUCCESS
        }
        "show" => {
            let Some(fmt) = args.get(1).and_then(|s| parse_fmt(s)) else {
                eprintln!("usage: floatproof show FMT HEXBITS...");
                return ExitCode::FAILURE;
            };
            for h in &args[2..] {
                let bits = u32::from_str_radix(h.trim_start_matches("0x"), 16).unwrap_or(0);
                let [a, b, c] = styles(&fmt, bits);
                println!("{} {bits:#06x} = {}: {{}} {a}  {{:?}} {b}  {{:e}} {c}", fmt.name, fmt.to_f64(bits as u64));
            }
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{}", include_str!("floatproof.rs").lines().take(13).map(|l| l.trim_start_matches("//!")).collect::<Vec<_>>().join("\n"));
            ExitCode::FAILURE
        }
    }
}
