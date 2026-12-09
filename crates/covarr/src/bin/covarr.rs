//! covarr command line.
use std::io::Write as _;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use covarr::array::{Array, Sym};
use covarr::engine::{Options, Problem};
use covarr::model::Model;
use covarr::par::{ParOptions, generate_parallel};
use covarr::seeds::Constructor;
use covarr::verify::{missing_tuples, verify_space, verify_uniform};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
covarr - t-wise covering arrays / combinatorial test generation (zero dependencies)

usage:
  covarr gen <model.txt> [-t N] [opts]       test cases for a PICT-style model (TSV on stdout)
  covarr <model.txt> [/o:N] [/r[:S]] [/e:F] [/c] [/d:C]   PICT-compatible invocation
  covarr ca <t> <k> <v> [opts] [-o out.ca]   pure covering array CA(N;t,k,v) as a certificate
  covarr ca <t> --levels 3,3,2,2 [opts]      mixed-level covering array
  covarr construct <t> <k> <v> [-o out.ca]   algebraic construction only (no search)
  covarr cphf <t> <k> <q> [n] [opts]         CA from a covering perfect hash family CPHF(n;k,q,t)
                                             (q prime power; n omitted: the fewest rows found;
                                             --cphf-work per attempt, default 300000000)
  covarr extend <in.ca|table> [--add N] [opts]   add N columns to a covering array (default 1):
                                             tabu over each new column, extra rows for what is left,
                                             then row deletion (--keep: never touch the old rows)
  covarr shrink <model.txt> <tests.tsv> [--subset] [opts]   fewer test cases, same t-way coverage:
                                             row deletion with repair (cells may change), or with
                                             --subset only drop rows (kept lines are printed as given)
  covarr shrink <in.ca> [--subset] [opts]    the same for a covering array certificate
  covarr coset <t> <k> <v> <d> <m> [opts]    CA(m*v^d;t,k,v) as m cosets of a d-dim. linear code
                                             (v prime): tabu over the leaders of balanced codes, then
                                             annealing over code and leaders (--threads P races seeds)
  covarr verify <file.ca>... [-t N]          recount coverage of certificates
  covarr check <model.txt> <tests.tsv> [-t N]  check a test table (any tool's) against a model

options:
  -t, --strength N   interaction strength (default 2)
  --seed S           random seed (default 1)
  --moves M          annealing move budget per thread (default 4000000; deterministic)
  --time SECS        wall-clock limit for the search (overrides the default move budget;
                     results then depend on machine speed)
  --group-moves M    move budget of the symbol-group search for uniform unconstrained
                     problems (default 4000000, unlimited within 40% of --time; 0 = off)
  --coset-work W     work budget of each coset-union job for uniform unconstrained problems
                     of strength >= 3 with a prime number of symbols (default 1000000000,
                     about a second; deterministic; 0 = off)
  --cphf-work W      work budget of each covering-perfect-hash-family search for uniform
                     unconstrained problems of strength >= 3 with a prime-power number of
                     symbols (default 30000000, well under a second; deterministic; 0 = off)
  --add N            extend: columns to add (default 1)
  --level W          extend: symbols of each new column (default: the array's largest)
  --steps S          extend: tabu moves per new column (default 20000)
  --keep             extend: keep every input row as it is and only append rows (no deletion)
  --subset           shrink: keep a subset of the given rows unchanged (no new or edited rows)
  --threads P        worker threads (default 1; deterministic for a fixed P and --moves)
  --seeds FILE       PICT seeding file (tab-separated; rows that must appear)
  --missing N|all    check: list up to N (or all) missing tuples instead of one example
  --format F         gen output: tsv (default), csv, json, ca
  --no-construct     do not use algebraic starting arrays
  --quiet            no statistics on stderr
  -h, --help         print this help
  -V, --version      print the version

exit status: 0 success (verify/check: full coverage), 1 verify/check found
missing coverage or an invalid row, 2 usage or I/O error
";

struct Opts {
    t: usize,
    t_given: bool,
    seed: u64,
    moves: Option<u64>,
    group_moves: Option<u64>,
    coset_work: Option<u64>,
    cphf_work: Option<u64>,
    add: usize,
    level: Option<u16>,
    steps: u64,
    keep: bool,
    subset: bool,
    time: Option<f64>,
    threads: usize,
    seeds: Option<String>,
    missing: Option<usize>,
    format: String,
    out: Option<String>,
    levels: Option<Vec<u16>>,
    construct: bool,
    quiet: bool,
    case_sensitive: bool,
    separator: char,
    pos: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        t: 2,
        t_given: false,
        seed: 1,
        moves: None,
        group_moves: None,
        coset_work: None,
        cphf_work: None,
        add: 1,
        level: None,
        steps: 20_000,
        keep: false,
        subset: false,
        time: None,
        threads: 1,
        seeds: None,
        missing: None,
        format: "tsv".into(),
        out: None,
        levels: None,
        construct: true,
        quiet: false,
        case_sensitive: false,
        separator: ',',
        pos: Vec::new(),
    };
    let mut i = 0;
    let need = |i: usize| -> Result<&String, String> { args.get(i + 1).ok_or_else(|| format!("{} needs a value", args[i])) };
    while i < args.len() {
        let a = &args[i];
        let lower = a.to_ascii_lowercase();
        match a.as_str() {
            "-t" | "--strength" => {
                o.t = need(i)?.parse().map_err(|_| "bad strength")?;
                o.t_given = true;
                i += 1;
            }
            "--seed" => {
                o.seed = need(i)?.parse().map_err(|_| "bad seed")?;
                i += 1;
            }
            "--moves" => {
                o.moves = Some(need(i)?.parse().map_err(|_| "bad move budget")?);
                i += 1;
            }
            "--group-moves" => {
                o.group_moves = Some(need(i)?.parse().map_err(|_| "bad group move budget")?);
                i += 1;
            }
            "--coset-work" => {
                o.coset_work = Some(need(i)?.parse().map_err(|_| "bad coset work budget")?);
                i += 1;
            }
            "--cphf-work" => {
                o.cphf_work = Some(need(i)?.parse().map_err(|_| "bad cphf work budget")?);
                i += 1;
            }
            "--add" => {
                o.add = need(i)?.parse().map_err(|_| "bad --add")?;
                i += 1;
            }
            "--level" => {
                o.level = Some(need(i)?.parse().map_err(|_| "bad --level")?);
                i += 1;
            }
            "--steps" => {
                o.steps = need(i)?.parse().map_err(|_| "bad --steps")?;
                i += 1;
            }
            "--keep" => o.keep = true,
            "--subset" => o.subset = true,
            "--time" => {
                o.time = Some(need(i)?.parse().map_err(|_| "bad time")?);
                i += 1;
            }
            "--threads" => {
                o.threads = need(i)?.parse().map_err(|_| "bad thread count")?;
                i += 1;
            }
            "--seeds" => {
                o.seeds = Some(need(i)?.clone());
                i += 1;
            }
            "--format" => {
                o.format = need(i)?.clone();
                i += 1;
            }
            "--missing" => {
                let v = need(i)?;
                o.missing = Some(if v == "all" { 0 } else { v.parse().ok().filter(|&n: &usize| n > 0).ok_or("bad --missing (a positive count or `all`)")? });
                i += 1;
            }
            "-o" | "--out" => {
                o.out = Some(need(i)?.clone());
                i += 1;
            }
            "--levels" => {
                let l = need(i)?.split(',').map(|x| x.trim().parse::<u16>()).collect::<Result<Vec<_>, _>>().map_err(|_| "bad --levels")?;
                o.levels = Some(l);
                i += 1;
            }
            "--no-construct" => o.construct = false,
            "--quiet" | "-q" => o.quiet = true,
            _ if lower.starts_with("/o:") => o.t = a[3..].parse().map_err(|_| "bad /o:")?,
            _ if lower == "/r" => o.seed = Instant::now().elapsed().as_nanos() as u64 ^ std::process::id() as u64,
            _ if lower.starts_with("/r:") => o.seed = a[3..].parse().map_err(|_| "bad /r:")?,
            _ if lower.starts_with("/e:") => o.seeds = Some(a[3..].to_string()),
            _ if lower == "/c" => o.case_sensitive = true,
            _ if lower.starts_with("/d:") => o.separator = a[3..].chars().next().ok_or("bad /d:")?,
            _ if lower.starts_with("/a:") || lower.starts_with("/n:") || lower == "/s" || lower.starts_with("/x") => {
                eprintln!("covarr: ignoring unsupported PICT option {a}");
            }
            _ if a.starts_with('-') && a.len() > 1 => return Err(format!("unknown option {a}")),
            _ => o.pos.push(a.clone()),
        }
        i += 1;
    }
    Ok(o)
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

fn options(o: &Opts) -> (Options, ParOptions) {
    let mut opt = Options { seed: o.seed, constructions: o.construct, ..Default::default() };
    opt.max_moves = match (o.moves, o.time) {
        (Some(m), _) => m,
        (None, Some(_)) => u64::MAX / 4,
        (None, None) => 4_000_000,
    };
    opt.structured_moves = match (o.group_moves, o.time) {
        (Some(m), _) => m,
        (None, Some(_)) => u64::MAX / 4,
        (None, None) => 4_000_000,
    };
    opt.coset_work = o.coset_work.unwrap_or(opt.coset_work);
    opt.cphf_work = o.cphf_work.unwrap_or(opt.cphf_work);
    let po = ParOptions { threads: o.threads.max(1), time_limit: o.time.map(Duration::from_secs_f64), epoch_moves: 1_000_000 };
    (opt, po)
}

/// Names constraint `ci` of `m` for a message: its first source line, or the
/// negative-value rule.
fn constraint_desc(m: &Model, ci: usize, model_path: &str) -> String {
    let text = &m.constraint_text[ci];
    match text.strip_prefix("constraint at line ").and_then(|n| n.parse::<usize>().ok()) {
        Some(n) => {
            let src = std::fs::read_to_string(model_path).ok().and_then(|t| t.lines().nth(n - 1).map(|l| l.trim().to_string())).unwrap_or_default();
            format!("{model_path} line {n}: {src}")
        }
        None => "the rule that a row has at most one negative (~) value".into(),
    }
}

/// Mistakes in a model that still parses: constraint values the parameter
/// does not have, and values that no row satisfying the constraints can hold
/// (they would silently never be tested).
fn model_warnings(m: &Model, model_path: &str) -> Vec<String> {
    let mut out: Vec<String> = m.warnings.iter().map(|(line, w)| format!("{model_path} line {line}: {w}")).collect();
    if m.constraints.is_empty() {
        return out;
    }
    let cons = covarr::constraint::Constraints::new(&m.levels(), m.constraints.clone());
    let mut fz = covarr::constraint::Feasibility::new(&cons);
    if !fz.extendable(&[]) {
        return out; // reported as an error by the engine
    }
    for (c, p) in m.params.iter().enumerate() {
        for (x, v) in p.values.iter().enumerate() {
            if !fz.extendable(&[(c, x as Sym)]) {
                out.push(format!("{model_path}: no row that satisfies the constraints can have {}={}, so it is never tested", p.name, v.names[0]));
            }
        }
    }
    let levels = m.levels();
    for (f, text) in m.constraints.iter().zip(&m.constraint_text) {
        let Some(line) = text.strip_prefix("constraint at line ") else { continue };
        let negated = covarr::constraint::Constraints::new(&levels, vec![covarr::constraint::Formula::negate(f.clone())]);
        if !covarr::constraint::Feasibility::new(&negated).extendable(&[]) {
            out.push(format!("{model_path} line {line}: the constraint holds for every row, so it excludes nothing (is a value in its condition misspelled?)"));
        }
    }
    out
}

/// Error of [`run_problem`]: a seed row index or a message.
enum RunError {
    BadSeed(usize),
    Other(String),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::BadSeed(i) => write!(f, "{}", covarr::engine::Error::BadSeed(*i)),
            RunError::Other(s) => f.write_str(s),
        }
    }
}

