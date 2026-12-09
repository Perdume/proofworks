//! idnaguard command line tool.

use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::time::Instant;

use idnaguard::compare::{self, Verdict};
use idnaguard::{idna2003, idna2008, uts46};

#[path = "../../cli_std.rs"]
mod cli;

const USAGE: &str = "\
idnaguard - IDNA under every standard, and where they disagree

usage:
  idnaguard check DOMAIN...          compare browsers / IDNA2003 / IDNA2008 on each domain
  idnaguard scan [--all] [FILE...]   one domain per line (stdin if no FILE); report the ones
                                     standards resolve differently; exit 1 if any is DIVERGENT
  idnaguard to-ascii [--profile P] DOMAIN...
  idnaguard to-unicode [--profile P] DOMAIN...
  idnaguard batch P                  stdin lines -> `OK\\t<ascii>` or `ERR\\t<why>` (for oracles)
  idnaguard conformance FILE         run an IdnaTestV2.txt file
  idnaguard bench [--quick] [--min-rate N]
                                     throughput; fails if the browser path is below N domains/s
  idnaguard stress [N]               N random inputs (default 200000) through every function:
                                     no panic, ToASCII/ToUnicode fixed point, detector consistency

profiles P: browser (default; WHATWG URL domain parser), browser-strict, uts46 (UTS #46 with
            browser flags, no ASCII pass-through), strict, transitional, idna2008, idna2008-strict, idna2003

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success / the standards agree, 1 a domain is rejected or
DIVERGENT, or a check failed, 2 usage or I/O error
";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    };
    let rest = &args[1..];
    if let Some(o) =
        rest.iter().find(|a| a.starts_with("--") && !matches!(a.as_str(), "--all" | "--profile" | "--quick" | "--min-rate"))
    {
        cli::usage_error(format_args!("unknown option '{o}'"));
    }
    let r = match cmd.as_str() {
        "check" => cmd_check(rest),
        "scan" => cmd_scan(rest),
        "to-ascii" => cmd_convert(rest, true),
        "to-unicode" => cmd_convert(rest, false),
        "batch" => cmd_batch(rest),
        "conformance" => cmd_conformance(rest),
        "bench" => cmd_bench(rest),
        "stress" => cmd_stress(rest),
        "help" => {
            print!("{}", cli::usage_text(USAGE));
            Ok(ExitCode::SUCCESS)
        }
        _ => cli::usage_error(format_args!("unknown command '{cmd}'")),
    };
    match r {
        Ok(c) => c,
        Err(e) => {
            eprintln!("idnaguard: {e}");
            ExitCode::from(2)
        }
    }
}

type R = Result<ExitCode, String>;

fn to_ascii_profile(p: &str, d: &str) -> Result<Result<String, String>, String> {
    Ok(match p {
        "browser" => idnaguard::whatwg::domain_to_ascii(d, false).map_err(|e| e.to_string()),
        "browser-strict" => idnaguard::whatwg::domain_to_ascii(d, true).map_err(|e| e.to_string()),
        "uts46" => uts46::to_ascii(d, &uts46::Config::BROWSER).map_err(|e| e.to_string()),
        "strict" => uts46::to_ascii(d, &uts46::Config::STRICT).map_err(|e| e.to_string()),
        "transitional" => uts46::to_ascii(
            d,
            &uts46::Config {
                transitional: true,
                ..uts46::Config::BROWSER
            },
        )
        .map_err(|e| e.to_string()),
        "idna2008" => idna2008::to_ascii(d, &idna2008::Config::MAPPED).map_err(|e| e.to_string()),
        "idna2008-strict" => {
            idna2008::to_ascii(d, &idna2008::Config::STRICT).map_err(|e| e.to_string())
        }
        "idna2003" => idna2003::to_ascii(d, &idna2003::Config::LOOKUP).map_err(|e| e.to_string()),
        _ => return Err(format!("unknown profile {p}")),
    })
}

fn escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if c.is_ascii_graphic()
            || c == ' '
            || (!c.is_control() && !c.is_ascii() && !is_invisible(c))
        {
            o.push(c);
        } else {
            o.push_str(&format!("\\u{{{:04X}}}", c as u32));
        }
    }
    o
}

fn is_invisible(c: char) -> bool {
    matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0xFE00..=0xFE0F | 0xFEFF | 0xAD)
        || uts46::status(c) == uts46::Status::Ignored
}

