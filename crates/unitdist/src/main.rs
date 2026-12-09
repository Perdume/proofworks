//! `unitdist` command line. See README.md.
#![forbid(unsafe_code)]

use std::fs;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::time::Instant;
use unitdist::cnf::coloring_cnf;
use unitdist::drup::{Checker, read_cnf};
use unitdist::graph::{Graph, PointSet};
use unitdist::split::{Star, canonical_words, check_cover, check_tree};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
unitdist - check unit-distance graph claims: exact unit edges in Q(zeta_n), symmetry case
splits, DRUP/DRAT refutations of coloring formulas, coloring certificates

usage:
unitdist graph FILE [--exact-all-pairs] [--colors K]
                                               vertices, exact unit edges, triangles, coloring check;
                                               --colors K: the file must hold a proper coloring with
                                               at most K colors
unitdist edges FILE                            print the edge list (i j per line)
unitdist rotation FILE --step K                is rotation by xi^K an automorphism? orbit sizes
unitdist cnf FILE --colors K [--units 'L..']   k-coloring formula (DIMACS) on stdout
unitdist star FILE --colors K --step R --ring-start U [--center C] [--cubes CUBES]
                                               check a rotation star split; with CUBES, check that
                                               its cubes cover every case and print their units
unitdist critical FILE --colors K --step R --certs CERTS
                                               check vertex-criticality certificates: each line
                                               `v c_0 ... c_{V-1}` is a proper K-coloring of G - v
                                               (c_v ignored); with the rotation xi^R every vertex
                                               must lie in the orbit of a certified v
unitdist drup CNF PROOF|- [--core OUT] [--trim OUT]
                                               check a DRUP/DRAT proof that CNF is unsatisfiable;
                                               --core writes the 1-based indices of the CNF clauses
                                               the refutation uses (one per line); --trim writes the
                                               proof cut down to the lemmas it uses (PROOF must be
                                               a file, it is read twice)

FILE format: header `<label> <n> <d> <D> <V>`, then V rows of d integers (optional color):
the point (c0 + c1 xi + ... + c_{d-1} xi^{d-1}) / D with xi = exp(2 pi i / n).
CUBES format: one cube per line, `<word> [split literals...]` (word: ring colors, e.g. 2223434).

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 the claim checks out, 1 it does not (improper coloring, proof rejected,
cover or certificates incomplete), 2 usage error, unreadable or malformed input
";

/// Options that take a value, and flags, accepted by some command.
const VALUE_OPTIONS: &[&str] = &["--colors", "--step", "--units", "--ring-start", "--center", "--cubes", "--certs", "--core", "--trim"];
const FLAGS: &[&str] = &["--exact-all-pairs"];

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if VALUE_OPTIONS.contains(&a) {
            if i + 1 >= args.len() {
                cli::usage_error(format_args!("option '{a}' needs a value"));
            }
            i += 2;
            continue;
        }
        if a.len() > 1 && a.starts_with('-') && !FLAGS.contains(&a) {
            cli::usage_error(format_args!("unknown option '{a}'"));
        }
        i += 1;
    }
    match args.first().map(String::as_str) {
        None => cli::usage_error("missing command"),
        Some("graph" | "edges" | "rotation" | "cnf" | "star" | "critical" | "drup") => {}
        Some(c) => cli::usage_error(format_args!("unknown command '{c}'")),
    }
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("unitdist: {e}");
            ExitCode::from(2)
        }
    }
}

fn opt<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn num<T: std::str::FromStr>(args: &[String], name: &str) -> Result<T, String> {
    opt(args, name).ok_or(format!("missing {name}"))?.parse().map_err(|_| format!("bad value for {name}"))
}