fn run_problem(p: &Problem, o: &Opts) -> Result<covarr::engine::Outcome, RunError> {
    let (opt, po) = options(o);
    let t0 = Instant::now();
    let quiet = o.quiet;
    let out = generate_parallel(p, &opt, &po, &mut |pr| {
        if !quiet {
            eprintln!("covarr: {} rows after {:.2}s", pr.rows, pr.elapsed.as_secs_f64());
        }
    })
    .map_err(|e| match e {
        covarr::engine::Error::BadSeed(i) => RunError::BadSeed(i),
        e => RunError::Other(e.to_string()),
    })?;
    if !o.quiet {
        eprintln!(
            "covarr: {} rows (start {} from {}; lower bound {}; {} required tuples, {} excluded by constraints; {} moves; {:.2}s)",
            out.array.rows(),
            out.start_rows,
            out.start_how,
            out.lower_bound,
            out.required,
            out.excluded,
            out.moves,
            t0.elapsed().as_secs_f64()
        );
    }
    Ok(out)
}

fn emit(o: &Opts, text: &str) -> Result<(), String> {
    match &o.out {
        Some(p) => std::fs::write(p, text).map_err(|e| format!("{p}: {e}")),
        None => {
            let mut so = std::io::stdout().lock();
            so.write_all(text.as_bytes()).map_err(|e| e.to_string())
        }
    }
}

