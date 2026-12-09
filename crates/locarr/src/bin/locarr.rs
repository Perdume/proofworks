//! locarr command line.
use std::io::Write as _;
use std::process::exit;
use std::time::{Duration, Instant};

use locarr::anneal::{GenOptions, Params};
use locarr::array::{Array, Factors, Spec, levels_name, parse_csv, parse_la, parse_levels, to_csv, to_json, to_la};
use locarr::bound;
use locarr::interact::{Interaction, Tuples};
use locarr::locate::locate;
use locarr::par::generate_parallel;
use locarr::verify::{Violation, check, describe};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
locarr - locating arrays: test suites whose failures name the interaction to blame
         (zero dependencies)

usage:
  locarr gen <factors> [opts]           generate a small (1bar,t)-locating test suite
  locarr verify <file>... [opts]        check arrays (.la certificate or CSV) exhaustively
  locarr locate <array> <results> [opts]
                                        name the interaction(s) behind the failing tests
  locarr bound <factors> [-t N]         counting lower bound on the number of tests

factors (gen, bound; also fixes the values of a CSV array):
  --factors a=3,b=2,os=linux|mac|win    named factors: a count of values or the values
  --levels \"2^13 3^2\"                   symbol counts, v^n = n columns with v symbols
  -k K -v V                             K columns with V symbols each

options:
  -t, --strength N   interaction strength (default 2)
  -d N               verify/locate: number of faulty interactions to tell apart, 1 or 2
                     (default 1; gen builds d = 1)
  --exact            (d,t) instead of (dbar,t): an interaction need not appear at all
  --rows N           gen: stop as soon as N rows are reached; exit 3 if they are not
  --seed S           random seed (default 1)
  --moves M          annealing moves per size attempt (default 4000000; deterministic)
  --time SECS        wall-clock limit for gen (results then depend on machine speed)
  --threads P        gen: independent searches run in parallel (default 1)
  --format F         gen output: csv (default), la (certificate), json
  -o FILE            gen: write the array to FILE instead of standard output
  --json             verify, locate: one JSON line per input (CLI.md)
  --quiet            gen: no statistics on standard error
  -h, --help         print this help
  -V, --version      print the version

results (locate): one token per test, in row order, separated by spaces, commas or new
lines; pass, p, ok, 0 = passed; fail, f, x, error, 1 = failed; '#' starts a comment.
'-' reads the results from standard input.

A .la file starts with 'la N k d t [bar]' and 'levels v1 .. vk', then N rows of symbols;
verify takes d, t and bar from it. A CSV has a header line of factor names.

exit status:
  0  gen: array written; verify: every array is locating; locate: exactly one set of at
     most d interactions explains the failures (or nothing failed)
  1  verify: some array is not locating; locate: no explanation, or more than one
  2  usage or input error
  3  gen: --rows not reached within the budget
";

struct Opts {
    factors: Option<Factors>,
    t: usize,
    d: usize,
    exact: bool,
    rows: Option<usize>,
    seed: u64,
    moves: u64,
    time: Option<f64>,
    threads: usize,
    format: String,
    out: Option<String>,
    json: bool,
    quiet: bool,
    ops: Vec<String>,
}

