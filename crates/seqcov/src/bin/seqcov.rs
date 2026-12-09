//! seqcov command line: generate and verify event-order test suites.
use seqcov::{generate, parse_rows, verify, Options, Spec};
use std::fs;
use std::io::Write;
use std::process::exit;

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
seqcov - event-order test suites (sequence covering arrays)

Every ordered choice of t distinct events appears, in that order, in some
test. Rows keep every --before constraint; orders that no valid test can
contain are not required.

usage:
  seqcov gen (--events A,B,C,... | --count V) [-t T] [options]
  seqcov verify [-t T] [--before A:B ...] [--json] FILE...
  seqcov best -t T --count V     print the stored array (exit 1 if none)
  seqcov list                    sizes in the stored catalog

gen options:
  -t T                strength (default 3)
  --before A:B        A must come before B in every test (repeatable)
  --tests FILE        existing tests to keep; only what they miss is added
  --seed N            random seed (default 1)
  --moves N           annealing moves spent deleting tests (default 2000000)
  --format F          text (default), csv or json
  -o FILE             write the suite to FILE instead of standard output
  --no-catalog        always run the generator
  With no constraints and no existing tests, a size in the catalog is
  answered from it (relabelled), so the result is the smallest known.

verify:
  FILE holds one test per line, events separated by commas, tabs or spaces
  (# starts a comment); '-' is standard input. Events are named by the
  first test. A '# SCA(N; t, v)' comment (catalog files) sets t unless -t
  is given, and N and v must match. With --json, one JSON line per file:
  {\"input\",\"ok\",\"findings\",\"tests\",\"events\",\"t\",\"required\",\"uncovered\"}.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 suite generated / every file covers every order,
             1 a file misses an order, breaks a constraint or is not a list
               of permutations, 2 usage or input/output error
";

fn main() {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    }
    match args[0].as_str() {
        "gen" => cmd_gen(&args[1..]),
        "verify" => cmd_verify(&args[1..]),
        "best" => cmd_best(&args[1..]),
        "list" => cmd_list(&args[1..]),
        c => {
            cli::reject_option(c);
            cli::usage_error(format_args!("unknown command '{c}'"))
        }
    }
}

struct Opts {
    t: usize,
    t_given: bool,
    events: Option<Vec<String>>,
    count: Option<usize>,
    before: Vec<(String, String)>,
    tests: Option<String>,
    seed: u64,
    moves: u64,
    format: String,
    out: Option<String>,
    json: bool,
    no_catalog: bool,
    files: Vec<String>,
}

fn parse(args: &[String], allow_files: bool) -> Opts {
    let mut o = Opts {
        t: 3,
        t_given: false,
        events: None,
        count: None,
        before: Vec::new(),
        tests: None,
        seed: 1,
        moves: 2_000_000,
        format: "text".into(),
        out: None,
        json: false,
        no_catalog: false,
        files: Vec::new(),
    };
    let mut i = 0;
    let need = |i: usize, name: &str| -> String {
        args.get(i + 1).cloned().unwrap_or_else(|| cli::usage_error(format_args!("{name} needs a value")))
    };
    let num = |s: &str, name: &str| -> u64 {
        s.parse().unwrap_or_else(|_| cli::usage_error(format_args!("{name}: '{s}' is not a number")))
    };
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--" => {
                o.files.extend(args[i + 1..].iter().cloned());
                break;
            }
            "-t" | "--strength" => {
                o.t = num(&need(i, a), a) as usize;
                o.t_given = true;
                i += 1;
            }
            "--events" => {
                let v = need(i, a);
                o.events = Some(v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect());
                i += 1;
            }
            "--count" => {
                o.count = Some(num(&need(i, a), a) as usize);
                i += 1;
            }
            "--before" => {
                let v = need(i, a);
                match v.split_once(':') {
                    Some((x, y)) if !x.is_empty() && !y.is_empty() => o.before.push((x.into(), y.into())),
                    _ => cli::usage_error(format_args!("--before wants A:B, got '{v}'")),
                }
                i += 1;
            }
            "--tests" => {
                o.tests = Some(need(i, a));
                i += 1;
            }
            "--seed" => {
                o.seed = num(&need(i, a), a);
                i += 1;
            }
            "--moves" => {
                o.moves = num(&need(i, a), a);
                i += 1;
            }
            "--format" => {
                o.format = need(i, a);
                if !matches!(o.format.as_str(), "text" | "csv" | "json") {
                    cli::usage_error(format_args!("--format wants text, csv or json, got '{}'", o.format));
                }
                i += 1;
            }
            "-o" => {
                o.out = Some(need(i, a));
                i += 1;
            }
            "--json" => o.json = true,
            "--no-catalog" => o.no_catalog = true,
            _ => {
                cli::reject_option(a);
                if a.len() > 1 && a.starts_with('-') && a != "-" {
                    cli::usage_error(format_args!("unknown option '{a}'"));
                }
                if !allow_files {
                    cli::usage_error(format_args!("unexpected argument '{a}'"));
                }
                o.files.push(a.to_string());
            }
        }
        i += 1;
    }
    o
}