fn cmd_gen(o: &Opts, model_path: &str) -> Result<(), String> {
    let m = Model::parse(&read(model_path)?, o.separator, o.case_sensitive).map_err(|e| format!("{model_path}: {e}"))?;
    for w in model_warnings(&m, model_path) {
        eprintln!("covarr: warning: {w}");
    }
    let mut p = m.problem(o.t);
    let mut seed_lines = Vec::new();
    if let Some(sf) = &o.seeds {
        for (line, row) in m.parse_rows_numbered(&read(sf)?).map_err(|e| format!("{sf}: {e}"))? {
            if !row.contains(&covarr::constraint::UNSET) {
                if let Some(&ci) = m.violations(&row).first() {
                    return Err(format!("{sf}: line {line}: seed row breaks {}", constraint_desc(&m, ci, model_path)));
                }
            }
            seed_lines.push(line);
            p.seeds.push(row);
        }
    }
    let out = match (run_problem(&p, o), &o.seeds) {
        (Err(RunError::BadSeed(i)), Some(sf)) => return Err(format!("{sf}: line {}: seed row cannot be completed under the constraints", seed_lines[i])),
        (r, _) => r.map_err(|e| e.to_string())?,
    };
    emit(o, &render(o, &m, &out.array, &format!("gen {model_path}"))?)
}