fn cmd_convert(args: &[String], ascii: bool) -> R {
    let mut profile = "browser".to_string();
    let mut domains = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--profile" {
            profile = args.get(i + 1).ok_or("--profile needs a value")?.clone();
            i += 2;
        } else {
            domains.push(args[i].clone());
            i += 1;
        }
    }
    let mut code = ExitCode::SUCCESS;
    for d in &domains {
        if ascii {
            match to_ascii_profile(&profile, d)? {
                Ok(s) => println!("{s}"),
                Err(e) => {
                    println!("error {e}  ({})", escape(d));
                    code = ExitCode::from(1);
                }
            }
        } else {
            let cfg = match profile.as_str() {
                "strict" => uts46::Config::STRICT,
                "transitional" => uts46::Config {
                    transitional: true,
                    ..uts46::Config::BROWSER
                },
                _ => uts46::Config::BROWSER,
            };
            let (s, e) = uts46::to_unicode(d, &cfg);
            if e.is_empty() {
                println!("{s}");
            } else {
                println!("{s}  error {e}");
                code = ExitCode::from(1);
            }
        }
    }
    Ok(code)
}

fn print_report(r: &compare::Report) {
    println!("{}  [{}]", escape(&r.input), r.verdict.name());
    for o in &r.outcomes {
        let v = match &o.result {
            Ok(s) => s.clone(),
            Err(e) => format!("error: {e}"),
        };
        println!(
            "  {:<19} {:<40} {}",
            o.standard.name(),
            v,
            o.standard.used_by()
        );
    }
    for n in &r.notes {
        println!("  note: {n}");
    }
}

