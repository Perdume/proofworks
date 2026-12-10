//! simdoc: find the passages that documents share, from the command line.
use std::io::Write;
use std::process::ExitCode;

#[rustfmt::skip]
#[path = "../cli_std.rs"]
mod cli;

use simdoc::{Corpus, Options, Pair};

const USAGE: &str = "\
simdoc: find the passages that documents share (UTF-8 text), every pair against every other,
with the winnowing fingerprints MOSS uses. Any shared passage of at least w + k - 1 letters and
digits (19 by default) is found, whatever the spacing and punctuation around it.

usage:
  simdoc [options] FILE FILE...   the pairs that share passages, most shared text first
  simdoc [options]                the FILEs are read from standard input, one path per line
  simdoc --normalize FILE...      the normalized text of each FILE (what is compared)
  simdoc --fingerprints FILE...   the fingerprints of each FILE: FILE, position in the
                                  normalized text, hash (16 hex digits), one per line
  FILE may be - for standard input (once); -- ends the options.

options:
  --exclude FILE     text everyone was given (the assignment, a reading passage): copying it
                     is not a match; may be repeated
  --min-shared N     hide pairs that share fewer than N fingerprints and no passage of
                     w + k - 1 letters (default 2: a single short match is often chance; 1 shows
                     every match)
  -k N               letters per k-gram (default 12)
  -w N               winnowing window in k-grams (default 8)
  --keep-case        A and a differ
  --keep-width       full-width Ａ and A differ
  --json             one JSON line: input (the FILEs), ok (no pair), findings (one per pair:
                     simdoc/shared-passage, or simdoc/shared-via-other when everything the two
                     share is also in a third document that shares more with each), then
                     options, docs and pairs with byte, UTF-16 and normalized offsets
  -h, --help         this help
  -V, --version      the version

exit status: 0 = no pair shares a passage, 1 = some do, 2 = usage error or unreadable file
";

struct Args {
    files: Vec<String>,
    exclude: Vec<String>,
    min_shared: usize,
    opts: Options,
    json: bool,
    normalize: bool,
    fingerprints: bool,
}

fn number(it: &mut dyn Iterator<Item = String>, name: &str) -> Result<usize, String> {
    let v = it.next().ok_or_else(|| format!("{name} needs a number"))?;
    match v.parse::<usize>() {
        Ok(n) if (1..=10_000).contains(&n) => Ok(n),
        _ => Err(format!("{name}: '{v}' is not a number from 1 to 10000")),
    }
}

fn parse(argv: Vec<String>) -> Result<Args, String> {
    let mut a = Args {
        files: Vec::new(),
        exclude: Vec::new(),
        min_shared: 2,
        opts: Options::default(),
        json: false,
        normalize: false,
        fingerprints: false,
    };
    let mut it = argv.into_iter();
    while let Some(s) = it.next() {
        match s.as_str() {
            "--" => {
                a.files.extend(it.by_ref());
                break;
            }
            "--json" => a.json = true,
            "--normalize" => a.normalize = true,
            "--fingerprints" => a.fingerprints = true,
            "--keep-case" => a.opts.fold_case = false,
            "--keep-width" => a.opts.fold_width = false,
            "--exclude" => a.exclude.push(it.next().ok_or("--exclude needs a file")?),
            "--min-shared" => a.min_shared = number(&mut it, "--min-shared")?,
            "-k" => a.opts.k = number(&mut it, "-k")?,
            "-w" => a.opts.w = number(&mut it, "-w")?,
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option '{s}'")),
            _ => a.files.push(s),
        }
    }
    Ok(a)
}

fn read(path: &str) -> Result<String, String> {
    let bytes = if path == "-" {
        cli::stdin_or_usage(USAGE);
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut v).map_err(|e| format!("{path}: {e}"))?;
        v
    } else {
        std::fs::read(path).map_err(|e| format!("{path}: {e}"))?
    };
    String::from_utf8(bytes).map_err(|_| format!("{path}: not UTF-8 text (save it as UTF-8 first)"))
}

/// Short one-line form of a piece of text for the terminal.
fn short(s: &str) -> String {
    let mut out = String::new();
    for (n, c) in s.trim().chars().enumerate() {
        if n == 50 {
            out.push('…');
            break;
        }
        out.push(match c {
            '\n' => '⏎',
            '\r' | '\t' => ' ',
            c => c,
        });
    }
    out
}