/// A test table in the chosen output format.
fn render(o: &Opts, m: &Model, a: &Array, what: &str) -> Result<String, String> {
    Ok(match o.format.as_str() {
        "tsv" => m.format_tsv(a),
        "csv" => m.format_tsv(a).replace('\t', ","),
        "json" => {
            let mut s = String::from("[\n");
            for r in 0..a.rows() {
                s.push_str("  {");
                for (c, &x) in a.row(r).iter().enumerate() {
                    if c > 0 {
                        s.push_str(", ");
                    }
                    let v = &m.params[c].values[x as usize];
                    s.push_str(&format!("{}: {}", json_str(&m.params[c].name), json_str(&format!("{}{}", if v.negative { "~" } else { "" }, v.names[0]))));
                }
                s.push_str(if r + 1 < a.rows() { "},\n" } else { "}\n" });
            }
            s.push_str("]\n");
            s
        }
        "ca" => a.to_certificate(o.t, &[format!("covarr {} {what}", env!("CARGO_PKG_VERSION"))]),
        f => return Err(format!("unknown format {f}")),
    })
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn cmd_ca(o: &Opts) -> Result<(), String> {
    let levels: Vec<u16> = match (&o.levels, o.pos.len()) {
        (Some(l), 1) => l.clone(),
        (None, 3) => {
            let k: usize = o.pos[1].parse().map_err(|_| "bad k")?;
            let v: u16 = o.pos[2].parse().map_err(|_| "bad v")?;
            vec![v; k]
        }
        _ => return Err("usage: covarr ca <t> <k> <v>  or  covarr ca <t> --levels a,b,c".into()),
    };
    let t: usize = o.pos[0].parse().map_err(|_| "bad t")?;
    let p = Problem { levels, strength: t, ..Default::default() };
    let out = run_problem(&p, o).map_err(|e| e.to_string())?;
    if !verify_uniform(&out.array, t).ok() {
        return Err("internal error: result failed verification".into());
    }
    let comments = vec![
        format!("covarr {} ca seed={} start={} ({})", env!("CARGO_PKG_VERSION"), o.seed, out.start_rows, out.start_how),
        format!("moves={} lower_bound={}", out.moves, out.lower_bound),
    ];
    emit(o, &out.array.to_certificate(t, &comments))
}

fn cmd_construct(o: &Opts) -> Result<(), String> {
    if o.pos.len() != 3 {
        return Err("usage: covarr construct <t> <k> <v>".into());
    }
    let t: usize = o.pos[0].parse().map_err(|_| "bad t")?;
    let k: usize = o.pos[1].parse().map_err(|_| "bad k")?;
    let v: u16 = o.pos[2].parse().map_err(|_| "bad v")?;
    let b = Constructor::new().best(t, k, v).ok_or("no construction applies")?;
    if !o.quiet {
        eprintln!("covarr: CA({};{t},{k},{v}) from {}", b.array.rows(), b.how);
    }
    emit(o, &b.array.to_certificate(t, &[format!("covarr construct: {}", b.how)]))
}

fn cmd_cphf(o: &Opts) -> Result<bool, String> {
    if o.pos.len() != 3 && o.pos.len() != 4 {
        return Err("usage: covarr cphf <t> <k> <q> [n]".into());
    }
    let t: usize = o.pos[0].parse().map_err(|_| "bad t")?;
    let k: usize = o.pos[1].parse().map_err(|_| "bad k")?;
    let q: usize = o.pos[2].parse().map_err(|_| "bad q")?;
    if covarr::gf::prime_power(q).is_none() {
        return Err(format!("q = {q} is not a prime power"));
    }
    let work = o.cphf_work.unwrap_or(300_000_000);
    let mut rng = covarr::rng::Rng::new(o.seed);
    let mut stop = Race(o.time.map(|s| Instant::now() + Duration::from_secs_f64(s)), &std::sync::atomic::AtomicBool::new(false));
    let found = match o.pos.get(3) {
        Some(n) => {
            let n: usize = n.parse().map_err(|_| "bad n")?;
            // Affine form first (fewer rows), then the linear one.
            let f = covarr::cphf::search(t, k, q, n, true, work, &mut rng, &mut stop)
                .or_else(|| covarr::cphf::search(t, k, q, n, false, work, &mut rng, &mut stop));
            f.map(|f| {
                let a = f.expand();
                let how = format!(
                    "covering perfect hash family CPHF({n}; {k}, {q}, {t}){}, {} rows",
                    if f.affine { " in Sherwood's affine form" } else { "" },
                    a.rows()
                );
                (a, f, how)
            })
        }
        None => covarr::cphf::construct(t, k, q, usize::MAX, work, &mut rng, &mut stop),
    };
    let Some((a, f, how)) = found else {
        eprintln!("covarr: no family found within the work budget (--cphf-work, --time)");
        return Ok(false);
    };
    if !verify_uniform(&a, t).ok() {
        return Err("internal error: the expanded array does not verify".into());
    }
    if !o.quiet {
        eprintln!("covarr: CA({};{t},{k},{q}) from {how}", a.rows());
    }
    let mut comments = vec![format!("covarr cphf: {how}; family rows (vectors over GF({q})^{t}, first coordinate first):")];
    comments.extend(f.to_lines());
    emit(o, &a.to_certificate(t, &comments))?;
    Ok(true)
}

/// A covering array from a covarr certificate, or from a plain table (one
/// row per line, symbols separated by spaces, `NA` or `-` for any symbol;
/// the strength from `-t`, the symbol counts from the largest symbol in
/// each column).
fn read_array(o: &Opts, path: &str, rng: &mut covarr::rng::Rng) -> Result<(Array, usize), String> {
    let text = read(path)?;
    let first = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).find(|l| !l.is_empty()).unwrap_or("");
    if first.starts_with("ca ") {
        return Array::parse_certificate(&text).map_err(|e| format!("{path}: {}", e.0));
    }
    if !o.t_given {
        return Err(format!("{path} is a plain table: give the strength with -t"));
    }
    let mut cells: Vec<Vec<Option<u16>>> = Vec::new();
    for l in text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty()) {
        let row = l
            .split_whitespace()
            .map(|x| if x == "NA" || x == "-" { Ok(None) } else { x.parse::<u16>().map(Some).map_err(|_| format!("{path}: bad symbol `{x}`")) })
            .collect::<Result<Vec<_>, _>>()?;
        if cells.first().is_some_and(|r| r.len() != row.len()) {
            return Err(format!("{path}: rows of different lengths"));
        }
        cells.push(row);
    }
    let k = cells.first().map_or(0, |r| r.len());
    let levels: Vec<u16> = (0..k).map(|c| cells.iter().filter_map(|r| r[c]).max().map_or(1, |m| m + 1)).collect();
    let rows: Vec<Vec<Sym>> =
        cells.iter().map(|r| r.iter().zip(&levels).map(|(x, &v)| x.map_or_else(|| rng.below(v as usize) as Sym, |y| y as Sym)).collect()).collect();
    Ok((Array::from_rows(levels, &rows), o.t))
}