fn parse_args(args: Vec<String>) -> Opts {
    let mut o = Opts {
        factors: None,
        t: 2,
        d: 1,
        exact: false,
        rows: None,
        seed: 1,
        moves: 4_000_000,
        time: None,
        threads: 1,
        format: "csv".into(),
        out: None,
        json: false,
        quiet: false,
        ops: Vec::new(),
    };
    let mut k: Option<usize> = None;
    let mut v: Option<u8> = None;
    let mut it = args.into_iter();
    fn val<T: std::str::FromStr>(it: &mut impl Iterator<Item = String>, name: &str) -> T {
        let s = it.next().unwrap_or_else(|| cli::usage_error(format_args!("option '{name}' needs a value")));
        s.parse().unwrap_or_else(|_| cli::usage_error(format_args!("bad value '{s}' for '{name}'")))
    }
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => {
                o.ops.extend(it.by_ref());
            }
            "--factors" => {
                let s: String = val(&mut it, &a);
                o.factors = Some(Factors::parse(&s).unwrap_or_else(|e| cli::usage_error(e)));
            }
            "--levels" => {
                let s: String = val(&mut it, &a);
                let lv = parse_levels(&s).unwrap_or_else(|e| cli::usage_error(e));
                o.factors = Some(Factors::plain(&lv));
            }
            "-k" => k = Some(val(&mut it, &a)),
            "-v" => v = Some(val(&mut it, &a)),
            "-t" | "--strength" => o.t = val(&mut it, &a),
            "-d" => o.d = val(&mut it, &a),
            "--exact" => o.exact = true,
            "--rows" => o.rows = Some(val(&mut it, &a)),
            "--seed" => o.seed = val(&mut it, &a),
            "--moves" => o.moves = val(&mut it, &a),
            "--time" => o.time = Some(val(&mut it, &a)),
            "--threads" => o.threads = val(&mut it, &a),
            "--format" => o.format = val(&mut it, &a),
            "-o" => o.out = Some(val(&mut it, &a)),
            "--json" => o.json = true,
            "--quiet" => o.quiet = true,
            s if s.starts_with('-') && s.len() > 1 => cli::usage_error(format_args!("unknown option '{s}'")),
            _ => o.ops.push(a),
        }
    }
    match (k, v) {
        (Some(k), Some(v)) => {
            if o.factors.is_some() {
                cli::usage_error("give the factors once: --factors, --levels or -k/-v");
            }
            if !(1..=100_000).contains(&k) || v < 2 {
                cli::usage_error("-k needs 1..=100000 and -v at least 2");
            }
            o.factors = Some(Factors::plain(&vec![v; k]));
        }
        (None, None) => {}
        _ => cli::usage_error("-k and -v go together"),
    }
    if o.d != 1 && o.d != 2 {
        cli::usage_error("-d must be 1 or 2");
    }
    if o.t == 0 || o.t > 8 {
        cli::usage_error("-t must be between 1 and 8");
    }
    o
}