fn read_input(path: &str) -> Result<String, String> {
    if path == "-" {
        cli::stdin_or_usage(USAGE);
        return Ok(cli::read_stdin_text(USAGE));
    }
    fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

fn constraint_pairs(names: &[String], before: &[(String, String)]) -> Result<Vec<(u16, u16)>, String> {
    let find = |x: &str| names.iter().position(|n| n == x).ok_or_else(|| format!("--before: unknown event '{x}'"));
    before.iter().map(|(a, b)| Ok((find(a)? as u16, find(b)? as u16))).collect()
}

fn cmd_gen(args: &[String]) {
    let o = parse(args, false);
    let names: Vec<String> = match (&o.events, o.count) {
        (Some(ev), None) => ev.clone(),
        (None, Some(v)) => (0..v).map(|i| i.to_string()).collect(),
        (Some(_), Some(_)) => cli::usage_error("give --events or --count, not both"),
        (None, None) => cli::usage_error("gen needs --events A,B,... or --count V"),
    };
    for (i, n) in names.iter().enumerate() {
        if names[..i].contains(n) {
            cli::usage_error(format_args!("event '{n}' is listed twice"));
        }
    }
    let before = constraint_pairs(&names, &o.before).unwrap_or_else(|e| cli::usage_error(e));
    let spec = Spec::new(names.len(), o.t, &before).unwrap_or_else(|e| cli::usage_error(e));
    let mut seeds = Vec::new();
    if let Some(path) = &o.tests {
        let text = read_input(path).unwrap_or_else(|e| cli::fatal(e));
        let mut nm = names.clone();
        seeds = parse_rows(&text, &mut nm, true)
            .unwrap_or_else(|bad| cli::fatal(format_args!("{path}: unknown event '{bad}'")));
        for (i, r) in seeds.iter().enumerate() {
            if let Err(e) = spec.check_row(r, i) {
                cli::fatal(format_args!("{path}: {e}"));
            }
        }
    }
    let rows = if seeds.is_empty() && before.is_empty() && !o.no_catalog {
        seqcov::best(o.t, names.len()).map(Ok).unwrap_or_else(|| {
            generate(&spec, &seeds, &Options { seed: o.seed, candidates: 8, moves: o.moves })
        })
    } else {
        generate(&spec, &seeds, &Options { seed: o.seed, candidates: 8, moves: o.moves })
    }
    .unwrap_or_else(|e| cli::fatal(e));
    // the suite is checked before it is written
    let rep = verify(&spec, &rows).unwrap_or_else(|e| cli::fatal(format_args!("internal: {e}")));
    if !rep.ok() {
        cli::fatal(format_args!("internal: generated suite misses {} orders", rep.uncovered));
    }
    let text = render(&names, &rows, &o.format, o.t, seeds.len());
    match &o.out {
        Some(p) => fs::write(p, text).unwrap_or_else(|e| cli::fatal(format_args!("{p}: {e}"))),
        None => {
            let _ = std::io::stdout().write_all(text.as_bytes());
        }
    }
    eprintln!("seqcov: {} tests ({} kept, {} added) cover all {} orders of {} events, t = {}",
        rows.len(), seeds.len(), rows.len() - seeds.len(), rep.required, names.len(), o.t);
}

fn render(names: &[String], rows: &[Vec<u16>], format: &str, t: usize, kept: usize) -> String {
    let mut s = String::new();
    match format {
        "json" => {
            s.push_str(&format!("{{\"t\":{t},\"events\":["));
            for (i, n) in names.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push_str(&cli::json_str(n));
            }
            s.push_str(&format!("],\"kept\":{kept},\"tests\":["));
            for (i, r) in rows.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push('[');
                for (j, &e) in r.iter().enumerate() {
                    if j > 0 {
                        s.push(',');
                    }
                    s.push_str(&cli::json_str(&names[e as usize]));
                }
                s.push(']');
            }
            s.push_str("]}\n");
        }
        _ => {
            let sep = if format == "csv" { "," } else { " " };
            for r in rows {
                let line: Vec<&str> = r.iter().map(|&e| names[e as usize].as_str()).collect();
                s.push_str(&line.join(sep));
                s.push('\n');
            }
        }
    }
    s
}