fn cmd_extend(o: &Opts) -> Result<bool, String> {
    let [path] = o.pos.as_slice() else {
        return Err("usage: covarr extend <in.ca|table> [--add N] [--level W] [--steps S] [--moves M] [--keep] [-t N]".into());
    };
    let mut rng = covarr::rng::Rng::new(o.seed);
    let (mut a, t) = read_array(o, path, &mut rng)?;
    if t < 2 || a.cols() < t {
        return Err(format!("{path}: need strength >= 2 and at least t columns"));
    }
    if !verify_uniform(&a, t).ok() {
        return Err(format!("{path} is not a covering array of strength {t}"));
    }
    let (k0, n0) = (a.cols(), a.rows());
    let w = o.level.unwrap_or_else(|| *a.levels().iter().max().unwrap());
    let moves = o.moves.unwrap_or(1_000_000);
    let mut stop = Race(o.time.map(|s| Instant::now() + Duration::from_secs_f64(s)), &std::sync::atomic::AtomicBool::new(false));
    for _ in 0..o.add {
        let (b, st) = covarr::extend::add_column(&a, t, w, o.steps, &mut rng, &mut stop);
        let added = b.rows();
        a = if o.keep {
            b
        } else {
            let p = Problem { levels: b.levels().to_vec(), strength: t, ..Default::default() };
            let prep = p.prepare().map_err(|e| e.to_string())?;
            let opt = Options { seed: o.seed, max_moves: moves, patience: (moves / 4).max(1), ..Default::default() };
            covarr::engine::reduce(&prep, &p, b, &opt, &mut rng, &mut stop).0
        };
        if !o.quiet {
            eprintln!(
                "covarr: column {}: the new column leaves {} (group, symbol) pairs, {} extra rows -> {added} rows{}",
                a.cols(),
                st.uncovered,
                st.extra_rows,
                if o.keep { String::new() } else { format!(", {} after row deletion", a.rows()) }
            );
        }
    }
    if !verify_uniform(&a, t).ok() {
        return Err("internal error: the extended array does not verify".into());
    }
    if !o.quiet {
        eprintln!("covarr: CA({};{t},{},..) from {path} ({n0} rows, {k0} columns)", a.rows(), a.cols());
    }
    let comments = vec![format!(
        "covarr {} extend {path}: {} column(s) added to {n0} rows x {k0} columns; seed={} steps={} moves={}{}",
        env!("CARGO_PKG_VERSION"),
        o.add,
        o.seed,
        o.steps,
        moves,
        if o.keep { " keep" } else { "" }
    )];
    emit(o, &a.to_certificate(t, &comments))?;
    Ok(true)
}

/// Stops at a deadline or once another worker has succeeded.
struct Race<'a>(Option<Instant>, &'a std::sync::atomic::AtomicBool);

impl covarr::anneal::Stop for Race<'_> {
    fn expired(&mut self) -> bool {
        self.1.load(std::sync::atomic::Ordering::Relaxed) || self.0.is_some_and(|d| Instant::now() >= d)
    }
}