fn read_input(path: &str) -> String {
    if path == "-" {
        return cli::read_stdin_text(USAGE);
    }
    std::fs::read_to_string(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
}

/// Reads an array: `.la` when its first line (after comments) starts with `la `, else CSV.
fn load_array(path: &str, o: &Opts) -> Result<(Array, Spec, Factors), String> {
    let text = read_input(path);
    let first = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("");
    if first.starts_with("la ") || first == "la" {
        let (a, spec) = parse_la(&text)?;
        let f = Factors::plain(&a.levels);
        if let Some(g) = &o.factors {
            if g.levels() != a.levels {
                return Err(format!("the array's levels {} do not match the factors {}", levels_name(&a.levels), levels_name(&g.levels())));
            }
            return Ok((a, spec, g.clone()));
        }
        Ok((a, spec, f))
    } else {
        let (a, f) = parse_csv(&text, o.factors.as_ref())?;
        Ok((a, Spec { d: o.d, t: o.t, bar: !o.exact }, f))
    }
}

fn show(i: &Interaction, f: &Factors) -> String {
    i.iter().map(|&(c, s)| format!("{}={}", f.names[c], f.labels[c][s as usize])).collect::<Vec<_>>().join(" ")
}

fn show_json(i: &Interaction, f: &Factors) -> String {
    let parts: Vec<String> =
        i.iter().map(|&(c, s)| format!("{{\"factor\":{},\"value\":{}}}", cli::json_str(&f.names[c]), cli::json_str(&f.labels[c][s as usize]))).collect();
    format!("[{}]", parts.join(","))
}

fn cmd_gen(o: &Opts) -> i32 {
    let f = o.factors.clone().unwrap_or_else(|| cli::usage_error("gen needs the factors (--factors, --levels or -k/-v)"));
    let levels = f.levels();
    if o.t > levels.len() {
        cli::usage_error(format_args!("strength {} is more than the {} factors", o.t, levels.len()));
    }
    if !o.ops.is_empty() {
        cli::usage_error(format_args!("unexpected argument '{}'", o.ops[0]));
    }
    if !["csv", "la", "json"].contains(&o.format.as_str()) {
        cli::usage_error(format_args!("unknown format '{}'", o.format));
    }
    let spec = Spec { d: 1, t: o.t, bar: !o.exact };
    let m = Tuples::new(&levels, o.t).interactions();
    if m > 5_000_000 {
        cli::usage_error(format_args!("{m} interactions is too many"));
    }
    let start = Instant::now();
    let deadline = o.time.map(|s| start + Duration::from_secs_f64(s.max(0.0)));
    let mut opt = GenOptions { params: Params { seed: o.seed, moves: o.moves, ..Params::default() }, target_rows: o.rows, ..Default::default() };
    if let Some(r) = o.rows {
        opt.tries = opt.tries.max(4);
        let lb = bound::lower_bound(&levels, o.t, spec.bar);
        if r < lb {
            eprintln!("{}: {} rows is below the lower bound {}; no such array exists", cli::NAME, r, lb);
            return 3;
        }
    }
    let Some(g) = generate_parallel(&levels, &spec, &opt, o.threads, deadline) else {
        eprintln!("{}: no locating array found up to 512 rows", cli::NAME);
        return 3;
    };
    let a = g.array;
    assert!(check(&a, &spec).is_ok(), "internal error: generated array fails the checker");
    if !o.quiet {
        eprintln!(
            "{}: {} {} array, {} rows for {} factors ({}), lower bound {}, {:.2}s",
            cli::NAME,
            spec.name(),
            if spec.bar { "locating" } else { "locating (exact)" },
            a.rows,
            a.k(),
            levels_name(&levels),
            g.lower_bound,
            start.elapsed().as_secs_f64()
        );
    }
    let text = match o.format.as_str() {
        "la" => to_la(&a, &spec, &[format!("{} locating array, {} rows, {} columns ({}), locarr {} seed {}", spec.name(), a.rows, a.k(), levels_name(&levels), cli::VERSION, o.seed)]),
        "json" => to_json(&a, &spec, &f) + "\n",
        _ => to_csv(&a, &f),
    };
    match &o.out {
        Some(p) => std::fs::write(p, text).unwrap_or_else(|e| cli::fatal(format_args!("{p}: {e}"))),
        None => {
            let _ = std::io::stdout().write_all(text.as_bytes());
        }
    }
    if o.rows.is_some_and(|r| a.rows > r) {
        eprintln!("{}: reached {} rows, not {}", cli::NAME, a.rows, o.rows.unwrap());
        return 3;
    }
    0
}

fn cmd_verify(o: &Opts) -> i32 {
    if o.ops.is_empty() {
        cli::usage_error("verify needs at least one file");
    }
    let mut bad = false;
    for p in &o.ops {
        let (ok, msg, rule, extra) = match load_array(p, o) {
            Err(e) => (false, e, "locarr/unreadable", String::new()),
            Ok((a, spec, f)) => {
                let extra = format!("\"rows\":{},\"columns\":{},\"spec\":{}", a.rows, a.k(), cli::json_str(&spec.name()));
                match check(&a, &spec) {
                    Ok(()) => (true, format!("{} locating array, {} rows, {} columns ({})", spec.name(), a.rows, a.k(), levels_name(&a.levels)), "", extra),
                    Err(v) => {
                        let rule = match v {
                            Violation::NotCovered(_) => "locarr/not-covered",
                            Violation::SameRows(..) => "locarr/same-rows",
                            Violation::Unsupported(_) => "locarr/unsupported",
                        };
                        let msg = match &v {
                            Violation::NotCovered(i) => format!("{} appears in no test", show(i, &f)),
                            Violation::SameRows(x, y) => {
                                let s = |z: &Vec<Interaction>| format!("{{{}}}", z.iter().map(|i| show(i, &f)).collect::<Vec<_>>().join(", "));
                                format!("{} and {} fail the same tests", s(x), s(y))
                            }
                            _ => describe(&v),
                        };
                        (false, msg, rule, extra)
                    }
                }
            }
        };
        bad |= !ok;
        if o.json {
            let findings = if ok { vec![] } else { vec![cli::finding_json(rule, "high", &msg)] };
            println!("{}", cli::json_line(p, ok, &findings, &format!("{{{extra}}}")));
        } else if ok {
            println!("ok   {p}: {msg}");
        } else {
            println!("FAIL {p}: {msg}");
        }
    }
    if bad { 1 } else { 0 }
}

fn parse_results(text: &str, n: usize) -> Result<Vec<bool>, String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        for tok in line.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()) {
            let t = tok.to_ascii_lowercase();
            let x = match t.as_str() {
                "pass" | "passed" | "p" | "ok" | "0" | "success" => false,
                "fail" | "failed" | "f" | "x" | "error" | "err" | "1" | "failure" => true,
                _ => return Err(format!("result '{tok}' is neither pass nor fail")),
            };
            out.push(x);
        }
    }
    if out.len() != n {
        return Err(format!("{} results for {} tests", out.len(), n));
    }
    Ok(out)
}