fn cmd_verify(args: &[String]) {
    let o = parse(args, true);
    let mut files = o.files.clone();
    if files.is_empty() {
        cli::stdin_or_usage(USAGE);
        files.push("-".into());
    }
    let mut all_ok = true;
    for f in &files {
        let (ok, line) = verify_one(f, &o);
        all_ok &= ok;
        println!("{line}");
    }
    exit(if all_ok { cli::EXIT_OK } else { cli::EXIT_FAIL });
}

fn verify_one(path: &str, o: &Opts) -> (bool, String) {
    let fail = |msg: String| -> (bool, String) {
        if o.json {
            (false, format!("{{\"input\":{},\"ok\":false,\"findings\":[],\"error\":{}}}", cli::json_str(path), cli::json_str(&msg)))
        } else {
            (false, format!("FAIL {path}: {msg}"))
        }
    };
    let text = match read_input(path) {
        Ok(t) => t,
        Err(e) => {
            if o.json {
                return fail(e);
            }
            cli::fatal(e)
        }
    };
    let mut names = Vec::new();
    let rows = parse_rows(&text, &mut names, false).unwrap_or_default();
    if rows.is_empty() {
        return fail("no tests".into());
    }
    // a catalog header "# SCA(N; t, v)" sets t (unless -t is given) and is checked
    let mut t = o.t;
    if let Some((n, ht, v)) = header(&text) {
        if !o.t_given {
            t = ht;
        }
        if n != rows.len() || v != names.len() {
            return fail(format!("header SCA({n}; {ht}, {v}) but {} tests of {} events", rows.len(), names.len()));
        }
    }
    let before = match constraint_pairs(&names, &o.before) {
        Ok(b) => b,
        Err(e) => return fail(e),
    };
    let spec = match Spec::new(names.len(), t, &before) {
        Ok(s) => s,
        Err(e) => return fail(e.to_string()),
    };
    let rep = match verify(&spec, &rows) {
        Ok(r) => r,
        Err(e) => return fail(e.to_string()),
    };
    let missing = rep.first_missing.as_ref().map(|m| {
        m.iter().map(|&e| names[e as usize].as_str()).collect::<Vec<_>>().join(" ")
    });
    if o.json {
        let mut findings = Vec::new();
        if let Some(m) = &missing {
            findings.push(cli::finding_json(
                "seqcov/uncovered-order",
                "high",
                &format!("{} of {} orders are in no test, e.g. {m}", rep.uncovered, rep.required),
            ));
        }
        let report = format!(
            "{{\"tests\":{},\"events\":{},\"t\":{},\"required\":{},\"uncovered\":{}}}",
            rep.rows, names.len(), t, rep.required, rep.uncovered
        );
        (rep.ok(), cli::json_line(path, rep.ok(), &findings, &report))
    } else if rep.ok() {
        (true, format!("OK {path}: {} tests, {} events, t = {t}: all {} orders covered", rep.rows, names.len(), rep.required))
    } else {
        (false, format!("FAIL {path}: {} of {} orders uncovered, e.g. {}", rep.uncovered, rep.required, missing.unwrap_or_default()))
    }
}

/// `# SCA(N; t, v)` anywhere in a comment line.
fn header(text: &str) -> Option<(usize, usize, usize)> {
    for line in text.lines() {
        let Some(rest) = line.trim_start().strip_prefix('#') else { continue };
        let Some(start) = rest.find("SCA(") else { continue };
        let inner = &rest[start + 4..];
        let inner = &inner[..inner.find(')')?];
        let (n, tv) = inner.split_once(';')?;
        let (t, v) = tv.split_once(',')?;
        return Some((n.trim().parse().ok()?, t.trim().parse().ok()?, v.trim().parse().ok()?));
    }
    None
}

fn cmd_best(args: &[String]) {
    let o = parse(args, false);
    let v = o.count.unwrap_or_else(|| cli::usage_error("best needs --count V"));
    match seqcov::best(o.t, v) {
        Some(rows) => {
            let names: Vec<String> = (0..v).map(|i| i.to_string()).collect();
            print!("{}", render(&names, &rows, &o.format, o.t, 0));
        }
        None => {
            eprintln!("seqcov: no stored array for t = {}, v = {v}", o.t);
            exit(cli::EXIT_FAIL);
        }
    }
}

fn cmd_list(args: &[String]) {
    if let Some(a) = args.first() {
        cli::reject_option(a);
        cli::usage_error(format_args!("unexpected argument '{a}'"));
    }
    println!("t\tv\tn\texact");
    for (t, v, n, exact) in seqcov::catalog_sizes() {
        println!("{t}\t{v}\t{n}\t{}", if exact { "yes" } else { "no" });
    }
}