fn cmd_check(args: &[String]) -> R {
    if args.is_empty() {
        return Err("check needs at least one domain".into());
    }
    let mut divergent = false;
    for d in args {
        let r = compare::compare(d);
        divergent |= r.verdict == Verdict::Divergent;
        print_report(&r);
    }
    Ok(if divergent {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn cmd_scan(args: &[String]) -> R {
    let all = args.iter().any(|a| a == "--all");
    let files: Vec<&String> = args.iter().filter(|a| *a != "--all").collect();
    let mut readers: Vec<(String, Box<dyn BufRead>)> = Vec::new();
    if files.is_empty() {
        cli::stdin_or_usage(USAGE);
        readers.push(("-".into(), Box::new(io::BufReader::new(io::stdin()))));
    }
    for f in files {
        let fh = std::fs::File::open(f).map_err(|e| format!("{f}: {e}"))?;
        readers.push((f.clone(), Box::new(io::BufReader::new(fh))));
    }
    let (mut n, mut div, mut browser_mismatch, mut partly) = (0usize, 0usize, 0usize, 0usize);
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for (name, rd) in readers {
        for (ln, line) in rd.lines().enumerate() {
            let line = line.map_err(|e| format!("{name}: {e}"))?;
            let d = line.trim();
            if d.is_empty() || d.starts_with('#') {
                continue;
            }
            n += 1;
            let r = compare::compare(d);
            match r.verdict {
                Verdict::Divergent => {
                    div += 1;
                    if r.browser_mismatch() {
                        browser_mismatch += 1;
                    }
                }
                Verdict::PartlyRejected => partly += 1,
                _ => {}
            }
            if r.verdict == Verdict::Divergent || all {
                let _ = writeln!(
                    out,
                    "{name}:{}: {} [{}]",
                    ln + 1,
                    escape(d),
                    r.verdict.name()
                );
                for o in &r.outcomes {
                    let v = match &o.result {
                        Ok(s) => s.clone(),
                        Err(e) => format!("error: {e}"),
                    };
                    let _ = writeln!(out, "    {:<19} {v}", o.standard.name());
                }
                for note in &r.notes {
                    let _ = writeln!(out, "    note: {note}");
                }
            }
        }
    }
    let _ = writeln!(
        out,
        "scan: {n} domains, {div} DIVERGENT ({browser_mismatch} where a non-browser standard resolves a different domain than the browser), {partly} partly rejected"
    );
    Ok(if div > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn cmd_batch(args: &[String]) -> R {
    let p = args.first().ok_or("batch needs a profile")?;
    cli::stdin_or_usage(USAGE);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        match to_ascii_profile(p, &line)? {
            Ok(s) => writeln!(out, "OK\t{s}"),
            Err(e) => writeln!(out, "ERR\t{e}"),
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_conformance(args: &[String]) -> R {
    let f = args.first().ok_or("conformance needs a file")?;
    let text = std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?;
    let mut cases = 0usize;
    let mut skipped = 0usize;
    let mut fails = 0usize;
    let mut exact = 0usize;
    for (ln, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("");
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split(';').map(|c| c.trim()).collect();
        if cols.len() < 7 {
            return Err(format!("{f}:{}: expected 7 columns", ln + 1));
        }
        let Some(src) = unesc(cols[0]) else {
            skipped += 1;
            continue;
        };
        let tu = if cols[1].is_empty() {
            src.clone()
        } else {
            unesc(cols[1]).unwrap_or_default()
        };
        let tus = cols[2];
        let tan = if cols[3].is_empty() {
            tu.clone()
        } else {
            unesc(cols[3]).unwrap_or_default()
        };
        let tans = if cols[4].is_empty() { tus } else { cols[4] };
        let tat = if cols[5].is_empty() {
            tan.clone()
        } else {
            unesc(cols[5]).unwrap_or_default()
        };
        let tats = if cols[6].is_empty() { tans } else { cols[6] };
        cases += 1;
        let (u, ue) = uts46::to_unicode(&src, &uts46::Config::STRICT);
        let (an, ane) = uts46::to_ascii_lossy(&src, &uts46::Config::STRICT);
        let (at, ate) = uts46::to_ascii_lossy(&src, &uts46::Config::TRANSITIONAL);
        for (what, got, ge, exp, es) in [
            ("toUnicode", u, ue, tu, tus),
            ("toAsciiN", an, ane, tan, tans),
            ("toAsciiT", at, ate, tat, tats),
        ] {
            let es = if es.is_empty() { "[]" } else { es };
            let mut want = uts46::Errors::NONE;
            for code in es.trim_matches(|c| c == '[' || c == ']').split(',') {
                let code = code.trim();
                if !code.is_empty() {
                    want.insert(
                        uts46::Error::from_code(code)
                            .ok_or(format!("{f}:{}: unknown status {code}", ln + 1))?,
                    );
                }
            }
            let got_codes = ge.to_string();
            if ge == want {
                exact += 1;
            }
            if got != exp || ge.is_empty() != want.is_empty() {
                fails += 1;
                if fails <= 20 {
                    println!(
                        "{f}:{}: {what} {} -> {} {got_codes}, expected {} {es}",
                        ln + 1,
                        escape(&src),
                        escape(&got),
                        escape(&exp)
                    );
                }
            }
        }
    }
    println!(
        "conformance: {cases} cases ({skipped} skipped: lone surrogates), {} checks, {fails} failures, exact status codes {exact}/{}",
        cases * 3,
        cases * 3
    );
    Ok(if fails == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn unesc(s: &str) -> Option<String> {
    if s == "\"\"" {
        return Some(String::new());
    }
    let b: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == '\\' && b.get(i + 1) == Some(&'u') && i + 6 <= b.len() {
            let v = u32::from_str_radix(&b[i + 2..i + 6].iter().collect::<String>(), 16).ok()?;
            out.push(char::from_u32(v)?);
            i += 6;
        } else if b[i] == '\\' && b.get(i + 1) == Some(&'x') && b.get(i + 2) == Some(&'{') {
            let end = b[i..].iter().position(|&c| c == '}')? + i;
            let v = u32::from_str_radix(&b[i + 3..end].iter().collect::<String>(), 16).ok()?;
            out.push(char::from_u32(v)?);
            i = end + 1;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(out)
}

fn cmd_bench(args: &[String]) -> R {
    let quick = args.iter().any(|a| a == "--quick");
    let min_rate: f64 = match args.iter().position(|a| a == "--min-rate") {
        Some(i) => args
            .get(i + 1)
            .ok_or("--min-rate needs a value")?
            .parse()
            .map_err(|_| "bad --min-rate")?,
        None => 0.0,
    };
    // A fixed mix: ASCII hosts, IDNs in several scripts, mapped forms, Punycode.
    let base = [
        "www.example.com",
        "api.github.com",
        "Mail.Google.COM",
        "faß.de",
        "bücher.example",
        "пример.испытание",
        "例え.テスト",
        "مثال.إختبار",
        "xn--fa-hia.de",
        "xn--mller-kva.example",
        "ＥＸＡＭＰＬＥ．ｃｏｍ",
        "δοκιμή.gr",
        "한국어.한국",
        "παράδειγμα.δοκιμή",
        "ex\u{00AD}ample.org",
        "cafe\u{0301}.fr",
    ];
    let n = if quick { 100_000usize } else { 400_000usize };
    let mut sink = 0usize;
    let mut rows = Vec::new();
    for (name, f) in [
        ("browser domain_to_ascii", 0u8),
        ("uts46 to_unicode", 1),
        ("idna2008 mapped", 2),
        ("idna2003", 3),
        ("compare (5 standards)", 4),
    ] {
        let reps = if f == 4 { n / 8 } else { n };
        let t = Instant::now();
        for i in 0..reps {
            let d = base[i % base.len()];
            sink += match f {
                0 => idnaguard::whatwg::domain_to_ascii(d, false)
                    .map(|s| s.len())
                    .unwrap_or(1),
                1 => uts46::to_unicode(d, &uts46::Config::BROWSER).0.len(),
                2 => idna2008::to_ascii(d, &idna2008::Config::MAPPED)
                    .map(|s| s.len())
                    .unwrap_or(1),
                3 => idna2003::to_ascii(d, &idna2003::Config::LOOKUP)
                    .map(|s| s.len())
                    .unwrap_or(1),
                _ => compare::compare(d).outcomes.len(),
            };
        }
        let el = t.elapsed().as_secs_f64();
        rows.push((name, reps as f64 / el, el * 1e9 / reps as f64));
    }
    let browser_rate = rows[0].1;
    for (name, rate, ns) in rows {
        println!("{name:<26} {:>10.0} domains/s  {ns:>8.1} ns/domain", rate);
    }
    // ASCII-only fast path
    let t = Instant::now();
    for i in 0..n * 4 {
        sink += idnaguard::whatwg::domain_to_ascii(base[i % 3], false)
            .map(|s| s.len())
            .unwrap_or(1);
    }
    let el = t.elapsed().as_secs_f64();
    println!(
        "{:<26} {:>10.0} domains/s  {:>8.1} ns/domain",
        "ascii fast path",
        (n * 4) as f64 / el,
        el * 1e9 / (n * 4) as f64
    );
    std::hint::black_box(sink);
    if browser_rate < min_rate {
        println!(
            "bench: browser path {browser_rate:.0} domains/s is below the floor {min_rate:.0}"
        );
        return Ok(ExitCode::from(1));
    }
    Ok(ExitCode::SUCCESS)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn cmd_stress(args: &[String]) -> R {
    let n: usize = args
        .first()
        .map(|a| a.parse().map_err(|_| "bad N"))
        .transpose()?
        .unwrap_or(200_000);
    let pool: Vec<char> = "abcxyz019-.ABXYZàößÀẞ\u{300}\u{308}\u{327}αβσςΣΌάабвЁאבגש\u{5b0}\u{5f3}ابتة\u{64b}\u{660}\u{6f0}\u{200f}कखग\u{94d}\u{200c}\u{200d}\u{ad}\u{200b}\u{3002}\u{ff0e}\u{ff61}가각\u{1100}\u{1161}\u{11a8}例え・\u{30fb}ＡＢ１－ﬁ㎏①ǅ\u{b7}l\u{375}☕😀\u{370}\u{2024}\u{fffd}%#:/ "
        .chars()
        .collect();
    let mut rng = Rng(0x1D4A_2026_1209_u64 | 1);
    let t = Instant::now();
    let (mut accepted, mut divergent) = (0usize, 0usize);
    for i in 0..n {
        let len = 1 + (rng.next() % 14) as usize;
        let x: String = (0..len)
            .map(|_| {
                let r = rng.next();
                if r % 5 == 0 {
                    // any scalar value, including unassigned and private use
                    char::from_u32((r >> 8) as u32 % 0x110000).unwrap_or('a')
                } else if r % 11 == 1 {
                    // Punycode-looking text
                    ['x', 'n', '-', '-', 'a', '9', 'z'][(r >> 9) as usize % 7]
                } else {
                    pool[(r >> 8) as usize % pool.len()]
                }
            })
            .collect();
        for cfg in [
            uts46::Config::BROWSER,
            uts46::Config::STRICT,
            uts46::Config::TRANSITIONAL,
        ] {
            let (u, _) = uts46::to_unicode(&x, &cfg);
            if let Ok(a) = uts46::to_ascii(&x, &cfg) {
                accepted += 1;
                if uts46::to_ascii(&a, &cfg).as_deref() != Ok(a.as_str()) {
                    return Err(format!("ToASCII not idempotent: {} -> {a}", escape(&x)));
                }
                if !cfg.transitional && uts46::to_ascii(&u, &cfg).as_deref() != Ok(a.as_str()) {
                    return Err(format!(
                        "ToASCII(ToUnicode(x)) != ToASCII(x): {} -> {a} / {}",
                        escape(&x),
                        escape(&u)
                    ));
                }
            }
        }
        let _ = idnaguard::whatwg::parse_host(&x);
        let _ = idnaguard::idna2003::to_ascii(
            &x,
            &idna2003::Config {
                allow_unassigned: false,
                use_std3_ascii_rules: true,
            },
        );
        let r = compare::compare(&x);
        let oks: Vec<&String> = r
            .outcomes
            .iter()
            .filter_map(|o| o.result.as_ref().ok())
            .collect();
        let distinct = oks.iter().any(|o| *o != oks[0]);
        if (r.verdict == Verdict::Divergent) != distinct {
            return Err(format!("verdict inconsistent for {}", escape(&x)));
        }
        divergent += usize::from(distinct);
        if (i + 1) % (n / 4).max(50_000) == 0 {
            eprintln!("stress: {} inputs", i + 1);
        }
    }
    println!(
        "stress: {n} random inputs x 3 UTS #46 profiles, {accepted} accepted conversions, fixed point holds; {divergent} divergent; {:.1} s",
        t.elapsed().as_secs_f64()
    );
    Ok(ExitCode::SUCCESS)
}
