//! covarr command line.
use std::io::Write as _;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use covarr::array::{Array, Sym};
use covarr::engine::{Options, Problem};
use covarr::model::Model;
use covarr::par::{ParOptions, generate_parallel};
use covarr::seeds::Constructor;
use covarr::verify::{verify_space, verify_uniform};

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
  --threads P        worker threads (default 1; deterministic for a fixed P and --moves)
  --seeds FILE       PICT seeding file (tab-separated; rows that must appear)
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
    time: Option<f64>,
    threads: usize,
    seeds: Option<String>,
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
        time: None,
        threads: 1,
        seeds: None,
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

fn run_problem(p: &Problem, o: &Opts) -> Result<covarr::engine::Outcome, String> {
    let (opt, po) = options(o);
    let t0 = Instant::now();
    let quiet = o.quiet;
    let out = generate_parallel(p, &opt, &po, &mut |pr| {
        if !quiet {
            eprintln!("covarr: {} rows after {:.2}s", pr.rows, pr.elapsed.as_secs_f64());
        }
    })
    .map_err(|e| e.to_string())?;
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
    let mut p = m.problem(o.t);
    if let Some(sf) = &o.seeds {
        p.seeds = m.parse_rows(&read(sf)?).map_err(|e| format!("{sf}: {e}"))?;
    }
    let out = run_problem(&p, o)?;
    let text = match o.format.as_str() {
        "tsv" => m.format_tsv(&out.array),
        "csv" => m.format_tsv(&out.array).replace('\t', ","),
        "json" => {
            let mut s = String::from("[\n");
            for r in 0..out.array.rows() {
                s.push_str("  {");
                for (c, &x) in out.array.row(r).iter().enumerate() {
                    if c > 0 {
                        s.push_str(", ");
                    }
                    let v = &m.params[c].values[x as usize];
                    s.push_str(&format!("{}: {}", json_str(&m.params[c].name), json_str(&format!("{}{}", if v.negative { "~" } else { "" }, v.names[0]))));
                }
                s.push_str(if r + 1 < out.array.rows() { "},\n" } else { "}\n" });
            }
            s.push_str("]\n");
            s
        }
        "ca" => out.array.to_certificate(o.t, &[format!("covarr {} gen {}", env!("CARGO_PKG_VERSION"), model_path)]),
        f => return Err(format!("unknown format {f}")),
    };
    emit(o, &text)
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
    let out = run_problem(&p, o)?;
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

fn cmd_check(o: &Opts) -> Result<bool, String> {
    if o.pos.len() != 2 {
        return Err("usage: covarr check <model.txt> <tests.tsv>".into());
    }
    let m = Model::parse(&read(&o.pos[0])?, o.separator, o.case_sensitive).map_err(|e| format!("{}: {e}", o.pos[0]))?;
    let rows = m.parse_rows(&read(&o.pos[1])?).map_err(|e| format!("{}: {e}", o.pos[1]))?;
    let p = m.problem(o.t);
    let prep = p.prepare().map_err(|e| e.to_string())?;
    let mut a = Array::new(m.levels());
    let mut invalid = 0;
    let mut incomplete = 0;
    for r in &rows {
        if r.contains(&covarr::constraint::UNSET) {
            incomplete += 1;
            continue;
        }
        if !prep.cons.is_empty() && !prep.cons.valid(r) {
            invalid += 1;
        }
        a.push_row(r as &[Sym]);
    }
    let rep = verify_space(&a, &prep.space, |g| prep.excluded.is_empty() || !prep.excluded[g as usize]);
    println!(
        "{} rows: {} violate constraints, {} incomplete; {} of {} required {}-way tuples missing (lower bound {} rows)",
        rows.len(),
        invalid,
        incomplete,
        rep.missing,
        rep.required,
        o.t,
        prep.lower_bound
    );
    if let Some((cols, syms)) = rep.example {
        let desc: Vec<String> = cols.iter().zip(&syms).map(|(&c, &x)| format!("{}={}", m.params[c].name, m.params[c].values[x as usize].names[0])).collect();
        println!("e.g. missing: {}", desc.join(", "));
    }
    Ok(invalid == 0 && incomplete == 0 && rep.missing == 0)
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    }
    let (cmd, rest) = match args[0].as_str() {
        "gen" | "ca" | "construct" | "cphf" | "extend" | "coset" | "verify" | "check" => (args[0].clone(), &args[1..]),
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
