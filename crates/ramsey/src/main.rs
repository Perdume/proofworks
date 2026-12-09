//! `ramsey` command-line tool. Run without arguments for usage.

use ramsey::cnf::{self, Cnf, CycleType};
use ramsey::drat;
use ramsey::extend::ExtProblem;
use ramsey::graph::{Graph, bits, parse_graph6_lines};
use ramsey::iso;
use ramsey::swap;
use std::collections::HashSet;
use std::io::Write;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
ramsey - small Ramsey numbers: (S,T)-graph checks, one-vertex extension, canonical
labelling, symmetric Ramsey CNF and a streaming DRAT proof checker

usage:
ramsey check S T FILE.g6...            every graph is an (S,T)-graph (no K_S, no independent T-set)
ramsey extend S T FILE.g6 [--certify] [--complements]
                                       count one-vertex extensions of each graph; with --certify,
                                       every graph with none gets a RUP refutation that is then
                                       checked by the DRAT checker
ramsey canon FILE.g6 [--aut] [--complements]
                                       canonical graph6 of each graph (--aut: and |Aut|)
ramsey enumerate S T NMAX [--threads T] [--out DIR]
                                       all (S,T)-graphs up to isomorphism, order by order, by
                                       one-vertex extension + canonical labelling; prints counts
ramsey swap K S T FILE.g6 [--threads T] [--limit M]
                                       K-swap neighbourhood: delete every K-subset of vertices of
                                       every graph, re-extend by K vertices (and by K+1), and
                                       report graphs outside FILE + complements
ramsey swap-at S T FILE.g6 INDEX V...       one subgraph: graph INDEX (1-based) minus vertices V...; prints
                                       one-vertex extensions, re-extensions by |V| and by |V|+1
ramsey sym-cases N                     cycle types of prime-order automorphisms on N vertices
ramsey sym-cnf N S T P K [--degree LO HI] [--sb|--sb2|--sb3]
                                       DIMACS for (S,T,N)-graphs with an automorphism made of K
                                       P-cycles and N-KP fixed points (P=1,K=0: plain formula);
                                       --degree: every degree in LO..HI; --sb: symmetry breaking
                                       (cnf::add_symmetry_breaking); --sb2: also sort the cycles;
                                       --sb3: also sort cycles 1.. by their edges to cycle 0
ramsey sym-check N S T P K PROOF [--degree LO HI] [--sb|--sb2|--sb3]
                                       rebuild that formula and check a DRAT proof of it
                                       (PROOF may be - for stdin; text or binary DRAT)
ramsey cube-check N S T P K PROOF [--degree LO HI] [--sb|--sb2|--sb3] [--threads N]
                                       the same for a cube-and-conquer certificate: text DRAT
                                       cut by `c cube L1 .. Lm 0` lines, one refutation of the
                                       formula plus those units per cube; the cubes must be the
                                       leaves of a complete decision tree
ramsey cube-cover RECIPE               check that the cubes of a recipe (lines `L1 .. Lm 0 ...`,
                                       research/ramsey/cube.py) form a complete decision tree
ramsey drat FORMULA.cnf PROOF          check a DRAT proof of a DIMACS formula
ramsey -h | --help                     this text
ramsey -V | --version                  the version

exit status: 0 the check passed (or the command finished), 1 a graph failed the check or
a proof was rejected, 2 usage or input error
";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    }
    let r = match args[0].as_str() {
        "check" => cmd_check(&args[1..]),
        "extend" => cmd_extend(&args[1..]),
        "canon" => cmd_canon(&args[1..]),
        "enumerate" => cmd_enumerate(&args[1..]),
        "swap" => cmd_swap(&args[1..]),
        "swap-at" => cmd_swap_at(&args[1..]),
        "sym-cases" => cmd_sym_cases(&args[1..]),
        "sym-cnf" => cmd_sym_cnf(&args[1..]),
        "sym-check" => cmd_sym_check(&args[1..]),
        "cube-check" => cmd_cube_check(&args[1..]),
        "cube-cover" => cmd_cube_cover(&args[1..]),
        "drat" => cmd_drat(&args[1..]),
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(true)
        }
        other => Err(format!("unknown command {other:?}\n{USAGE}")),
    };
    match r {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("ramsey: {e}");
            ExitCode::from(2)
        }
    }
}

fn num(s: &str) -> Result<usize, String> {
    s.parse().map_err(|_| format!("not a number: {s:?}"))
}