fn load(path: &str) -> Result<(PointSet, Graph), String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let ps = PointSet::parse(&text).map_err(|e| format!("{path}: {e}"))?;
    let edges = ps.unit_edges(false).map_err(|e| e.to_string())?;
    let g = Graph::new(ps.len(), edges);
    Ok((ps, g))
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("");
    let out = io::stdout();
    let mut out = io::BufWriter::new(out.lock());
    match cmd {
        "graph" => {
            let path = args.get(1).ok_or("missing argument; try 'unitdist --help'")?;
            let (ps, mut g) = load(path)?;
            if flag(args, "--exact-all-pairs") {
                let all = ps.unit_edges(true).map_err(|e| e.to_string())?;
                if all != g.edges {
                    return Err(format!("float pre-filter missed edges: {} exact vs {} filtered", all.len(), g.edges.len()));
                }
                g = Graph::new(ps.len(), all);
                writeln!(out, "exact all-pairs check: every pair decided exactly, same edge set").ok();
            }
            writeln!(out, "{}: Q(zeta_{}) degree {}, denominator {}", ps.label, ps.field.n, ps.field.d, ps.den).ok();
            writeln!(out, "vertices {}  edges {}  triangles {}  max degree {}", ps.len(), g.edges.len(), g.triangles(), g.max_degree()).ok();
            if let Some(o) = ps.origin() {
                writeln!(out, "origin is vertex {o} (degree {})", g.adj[o].len()).ok();
            }
            let limit: Option<usize> = match opt(args, "--colors") {
                Some(_) => Some(num(args, "--colors")?),
                None => None,
            };
            match &ps.colors {
                Some(c) => {
                    let mut used: Vec<u32> = c.clone();
                    used.sort_unstable();
                    used.dedup();
                    if let Some((i, j)) = g.improper_edge(c) {
                        writeln!(out, "coloring: NOT proper, edge {i}-{j} has color {} at both ends", c[i]).ok();
                        return Ok(ExitCode::from(1));
                    }
                    writeln!(out, "coloring: proper, {} colors", used.len()).ok();
                    if let Some(k) = limit {
                        if used.len() > k {
                            writeln!(out, "coloring: uses {} colors, more than --colors {k}", used.len()).ok();
                            return Ok(ExitCode::from(1));
                        }
                        writeln!(out, "chromatic number <= {k} (certified by the coloring above)").ok();
                    }
                }
                None if limit.is_some() => {
                    writeln!(out, "coloring: --colors given but the file has no coloring").ok();
                    return Ok(ExitCode::from(1));
                }
                None => {}
            }
            Ok(ExitCode::SUCCESS)
        }
        "edges" => {
            let (_, g) = load(args.get(1).ok_or("missing argument; try 'unitdist --help'")?)?;
            for (i, j) in &g.edges {
                writeln!(out, "{i} {j}").ok();
            }
            Ok(ExitCode::SUCCESS)
        }
        "rotation" => {
            let (ps, g) = load(args.get(1).ok_or("missing argument; try 'unitdist --help'")?)?;
            let k: i64 = num(args, "--step")?;
            match ps.rotation_map(k).map_err(|e| e.to_string())? {
                None => {
                    writeln!(out, "rotation by xi^{k}: NOT a symmetry of the vertex set").ok();
                    Ok(ExitCode::from(1))
                }
                Some(m) => {
                    let auto = g.is_automorphism(&m);
                    let mut seen = vec![false; m.len()];
                    let mut sizes = std::collections::BTreeMap::new();
                    for s in 0..m.len() {
                        if seen[s] {
                            continue;
                        }
                        let mut len = 0;
                        let mut x = s;
                        while !seen[x] {
                            seen[x] = true;
                            x = m[x];
                            len += 1;
                        }
                        *sizes.entry(len).or_insert(0) += 1;
                    }
                    writeln!(out, "rotation by xi^{k}: automorphism {auto}; orbits by size {sizes:?}").ok();
                    Ok(if auto { ExitCode::SUCCESS } else { ExitCode::from(1) })
                }
            }
        }
        "cnf" => {
            let (ps, g) = load(args.get(1).ok_or("missing argument; try 'unitdist --help'")?)?;
            let k: u32 = num(args, "--colors")?;
            let units: Vec<i32> = match opt(args, "--units") {
                None => vec![],
                Some(s) => s.split_whitespace().map(|t| t.parse().map_err(|_| format!("bad unit {t}"))).collect::<Result<_, _>>()?,
            };
            let max = (ps.len() * k as usize) as i32;
            if units.iter().any(|&u| u == 0 || u.abs() > max) {
                return Err("unit literal out of range".into());
            }
            out.write_all(coloring_cnf(ps.len(), &g.edges, k, &units).as_bytes()).map_err(|e| e.to_string())?;
            Ok(ExitCode::SUCCESS)
        }
        "star" => {
            let (ps, g) = load(args.get(1).ok_or("missing argument; try 'unitdist --help'")?)?;
            let k: u32 = num(args, "--colors")?;
            let step: i64 = num(args, "--step")?;
            let u: usize = num(args, "--ring-start")?;
            let center: usize = match opt(args, "--center") {
                Some(c) => c.parse().map_err(|_| "bad --center")?,
                None => ps.origin().ok_or("no --center and the origin is not a vertex")?,
            };
            let star = Star::new(&ps, &g, k, step, center, u).map_err(|e| e.to_string())?;
            let m = star.ring.len();
            let ring_edges = star.ring.iter().enumerate().flat_map(|(a, &x)| star.ring[a + 1..].iter().map(move |&y| (x, y))).filter(|&(x, y)| g.adj[x].binary_search(&y).is_ok()).count();
            let canon = canonical_words(m, k);
            writeln!(out, "star: center {center}, ring {:?} (orbit of {u} under xi^{step}), {ring_edges} edges inside the ring", star.ring).ok();
            writeln!(out, "rotation is an automorphism fixing the center; {} canonical ring words for {k} colors", canon.len()).ok();
            if let Some(path) = opt(args, "--cubes") {
                let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
                let mut by_word: std::collections::BTreeMap<Vec<u32>, Vec<Vec<i32>>> = Default::default();
                for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                    let mut it = line.split_whitespace();
                    let w = it.next().unwrap();
                    let word: Vec<u32> = w.chars().map(|ch| ch.to_digit(10).ok_or(format!("bad word {w}"))).collect::<Result<_, _>>()?;
                    if word.len() != m || word.iter().any(|&c| c < 2 || c > k) {
                        return Err(format!("word {w} must have {m} colors in 2..={k}"));
                    }
                    let extra: Vec<i32> = it.map(|t| t.parse().map_err(|_| format!("bad literal {t}"))).collect::<Result<_, _>>()?;
                    by_word.entry(word).or_default().push(extra);
                }
                let words: Vec<Vec<u32>> = by_word.keys().cloned().collect();
                if let Err(w) = check_cover(&words, m, k) {
                    writeln!(out, "cover: FAIL, ring word {w:?} is not covered").ok();
                    return Ok(ExitCode::from(1));
                }
                for (w, cubes) in &by_word {
                    if let Err(e) = check_tree(cubes, k) {
                        writeln!(out, "cover: FAIL, word {w:?}: {e}").ok();
                        return Ok(ExitCode::from(1));
                    }
                }
                let total: usize = by_word.values().map(|c| c.len()).sum();
                writeln!(out, "cover: OK, {} ring words, {total} cubes, every coloring with center color 1 is covered up to symmetry", words.len()).ok();
                for (w, cubes) in &by_word {
                    for extra in cubes {
                        let mut units = star.units(w);
                        units.extend(extra);
                        let ws: String = w.iter().map(|c| c.to_string()).collect();
                        let us: Vec<String> = units.iter().map(|x| x.to_string()).collect();
                        writeln!(out, "cube {ws} {}", us.join(" ")).ok();
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "critical" => {
            let (ps, g) = load(args.get(1).ok_or("missing argument; try 'unitdist --help'")?)?;
            let k: u32 = num(args, "--colors")?;
            let step: i64 = num(args, "--step")?;
            let path = opt(args, "--certs").ok_or("missing --certs")?;
            let map = ps.rotation_map(step).map_err(|e| e.to_string())?.ok_or("rotation is not a symmetry")?;
            if !g.is_automorphism(&map) {
                return Err("rotation is not an automorphism".into());
            }
            let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            let mut certified = vec![false; g.n];
            let mut count = 0;
            for (ln, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#')) {
                let vals: Vec<i64> = line.split_whitespace().map(|t| t.parse().map_err(|_| format!("line {}: bad integer", ln + 1))).collect::<Result<_, _>>()?;
                if vals.len() != g.n + 1 || vals[0] < 0 || vals[0] as usize >= g.n {
                    return Err(format!("line {}: expected a vertex and {} colors", ln + 1, g.n));
                }
                let v = vals[0] as usize;
                let col: Vec<i64> = vals[1..].to_vec();
                for (u, &c) in col.iter().enumerate() {
                    if u != v && !(0..k as i64).contains(&c) {
                        return Err(format!("line {}: vertex {u} has color {c}, not in 0..{k}", ln + 1));
                    }
                }
                if let Some(&(a, b)) = g.edges.iter().find(|&&(a, b)| a != v && b != v && col[a] == col[b]) {
                    writeln!(out, "certificate for v={v}: NOT proper, edge {a}-{b}").ok();
                    return Ok(ExitCode::from(1));
                }
                // the rotation maps G - v onto G - rho^i(v)
                let mut x = v;
                loop {
                    certified[x] = true;
                    x = map[x];
                    if x == v {
                        break;
                    }
                }
                count += 1;
            }
            let missing: Vec<usize> = (0..g.n).filter(|&x| !certified[x]).collect();
            if !missing.is_empty() {
                writeln!(out, "critical: {count} certificates, but no certificate covers vertices {:?}", &missing[..missing.len().min(10)]).ok();
                return Ok(ExitCode::from(1));
            }
            writeln!(out, "critical: {count} proper {k}-colorings of G - v; with the rotation they cover all {} vertices, so every proper induced subgraph is {k}-colorable", g.n).ok();
            Ok(ExitCode::SUCCESS)
        }
        "drup" => {
            let cnf_path = args.get(1).ok_or("missing argument; try 'unitdist --help'")?;
            let proof_path = args.get(2).ok_or("missing argument; try 'unitdist --help'")?;
            let t = Instant::now();
            let core_out = opt(args, "--core");
            let trim_out = opt(args, "--trim");
            if trim_out.is_some() && proof_path == "-" {
                return Err("--trim needs the proof as a file (it is read twice)".into());
            }
            let mut ch = if core_out.is_some() || trim_out.is_some() { Checker::with_core() } else { Checker::new() };
            let f = fs::File::open(cnf_path).map_err(|e| format!("{cnf_path}: {e}"))?;
            let (v, c) = read_cnf(&mut ch, f).map_err(|e| e.to_string())?;
            let res = if proof_path == "-" {
                ch.check_proof(io::stdin().lock())
            } else {
                let mut f = fs::File::open(proof_path).map_err(|e| format!("{proof_path}: {e}"))?;
                let mut head = [0u8; 2];
                let n = f.read(&mut head).map_err(|e| e.to_string())?;
                if n == 2 && head == [0x1f, 0x8b] {
                    return Err("the proof is gzip-compressed; pipe it in: zcat PROOF | unitdist drup CNF -".into());
                }
                let f = fs::File::open(proof_path).map_err(|e| e.to_string())?;
                ch.check_proof(f)
            };
            let s = &ch.stats;
            writeln!(out, "c formula: {v} variables, {c} clauses").ok();
            writeln!(
                out,
                "c lemmas {} (rup {}, rat {}, trivial {}, after conflict {}), deletions {} (ignored {}, missing {})",
                s.lemmas, s.rup, s.rat, s.trivial, s.after_conflict, s.deleted, s.deletions_ignored, s.deletions_missing
            )
            .ok();
            writeln!(out, "c checked in {:.2} s", t.elapsed().as_secs_f64()).ok();
            match res {
                Ok(()) => {
                    if let Some(path) = core_out {
                        let core = ch.core().ok_or("no core: a RAT step was used, or tracking failed")?;
                        let text: String = core.iter().map(|i| format!("{}\n", i + 1)).collect();
                        fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
                        writeln!(out, "c core: {} of {} formula clauses, written to {path}", core.len(), c).ok();
                    }
                    if let Some(path) = trim_out {
                        let f = fs::File::open(proof_path).map_err(|e| e.to_string())?;
                        let w = io::BufWriter::new(fs::File::create(path).map_err(|e| format!("{path}: {e}"))?);
                        let kept = ch.trim(f, w).map_err(|e| e.to_string())?;
                        writeln!(out, "c trimmed proof: {kept} of {} lemmas, written to {path}", ch.stats.lemmas).ok();
                    }
                    writeln!(out, "s VERIFIED UNSAT").ok();
                    Ok(ExitCode::SUCCESS)
                }
                Err(e) => {
                    writeln!(out, "s NOT VERIFIED: {e}").ok();
                    Ok(ExitCode::from(1))
                }
            }
        }
        _ => cli::usage_error("unknown command"),
    }
}