fn cmd_coset(o: &Opts) -> Result<bool, String> {
    if o.pos.len() != 5 {
        return Err("usage: covarr coset <t> <k> <v> <d> <m>".into());
    }
    let n = |i: usize, what: &str| o.pos[i].parse::<usize>().map_err(|_| format!("bad {what}"));
    let (t, k, v, d, m) = (n(0, "t")?, n(1, "k")?, n(2, "v")? as u16, n(3, "d")?, n(4, "m")?);
    let rows = (v as usize).checked_pow(d as u32).and_then(|q| q.checked_mul(m)).ok_or("too many rows")?;
    let t0 = Instant::now();
    let deadline = o.time.map(|s| t0 + Duration::from_secs_f64(s));
    let moves = o.moves.unwrap_or(if o.time.is_some() { u64::MAX } else { 50_000_000 });
    let done = std::sync::atomic::AtomicBool::new(false);
    // First the balanced generators with the quotient tabu over the leaders
    // (deterministic: seed and work budget), then the annealer over generator
    // and leaders, racing seeds S..S+P-1.
    let work = o.coset_work.unwrap_or(1_000_000_000);
    for z in covarr::coset::zero_options(k, v, d) {
        let gens = covarr::coset::balanced_generator(k, v, d, z);
        let mut rng = covarr::rng::Rng::new(o.seed);
        let r = covarr::coset::leaders_tabu_run(t, k, v, &gens, m, u64::MAX, work, 8, &mut rng, &mut Race(deadline, &done));
        if let Some(a) = r.array {
            if !verify_uniform(&a, t).ok() {
                return Err("internal error: result failed verification".into());
            }
            if !o.quiet {
                eprintln!(
                    "covarr: CA({rows};{t},{k},{v}) as {m} cosets of a balanced {d}-dim. code with {z} zero columns, leader tabu, {} steps ({:.2}s)",
                    r.steps,
                    t0.elapsed().as_secs_f64()
                );
            }
            let how = format!("covarr {} coset t={t} k={k} v={v} d={d} m={m} balanced zeros={z} leader-tabu seed={}", env!("CARGO_PKG_VERSION"), o.seed);
            return emit(o, &a.to_certificate(t, &[how])).map(|_| true);
        }
    }
    let found: std::sync::Mutex<Option<(u64, Array)>> = std::sync::Mutex::new(None);
    std::thread::scope(|s| {
        for i in 0..o.threads.max(1) as u64 {
            let (done, found) = (&done, &found);
            s.spawn(move || {
                let seed = o.seed + i;
                let mut rng = covarr::rng::Rng::new(seed);
                let kn = covarr::coset::Knobs { gen_every: 2, ..Default::default() };
                if let Some(a) = covarr::coset::search_with(t, k, v, d, m, moves, 100_000, kn, &mut rng, &mut Race(deadline, done)) {
                    done.store(true, std::sync::atomic::Ordering::Relaxed);
                    let mut f = found.lock().unwrap();
                    if f.as_ref().is_none_or(|(s0, _)| seed < *s0) {
                        *f = Some((seed, a));
                    }
                }
            });
        }
    });
    let Some((seed, a)) = found.into_inner().unwrap() else {
        if !o.quiet {
            eprintln!("covarr: no CA({rows};{t},{k},{v}) of {m} cosets found ({:.2}s)", t0.elapsed().as_secs_f64());
        }
        return Ok(false);
    };
    if !verify_uniform(&a, t).ok() {
        return Err("internal error: result failed verification".into());
    }
    if !o.quiet {
        eprintln!("covarr: CA({rows};{t},{k},{v}) as {m} cosets of a {d}-dim. code, seed {seed} ({:.2}s)", t0.elapsed().as_secs_f64());
    }
    let how = format!("covarr {} coset t={t} k={k} v={v} d={d} m={m} seed={seed}", env!("CARGO_PKG_VERSION"));
    emit(o, &a.to_certificate(t, &[how])).map(|_| true)
}

fn cmd_verify(o: &Opts) -> Result<bool, String> {
    if o.pos.is_empty() {
        return Err("usage: covarr verify <file.ca> [more.ca ...]".into());
    }
    let mut all_ok = true;
    for path in &o.pos {
        let (a, t_claim) = Array::parse_certificate(&read(path)?).map_err(|e| format!("{path}: {e}"))?;
        let t = if o.t_given { o.t } else { t_claim };
        let t0 = Instant::now();
        let r = verify_uniform(&a, t);
        let shape = match a.uniform_level() {
            Some(v) => format!("CA({};{t},{},{v})", a.rows(), a.cols()),
            None => format!("CA({};{t},{:?})", a.rows(), a.levels()),
        };
        if r.ok() {
            println!("OK   {path} {shape} {} tuples covered ({:.3}s)", r.required, t0.elapsed().as_secs_f64());
        } else {
            let (cols, syms) = r.example.unwrap();
            println!("FAIL {path} {shape} {} of {} tuples missing, e.g. columns {cols:?} symbols {syms:?}", r.missing, r.required);
            all_ok = false;
        }
    }
    Ok(all_ok)
}

/// Row deletion with annealing repair, started from a complete table.
fn reduce_from(o: &Opts, p: &Problem, a: Array) -> Result<Array, String> {
    let prep = p.prepare().map_err(|e| e.to_string())?;
    let moves = o.moves.unwrap_or(4_000_000);
    let opt = Options { seed: o.seed, max_moves: moves, patience: (moves / 4).max(1), ..Default::default() };
    let mut rng = covarr::rng::Rng::new(o.seed);
    let mut stop = Race(o.time.map(|s| Instant::now() + Duration::from_secs_f64(s)), &std::sync::atomic::AtomicBool::new(false));
    Ok(covarr::engine::reduce(&prep, p, a, &opt, &mut rng, &mut stop).0)
}