fn read_graphs(path: &str) -> Result<Vec<Graph>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    parse_graph6_lines(&text).map_err(|(line, e)| format!("{path}:{line}: {e}"))
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn opt(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn positional(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--threads" || a == "--limit" {
            i += 2;
            continue;
        }
        if a == "--degree" {
            i += 3;
            continue;
        }
        if a.starts_with("--") {
            i += 1;
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

fn threads(args: &[String]) -> usize {
    opt(args, "--threads")
        .and_then(|t| t.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1))
}

fn cmd_check(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() < 3 {
        return Err("check S T FILE...".into());
    }
    let (s, t) = (num(&pos[0])?, num(&pos[1])?);
    let mut ok = true;
    for path in &pos[2..] {
        let gs = read_graphs(path)?;
        let mut bad = 0usize;
        let mut orders = std::collections::BTreeMap::new();
        let mut edges = (usize::MAX, 0usize);
        let mut degs = (u32::MAX, 0u32);
        for (i, g) in gs.iter().enumerate() {
            *orders.entry(g.n()).or_insert(0usize) += 1;
            let e = g.edge_count();
            edges = (edges.0.min(e), edges.1.max(e));
            for v in 0..g.n() {
                degs = (degs.0.min(g.degree(v)), degs.1.max(g.degree(v)));
            }
            if let Some(c) = g.find_clique(s) {
                println!("{path}:{}: has K_{s} on {:?}", i + 1, bits(c).collect::<Vec<_>>());
                bad += 1;
            } else if let Some(c) = g.find_independent(t) {
                println!("{path}:{}: has independent {t}-set {:?}", i + 1, bits(c).collect::<Vec<_>>());
                bad += 1;
            }
        }
        println!(
            "{path}: {} graphs, orders {:?}, edges {}..={}, degrees {}..={}: {} are ({s},{t})-graphs, {bad} are not",
            gs.len(),
            orders,
            edges.0,
            edges.1,
            degs.0,
            degs.1,
            gs.len() - bad
        );
        ok &= bad == 0;
    }
    Ok(ok)
}

fn cmd_extend(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() != 3 {
        return Err("extend S T FILE".into());
    }
    let (s, t) = (num(&pos[0])?, num(&pos[1])?);
    let mut gs = read_graphs(&pos[2])?;
    if flag(args, "--complements") {
        let c: Vec<Graph> = gs.iter().map(|g| g.complement()).collect();
        gs.extend(c);
    }
    let certify = flag(args, "--certify");
    let t0 = Instant::now();
    let mut total_ext = 0u64;
    let mut none = 0usize;
    let mut lemmas = 0u64;
    let mut max_lemmas = 0u64;
    let mut nodes = 0u64;
    let mut all_ok = true;
    for (i, g) in gs.iter().enumerate() {
        let p = ExtProblem::new(g, s, t);
        let mut proof = Vec::new();
        let st = p.search(|_| true, if certify { Some(&mut proof) } else { None });
        nodes += st.nodes;
        total_ext += st.solutions;
        if st.solutions > 0 {
            println!("graph {}: {} one-vertex extensions", i + 1, st.solutions);
            continue;
        }
        none += 1;
        if certify {
            let cnf = p.to_cnf();
            let steps: Vec<drat::Step> = proof.into_iter().map(drat::Step::Add).collect();
            match drat::check(&cnf, &steps) {
                Ok(r) => {
                    lemmas += r.lemmas;
                    max_lemmas = max_lemmas.max(r.lemmas);
                }
                Err(e) => {
                    println!("graph {}: refutation rejected: {e}", i + 1);
                    all_ok = false;
                }
            }
        }
    }
    println!(
        "{} graphs: {none} have no one-vertex extension, {total_ext} extensions in total; {nodes} search nodes, {:.2}s",
        gs.len(),
        t0.elapsed().as_secs_f64()
    );
    if certify {
        println!(
            "refutations: {none} checked by the DRAT checker, {lemmas} RUP lemmas in total (largest {max_lemmas})"
        );
    }
    Ok(all_ok)
}

fn cmd_enumerate(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() != 3 {
        return Err("enumerate S T NMAX".into());
    }
    let (s, t, nmax) = (num(&pos[0])?, num(&pos[1])?, num(&pos[2])?);
    let nthreads = threads(args);
    let out_dir = opt(args, "--out");
    let t0 = Instant::now();
    let mut level: Vec<Graph> = vec![Graph::empty(1)];
    println!("n=1: 1");
    for n in 2..=nmax {
        let next_idx = AtomicUsize::new(0);
        let parts: Vec<HashSet<String>> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..nthreads)
                .map(|_| {
                    sc.spawn(|| {
                        let mut local: HashSet<String> = HashSet::new();
                        loop {
                            let i = next_idx.fetch_add(1, Ordering::Relaxed);
                            if i >= level.len() {
                                break;
                            }
                            let g = &level[i];
                            for m in ExtProblem::new(g, s, t).all_solutions() {
                                local.insert(iso::canonical_g6(&g.extend(m)));
                            }
                        }
                        local
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let mut all: HashSet<String> = HashSet::new();
        for p in parts {
            all.extend(p);
        }
        let mut v: Vec<String> = all.into_iter().collect();
        v.sort();
        println!("n={n}: {} ({:.1}s)", v.len(), t0.elapsed().as_secs_f64());
        if let Some(dir) = &out_dir {
            let path = format!("{dir}/r{s}{t}_{n}.g6");
            std::fs::write(&path, v.iter().map(|x| format!("{x}\n")).collect::<String>())
                .map_err(|e| format!("{path}: {e}"))?;
        }
        level = v.iter().map(|x| Graph::from_graph6(x).expect("own graph6")).collect();
        if level.is_empty() {
            println!("R({s},{t}) = {n}: no ({s},{t})-graph on {n} vertices");
            break;
        }
    }
    Ok(true)
}

fn cmd_canon(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() != 1 {
        return Err("canon FILE".into());
    }
    let mut gs = read_graphs(&pos[0])?;
    if flag(args, "--complements") {
        let c: Vec<Graph> = gs.iter().map(|g| g.complement()).collect();
        gs.extend(c);
    }
    for g in gs {
        match iso::canonical(&g, 1_000_000) {
            Some(c) => {
                if flag(args, "--aut") {
                    println!("{} {}", c.graph.to_graph6(), c.min_leaves);
                } else {
                    println!("{}", c.graph.to_graph6());
                }
            }
            None => return Err("leaf limit exceeded".into()),
        }
    }
    Ok(true)
}

fn cmd_swap(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() != 4 {
        return Err("swap K S T FILE".into());
    }
    let (k, s, t) = (num(&pos[0])?, num(&pos[1])?, num(&pos[2])?);
    let gs = read_graphs(&pos[3])?;
    let limit = opt(args, "--limit").map(|x| num(&x)).transpose()?.unwrap_or(usize::MAX);
    let nthreads = threads(args);
    let t0 = Instant::now();
    // Known set: the file and the complements (the complement of an (s,s)-graph is one too).
    let mut known: HashSet<String> = HashSet::new();
    for g in &gs {
        known.insert(iso::canonical_g6(g));
        if s == t {
            known.insert(iso::canonical_g6(&g.complement()));
        }
    }
    println!(
        "known set: {} graphs ({} in the file{})",
        known.len(),
        gs.len(),
        if s == t { " + complements" } else { "" }
    );
    let jobs: Vec<usize> = (0..gs.len().min(limit)).collect();
    let next = AtomicUsize::new(0);
    let subgraphs = AtomicU64::new(0);
    let ones_total = AtomicU64::new(0);
    let ones_max = AtomicU64::new(0);
    let reext = AtomicU64::new(0);
    let up = AtomicU64::new(0);
    let new_graphs: Mutex<HashSet<String>> = Mutex::new(HashSet::new());
    let up_graphs: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let done = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..nthreads {
            sc.spawn(|| {
                loop {
                    let j = next.fetch_add(1, Ordering::Relaxed);
                    if j >= jobs.len() {
                        break;
                    }
                    let g = &gs[jobs[j]];
                    let n = g.n();
                    cnf::for_each_combination(n, k, |del| {
                        let mut keep = g.all();
                        for &d in del {
                            keep &= !(1u64 << d);
                        }
                        let h = g.induced(keep);
                        let ones = swap::one_vertex_extensions(&h, s, t);
                        subgraphs.fetch_add(1, Ordering::Relaxed);
                        ones_total.fetch_add(ones.len() as u64, Ordering::Relaxed);
                        ones_max.fetch_max(ones.len() as u64, Ordering::Relaxed);
                        swap::multi_extensions(&h, &ones, k, s, t, |e| {
                            reext.fetch_add(1, Ordering::Relaxed);
                            let c = iso::canonical_g6(&e.build(&h));
                            if !known.contains(&c) {
                                new_graphs.lock().unwrap().insert(c);
                            }
                            true
                        });
                        swap::multi_extensions(&h, &ones, k + 1, s, t, |e| {
                            up.fetch_add(1, Ordering::Relaxed);
                            up_graphs.lock().unwrap().push(e.build(&h).to_graph6());
                            true
                        });
                    });
                    let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if d % 16 == 0 || d == jobs.len() {
                        eprintln!(
                            "  {d}/{} graphs, {} subgraphs, {:.0}s",
                            jobs.len(),
                            subgraphs.load(Ordering::Relaxed),
                            t0.elapsed().as_secs_f64()
                        );
                    }
                }
            });
        }
    });
    let new_graphs = new_graphs.into_inner().unwrap();
    let up_graphs = up_graphs.into_inner().unwrap();
    let nsub = subgraphs.load(Ordering::Relaxed);
    println!(
        "{k}-swap over {} graphs: {nsub} subgraphs on {} vertices; one-vertex extensions per subgraph: mean {:.2}, max {}",
        jobs.len(),
        gs.first().map(|g| g.n() - k).unwrap_or(0),
        ones_total.load(Ordering::Relaxed) as f64 / nsub.max(1) as f64,
        ones_max.load(Ordering::Relaxed)
    );
    println!(
        "re-extensions by {k} vertices: {} (labelled), new graphs outside the known set: {}",
        reext.load(Ordering::Relaxed),
        new_graphs.len()
    );
    for c in &new_graphs {
        println!("NEW {c}");
    }
    println!(
        "extensions by {} vertices (order {}): {}",
        k + 1,
        gs.first().map(|g| g.n() + 1).unwrap_or(0),
        up.load(Ordering::Relaxed)
    );
    for c in &up_graphs {
        println!("UP {c}");
    }
    println!("time {:.1}s on {nthreads} threads", t0.elapsed().as_secs_f64());
    std::io::stdout().flush().ok();
    Ok(true)
}

fn cmd_swap_at(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() < 5 {
        return Err("swap-at S T FILE INDEX V...".into());
    }
    let (s, t) = (num(&pos[0])?, num(&pos[1])?);
    let gs = read_graphs(&pos[2])?;
    let idx = num(&pos[3])?;
    let g = gs.get(idx.wrapping_sub(1)).ok_or("INDEX out of range")?;
    let mut keep = g.all();
    for v in &pos[4..] {
        let v = num(v)?;
        if v >= g.n() {
            return Err(format!("vertex {v} out of range"));
        }
        keep &= !(1u64 << v);
    }
    let k = pos.len() - 4;
    let h = g.induced(keep);
    let ones = swap::one_vertex_extensions(&h, s, t);
    let re = swap::multi_extensions(&h, &ones, k, s, t, |_| true);
    let up = swap::multi_extensions(&h, &ones, k + 1, s, t, |_| true);
    println!("ones={} reext={re} up={up}", ones.len());
    Ok(true)
}

fn cycle_type(pos: &[String]) -> Result<(CycleType, usize, usize), String> {
    let (n, s, t, p, k) = (num(&pos[0])?, num(&pos[1])?, num(&pos[2])?, num(&pos[3])?, num(&pos[4])?);
    if k * p > n || (p != 1 && !cnf::is_prime(p)) || (p == 1 && k != 0) || n > 64 {
        return Err(format!("bad cycle type n={n} p={p} k={k}"));
    }
    Ok((CycleType { n, p, k }, s, t))
}

fn build_sym(args: &[String], pos: &[String]) -> Result<Cnf, String> {
    let (ct, s, t) = cycle_type(pos)?;
    let mut sym = cnf::ramsey_symmetric(ct, s, t);
    if let Some(i) = args.iter().position(|a| a == "--degree") {
        let lo = num(args.get(i + 1).ok_or("--degree LO HI")?)?;
        let hi = num(args.get(i + 2).ok_or("--degree LO HI")?)?;
        cnf::add_degree_bounds(&mut sym, ct, lo, hi);
    }
    if flag(args, "--sb3") {
        cnf::add_symmetry_breaking_v3(&mut sym, ct);
    } else if flag(args, "--sb2") {
        cnf::add_symmetry_breaking_v2(&mut sym, ct);
    } else if flag(args, "--sb") {
        cnf::add_symmetry_breaking(&mut sym, ct);
    }
    Ok(sym.cnf)
}

fn cmd_sym_cases(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    let n = num(pos.first().ok_or("sym-cases N")?)?;
    println!("p\tk\tf\torbit_vars");
    for ct in cnf::prime_cycle_types(n) {
        let (_, nv) = cnf::orbit_numbering(ct);
        println!("{}\t{}\t{}\t{}", ct.p, ct.k, ct.fixed(), nv);
    }
    Ok(true)
}

fn cmd_sym_cnf(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() != 5 {
        return Err("sym-cnf N S T P K".into());
    }
    let c = build_sym(args, &pos)?;
    let out = std::io::stdout();
    let mut w = std::io::BufWriter::new(out.lock());
    w.write_all(c.to_dimacs().as_bytes()).map_err(|e| e.to_string())?;
    Ok(true)
}

fn open_proof(path: &str) -> Result<Box<dyn std::io::Read>, String> {
    if path == "-" {
        Ok(Box::new(std::io::stdin()))
    } else {
        Ok(Box::new(std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?))
    }
}

fn report(r: Result<drat::Report, drat::CheckError>, t0: Instant) -> Result<bool, String> {
    match r {
        Ok(r) => {
            println!(
                "VERIFIED: {} lemmas ({} RAT), {} deletions ({} unmatched, {} of reasons), {:.1}s",
                r.lemmas,
                r.rat_lemmas,
                r.deletions,
                r.missing_deletions,
                r.reason_deletions,
                t0.elapsed().as_secs_f64()
            );
            Ok(true)
        }
        Err(e) => {
            println!("REJECTED: {e}");
            Ok(false)
        }
    }
}

fn cmd_sym_check(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() != 6 {
        return Err("sym-check N S T P K PROOF".into());
    }
    let t0 = Instant::now();
    let c = build_sym(args, &pos[..5])?;
    println!("formula: {} variables, {} clauses", c.nvars, c.clauses.len());
    report(drat::check_reader(&c, open_proof(&pos[5])?), t0)
}

fn cmd_cube_check(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() != 6 {
        return Err("cube-check N S T P K PROOF".into());
    }
    let t0 = Instant::now();
    let c = build_sym(args, &pos[..5])?;
    println!("formula: {} variables, {} clauses", c.nvars, c.clauses.len());
    match ramsey::cube::check_cubes(&c, open_proof(&pos[5])?, threads(args)) {
        Ok(r) => {
            println!(
                "VERIFIED: {} cubes (complete decision tree, depth <= {}), {} lemmas ({} RAT), {} deletions ({} unmatched, {} of reasons kept), {:.1}s",
                r.cubes,
                r.max_depth,
                r.lemmas,
                r.rat_lemmas,
                r.deletions,
                r.missing_deletions,
                r.reason_deletions,
                t0.elapsed().as_secs_f64()
            );
            Ok(true)
        }
        Err(e) => {
            println!("REJECTED: {e}");
            Ok(false)
        }
    }
}

fn cmd_cube_cover(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    let path = pos.first().ok_or("cube-cover RECIPE")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut cubes = Vec::new();
    let mut up = 0;
    for (i, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('c') {
            continue;
        }
        let toks: Vec<&str> = t.split_whitespace().collect();
        let z = toks.iter().position(|&x| x == "0").ok_or(format!("{path}:{}: no 0", i + 1))?;
        let lits: Result<Vec<i32>, _> = toks[..z].iter().map(|x| x.parse::<i32>()).collect();
        cubes.push(lits.map_err(|_| format!("{path}:{}: bad literal", i + 1))?);
        if toks.get(z + 1) == Some(&"up") {
            up += 1;
        }
    }
    match ramsey::cube::check_cover(&cubes) {
        Ok(()) => {
            let depth = cubes.iter().map(|c| c.len()).max().unwrap_or(0);
            println!("COMPLETE: {} cubes ({up} refuted by propagation), depth <= {depth}", cubes.len());
            Ok(true)
        }
        Err(e) => {
            println!("INCOMPLETE: {e}");
            Ok(false)
        }
    }
}

fn cmd_drat(args: &[String]) -> Result<bool, String> {
    let pos = positional(args);
    if pos.len() != 2 {
        return Err("drat FORMULA PROOF".into());
    }
    let t0 = Instant::now();
    let text = std::fs::read_to_string(&pos[0]).map_err(|e| format!("{}: {e}", pos[0]))?;
    let c = Cnf::parse_dimacs(&text).map_err(|e| e.to_string())?;
    report(drat::check_reader(&c, open_proof(&pos[1])?), t0)
}