fn pct(x: f64) -> String {
    format!("{:.1}%", x * 100.0)
}

fn message(c: &Corpus, p: &Pair) -> String {
    let (a, b) = (c.id(p.a), c.id(p.b));
    let mut m = format!(
        "{a} and {b} share {} letters in {} passage{} ({} of {a}, {} of {b}; {} fingerprints)",
        p.shared_chars,
        p.spans.len(),
        if p.spans.len() == 1 { "" } else { "s" },
        pct(p.score_a()),
        pct(p.score_b()),
        p.shared_fingerprints
    );
    if let Some(v) = p.via {
        m.push_str(&format!("; all of it is also in {}, which shares more with each", c.id(v)));
    }
    m
}

fn run(args: Args) -> Result<bool, String> {
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    if args.files.iter().filter(|f| *f == "-").count() > 1 {
        return Err("- (standard input) may be given once".into());
    }
    if args.normalize {
        for f in &args.files {
            let (n, _) = simdoc::normalize(&read(f)?, &args.opts);
            writeln!(out, "{n}").map_err(|e| e.to_string())?;
        }
        return Ok(true);
    }
    let mut c = Corpus::new(args.opts);
    for f in &args.exclude {
        c.exclude(&read(f)?);
    }
    for f in &args.files {
        c.add(f, &read(f)?);
    }
    if args.fingerprints {
        for i in 0..c.len() {
            for (h, p) in c.fingerprints(i) {
                writeln!(out, "{}\t{p}\t{h:016x}", c.id(i)).map_err(|e| e.to_string())?;
            }
        }
        return Ok(true);
    }
    let pairs = c.pairs(args.min_shared);
    if args.json {
        let findings: Vec<String> = pairs
            .iter()
            .map(|p| {
                let (rule, sev) = if p.via.is_some() {
                    ("simdoc/shared-via-other", "low")
                } else {
                    ("simdoc/shared-passage", "medium")
                };
                cli::finding_with(
                    rule,
                    sev,
                    &message(&c, p),
                    &format!("\"a\":{},\"b\":{},\"shared_chars\":{}", p.a, p.b, p.shared_chars),
                )
            })
            .collect();
        let report = simdoc::json::report(&c, &pairs, args.min_shared);
        writeln!(out, "{}", cli::json_line_all(&args.files, pairs.is_empty(), &findings, &report))
            .map_err(|e| e.to_string())?;
        return Ok(pairs.is_empty());
    }
    for p in &pairs {
        writeln!(out, "{}", message(&c, p)).map_err(|e| e.to_string())?;
        let (oa, ob) = (simdoc::json::Offsets::new(c.text(p.a)), simdoc::json::Offsets::new(c.text(p.b)));
        for s in &p.spans {
            writeln!(
                out,
                "  {}:{}  {}:{}  {} letters: {}",
                c.id(p.a),
                oa.at(s.a.start).1,
                c.id(p.b),
                ob.at(s.b.start).1,
                s.len(),
                short(&c.text(p.a)[s.a.clone()])
            )
            .map_err(|e| e.to_string())?;
        }
    }
    writeln!(
        out,
        "{} documents, {} pair{} sharing passages (every shared passage of {} or more letters is found{})",
        c.len(),
        pairs.len(),
        if pairs.len() == 1 { "" } else { "s" },
        c.options().guarantee(),
        if args.min_shared > 1 {
            format!("; shorter matches with fewer than {} fingerprints are hidden", args.min_shared)
        } else {
            String::new()
        }
    )
    .map_err(|e| e.to_string())?;
    Ok(pairs.is_empty())
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let mut args = match parse(std::env::args().skip(1).collect()) {
        Ok(a) => a,
        Err(e) => cli::usage_error(e),
    };
    if args.files.is_empty() {
        args.files = cli::operands_or_lines(Vec::new(), USAGE);
    }
    let one = args.normalize || args.fingerprints;
    if one && args.files.is_empty() {
        cli::usage_error("--normalize and --fingerprints need a file");
    }
    if !one && args.files.len() < 2 {
        cli::usage_error(format!("need at least two documents, got {}", args.files.len()));
    }
    match run(args) {
        Ok(true) => ExitCode::from(0),
        Ok(false) => ExitCode::from(1),
        Err(e) => cli::fatal(e),
    }
}