fn cmd_shrink(o: &Opts) -> Result<bool, String> {
    match o.pos.as_slice() {
        [ca] => shrink_certificate(o, ca),
        [model, tests] => shrink_table(o, model, tests),
        _ => Err("usage: covarr shrink <model.txt> <tests.tsv> [--subset]  or  covarr shrink <in.ca> [--subset]".into()),
    }
}

fn shrink_certificate(o: &Opts, path: &str) -> Result<bool, String> {
    let (a, t) = Array::parse_certificate(&read(path)?).map_err(|e| format!("{path}: {}", e.0))?;
    if !verify_uniform(&a, t).ok() {
        return Err(format!("{path} is not a covering array of strength {t}"));
    }
    let n0 = a.rows();
    let b = if o.subset {
        let sp = covarr::space::Space::uniform(a.levels(), t).map_err(|_| "too many t-way tuples")?;
        let keep = covarr::shrink::subset(&a, &sp, |_| true);
        let rows: Vec<Vec<Sym>> = keep.iter().map(|&r| a.row(r).to_vec()).collect();
        Array::from_rows(a.levels().to_vec(), &rows)
    } else {
        reduce_from(o, &Problem { levels: a.levels().to_vec(), strength: t, ..Default::default() }, a)?
    };
    if !verify_uniform(&b, t).ok() {
        return Err("internal error: the result does not verify".into());
    }
    if !o.quiet {
        eprintln!("covarr: {n0} rows -> {} rows, still a covering array of strength {t}", b.rows());
    }
    let how = if o.subset { "subset".to_string() } else { format!("seed={} moves={}", o.seed, o.moves.unwrap_or(4_000_000)) };
    emit(o, &b.to_certificate(t, &[format!("covarr {} shrink {path}: {n0} -> {} rows; {how}", env!("CARGO_PKG_VERSION"), b.rows())]))?;
    Ok(true)
}

fn shrink_table(o: &Opts, model_path: &str, tests_path: &str) -> Result<bool, String> {
    let m = Model::parse(&read(model_path)?, o.separator, o.case_sensitive).map_err(|e| format!("{model_path}: {e}"))?;
    let text = read(tests_path)?;
    // Columns that are not parameters (expected results, ids, notes) are
    // ignored for coverage and kept as they are by --subset.
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let Some(header) = lines.first() else {
        return Err(format!("{tests_path}: empty table"));
    };
    let known: Vec<bool> = header.split('\t').map(|h| m.param_index(h.trim()).is_some()).collect();
    let pick = |l: &str| l.split('\t').zip(known.iter().chain(core::iter::repeat(&false))).filter(|&(_, &k)| k).map(|(c, _)| c).collect::<Vec<_>>().join("\t");
    let filtered: String = lines.iter().map(|l| pick(l) + "\n").collect();
    let rows = m.parse_rows(&filtered).map_err(|e| format!("{tests_path}: {e}"))?;
    let p = m.problem(o.t);
    let prep = p.prepare().map_err(|e| e.to_string())?;
    for (i, r) in rows.iter().enumerate() {
        if let Some(c) = r.iter().position(|&x| x == covarr::constraint::UNSET) {
            return Err(format!("{tests_path}: test {} leaves `{}` empty; shrink needs complete rows", i + 1, m.params[c].name));
        }
        if !prep.cons.is_empty() && !prep.cons.valid(r) {
            return Err(format!("{tests_path}: test {} violates the model's constraints", i + 1));
        }
    }
    let a = Array::from_rows(m.levels(), &rows);
    let required = |g: u32| prep.excluded.is_empty() || !prep.excluded[g as usize];
    let rep = verify_space(&a, &prep.space, required);
    let n0 = a.rows();
    if o.subset {
        let keep = covarr::shrink::subset(&a, &prep.space, required);
        if !o.quiet {
            eprintln!(
                "covarr: {n0} tests -> {} tests, the same {}-way coverage ({} of {} required tuples{})",
                keep.len(),
                o.t,
                rep.required - rep.missing,
                rep.required,
                if rep.missing > 0 { "; the table misses the rest, `covarr check` shows one" } else { "" }
            );
        }
        let mut out = String::from(*header);
        out.push('\n');
        for &r in &keep {
            out.push_str(lines[r + 1]);
            out.push('\n');
        }
        emit(o, &out)?;
        return Ok(true);
    }
    if rep.missing > 0 {
        return Err(format!(
            "{tests_path} misses {} of {} required {}-way tuples: complete it first (covarr gen {model_path} --seeds {tests_path}), or use --subset to keep what it covers",
            rep.missing, rep.required, o.t
        ));
    }
    let b = reduce_from(o, &p, a)?;
    let check = verify_space(&b, &prep.space, required);
    if check.missing > 0 || (!prep.cons.is_empty() && (0..b.rows()).any(|r| !prep.cons.valid(b.row(r)))) {
        return Err("internal error: the result does not verify".into());
    }
    if !o.quiet {
        eprintln!("covarr: {n0} tests -> {} tests, the same {}-way coverage ({} required tuples)", b.rows(), o.t, rep.required);
    }
    emit(o, &render(o, &m, &b, &format!("shrink {model_path} {tests_path}"))?)?;
    Ok(true)
}