fn cmd_locate(o: &Opts) -> i32 {
    if o.ops.len() != 2 {
        cli::usage_error("locate needs the array and the results");
    }
    let (a, spec, f) = load_array(&o.ops[0], o).unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", o.ops[0])));
    let (d, t) = (o.d.max(spec.d).min(2), spec.t);
    let res = parse_results(&read_input(&o.ops[1]), a.rows).unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", o.ops[1])));
    let dg = locate(&a, t, d, &res);
    let failing: Vec<usize> = (0..a.rows).filter(|&r| res[r]).map(|r| r + 1).collect();
    let ok = dg.explanations.len() == 1;
    let verdict = if dg.explanations.len() == 1 && dg.explanations[0].is_empty() {
        "no test failed: no faulty interaction".to_string()
    } else if ok {
        format!("cause: {}", dg.explanations[0].iter().map(|i| show(i, &f)).collect::<Vec<_>>().join("  +  "))
    } else if dg.explanations.is_empty() {
        format!("no set of at most {d} interaction(s) of strength {t} fails exactly these tests")
    } else {
        format!("{} different sets explain these tests; the array does not separate them", dg.explanations.len())
    };
    if o.json {
        let mut findings = vec![];
        if !ok {
            let rule = if dg.explanations.is_empty() { "locarr/no-explanation" } else { "locarr/ambiguous" };
            findings.push(cli::finding_json(rule, "medium", &verdict));
        }
        let ex: Vec<String> = dg.explanations.iter().map(|s| format!("[{}]", s.iter().map(|i| show_json(i, &f)).collect::<Vec<_>>().join(","))).collect();
        let su: Vec<String> = dg.suspects.iter().map(|i| show_json(i, &f)).collect();
        let lo: Vec<String> = dg.lower.iter().map(|i| show_json(i, &f)).collect();
        let fr: Vec<String> = failing.iter().map(|r| r.to_string()).collect();
        let report = format!(
            "{{\"failing_tests\":[{}],\"explanations\":[{}],\"suspects\":[{}],\"lower_strength\":[{}]}}",
            fr.join(","),
            ex.join(","),
            su.join(","),
            lo.join(",")
        );
        println!("{}", cli::json_line(&o.ops[1], ok, &findings, &report));
    } else {
        println!("failing tests: {} of {}{}", failing.len(), a.rows, if failing.is_empty() { String::new() } else { format!(" ({})", failing.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(", ")) });
        println!("{verdict}");
        if !ok && !dg.suspects.is_empty() {
            println!("suspects (appear only in failing tests):");
            for i in dg.suspects.iter().take(50) {
                println!("  {}", show(i, &f));
            }
            if dg.suspects.len() > 50 {
                println!("  ... {} more", dg.suspects.len() - 50);
            }
        }
        for i in &dg.lower {
            println!("note: {} alone also fails exactly these tests", show(i, &f));
        }
        if spec.d < d {
            println!("note: the array is only ({},{})-locating; -d {} answers may be ambiguous", spec.d, spec.t, d);
        }
    }
    if ok { 0 } else { 1 }
}

fn cmd_bound(o: &Opts) -> i32 {
    let f = o.factors.clone().unwrap_or_else(|| cli::usage_error("bound needs the factors (--factors, --levels or -k/-v)"));
    let levels = f.levels();
    if o.t > levels.len() {
        cli::usage_error("strength is more than the number of factors");
    }
    let bar = !o.exact;
    let tu = Tuples::new(&levels, o.t);
    let lb = bound::lower_bound(&levels, o.t, bar);
    println!(
        "{} locating array for {} ({} interactions): at least {} tests (counting bound; tuple bound {})",
        Spec { d: 1, t: o.t, bar }.name(),
        levels_name(&levels),
        tu.interactions(),
        lb,
        bound::tuple_bound(&levels, o.t)
    );
    0
}

fn main() {
    cli::std_flags(USAGE);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprint!("{USAGE}");
        exit(2);
    }
    let cmd = args.remove(0);
    let o = parse_args(args);
    let code = match cmd.as_str() {
        "gen" => cmd_gen(&o),
        "verify" => cmd_verify(&o),
        "locate" => cmd_locate(&o),
        "bound" => cmd_bound(&o),
        c if c.starts_with('-') => cli::usage_error(format_args!("unknown option '{c}'")),
        c => cli::usage_error(format_args!("unknown command '{c}'")),
    };
    exit(code);
}