fn cmd_check(o: &Opts) -> Result<bool, String> {
    if o.pos.len() != 2 {
        return Err("usage: covarr check <model.txt> <tests.tsv>".into());
    }
    let (model_path, table_path) = (&o.pos[0], &o.pos[1]);
    let m = Model::parse(&read(model_path)?, o.separator, o.case_sensitive).map_err(|e| format!("{model_path}: {e}"))?;
    let rows = m.parse_rows_numbered(&read(table_path)?).map_err(|e| format!("{table_path}: {e}"))?;
    let p = m.problem(o.t);
    let prep = p.prepare().map_err(|e| e.to_string())?;
    let mut a = Array::new(m.levels());
    // (line, what is wrong) for rows that break a constraint or leave a cell empty.
    let mut bad: Vec<(usize, String)> = Vec::new();
    let mut invalid = 0;
    let mut incomplete = 0;
    for (line, r) in &rows {
        if r.contains(&covarr::constraint::UNSET) {
            incomplete += 1;
            let empty: Vec<&str> = r.iter().zip(&m.params).filter(|(x, _)| **x == covarr::constraint::UNSET).map(|(_, p)| p.name.as_str()).collect();
            bad.push((*line, format!("not counted: no value for {}", empty.join(", "))));
            continue;
        }
        if !prep.cons.is_empty() && !prep.cons.valid(r) {
            // A row that cannot run tests nothing: reported, not counted.
            invalid += 1;
            let why: Vec<String> = m.violations(r).into_iter().map(|ci| constraint_desc(&m, ci, model_path)).collect();
            bad.push((*line, format!("not counted: breaks {}", why.join("; and "))));
            continue;
        }
        a.push_row(r as &[Sym]);
    }
    let required = |g: u32| prep.excluded.is_empty() || !prep.excluded[g as usize];
    let rep = verify_space(&a, &prep.space, required);
    println!(
        "{} rows: {} violate constraints, {} incomplete; {} of {} required {}-way{} tuples missing (lower bound {} rows)",
        rows.len(),
        invalid,
        incomplete,
        rep.missing,
        rep.required,
        o.t,
        if m.submodels.is_empty() { "" } else { " and sub-model" },
        prep.lower_bound
    );
    for w in model_warnings(&m, model_path) {
        println!("warning: {w}");
    }
    const SHOW_BAD: usize = 10;
    for (line, why) in bad.iter().take(SHOW_BAD) {
        println!("{table_path}: line {line}: {why}");
    }
    if bad.len() > SHOW_BAD {
        println!("{table_path}: {} more rows with problems", bad.len() - SHOW_BAD);
    }
    let name = |cols: &[usize], syms: &[Sym]| -> String {
        cols.iter().zip(syms).map(|(&c, &x)| format!("{}={}", m.params[c].name, m.params[c].values[x as usize].names[0])).collect::<Vec<_>>().join(", ")
    };
    match o.missing {
        None => {
            if let Some((cols, syms)) = &rep.example {
                println!("e.g. missing: {}", name(cols, syms));
            }
        }
        Some(limit) => {
            let list = missing_tuples(&a, &prep.space, required, limit);
            for (cols, syms) in &list {
                println!("missing: {}", name(cols, syms));
            }
            if (list.len() as u64) < rep.missing {
                println!("... {} more (--missing all lists every one)", rep.missing - list.len() as u64);
            }
        }
    }
    Ok(invalid == 0 && incomplete == 0 && rep.missing == 0)
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    }
    let (cmd, rest) = match args[0].as_str() {
        "gen" | "ca" | "construct" | "cphf" | "extend" | "shrink" | "coset" | "verify" | "check" => (args[0].clone(), &args[1..]),
        _ => ("pict".to_string(), &args[..]),
    };
    let o = match parse_args(rest) {
        Ok(o) => o,
        Err(e) => cli::usage_error(e),
    };
    let res = match cmd.as_str() {
        "gen" | "pict" => match o.pos.first() {
            Some(p) => cmd_gen(&o, &p.clone()).map(|_| true),
            None => Err("missing model file".into()),
        },
        "ca" => cmd_ca(&o).map(|_| true),
        "construct" => cmd_construct(&o).map(|_| true),
        "cphf" => cmd_cphf(&o),
        "extend" => cmd_extend(&o),
        "shrink" => cmd_shrink(&o),
        "coset" => cmd_coset(&o),
        "verify" => cmd_verify(&o),
        "check" => cmd_check(&o),
        _ => unreachable!(),
    };
    match res {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("covarr: {e}");
            ExitCode::from(2)
        }
    }
}
