//! `satkit`: SAT and MaxSAT from the command line, with proofs anyone can check.

use std::cell::Cell;
use std::io::Write;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

use satkit::dimacs::{self, parse_cnf_with_header, parse_wcnf_with_header};
use satkit::maxsat::{self, Algorithm, Hooks, Options, Outcome};
use satkit::proof::{DratFormat, ProofSink, encode_step};
use satkit::{Config, Limits, Lit, Restarts, Solver, Status, check_drat};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
satkit: SAT and MaxSAT with checkable answers

usage:
  satkit solve [--proof FILE] [--binary-proof] [--time SECONDS] [--conflicts N]
               [--assume \"LIT LIT ...\"] [--luby] [--stats] FILE.cnf
      Solve a DIMACS CNF. Prints `s SATISFIABLE` and `v` lines, `s UNSATISFIABLE`
      (with --assume: the failed assumptions as `c failed ...`), or `s UNKNOWN`
      when a limit stops it. --proof writes a DRAT proof (text, or binary with
      --binary-proof) that `satkit check` or drat-trim confirms.
  satkit check FILE.cnf PROOF
      Replay a DRAT proof (RUP steps) and confirm it derives the empty clause.
  satkit model FILE.cnf MODEL
      Confirm that the `v` lines in MODEL satisfy every clause.
  satkit maxsat [--time SECONDS] [--algo oll|linear] [--no-stratify] FILE.wcnf
      Weighted MaxSAT (WCNF, 2022 or old format; plain CNF = all soft weight 1).
      Prints `o COST` for each better solution, then `s OPTIMUM FOUND`,
      `s SATISFIABLE` (time ran out: best so far, with `c lower bound`),
      `s UNSATISFIABLE` (hard clauses) or `s UNKNOWN`, the model as a `v` bit
      string, and the violated soft clauses as `c violated ...`.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: solve 10 sat, 20 unsat, 0 unknown; maxsat 30 optimum, 10 feasible,
20 hard clauses unsatisfiable, 0 unknown; check/model 0 verified, 1 not;
2 usage or input error";

struct FileProof {
    out: std::io::BufWriter<std::fs::File>,
    format: DratFormat,
    buf: Vec<u8>,
    failed: Rc<Cell<bool>>,
}

impl FileProof {
    fn step(&mut self, delete: bool, c: &[Lit]) {
        self.buf.clear();
        encode_step(self.format, delete, c, &mut self.buf);
        if self.out.write_all(&self.buf).is_err() {
            self.failed.set(true);
        }
    }
}

impl ProofSink for FileProof {
    fn add(&mut self, c: &[Lit]) {
        self.step(false, c);
    }
    fn delete(&mut self, c: &[Lit]) {
        self.step(true, c);
    }
}

impl Drop for FileProof {
    fn drop(&mut self) {
        if self.out.flush().is_err() {
            self.failed.set(true);
        }
    }
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut b).map_err(|e| format!("stdin: {e}"))?;
        return Ok(b);
    }
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn parse_lits(s: &str) -> Result<Vec<Lit>, String> {
    s.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty() && *t != "0")
        .map(|t| t.parse::<i32>().ok().and_then(Lit::from_dimacs).ok_or_else(|| format!("bad literal {t:?}")))
        .collect()
}

fn deadline_fn(time: Option<f64>) -> impl FnMut() -> bool {
    let end = time.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
    move || end.is_some_and(|e| Instant::now() >= e)
}

fn cmd_solve(args: &[String]) -> Result<ExitCode, String> {
    let mut proof: Option<String> = None;
    let mut binary = false;
    let mut time = None;
    let mut conflicts = None;
    let mut assume = Vec::new();
    let mut luby = false;
    let mut stats = false;
    let mut file = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--proof" => proof = Some(it.next().ok_or("--proof needs a file")?.clone()),
            "--binary-proof" => binary = true,
            "--time" => time = Some(it.next().and_then(|t| t.parse::<f64>().ok()).ok_or("--time needs seconds")?),
            "--conflicts" => {
                conflicts = Some(it.next().and_then(|t| t.parse::<u64>().ok()).ok_or("--conflicts needs a number")?)
            }
            "--assume" => assume = parse_lits(it.next().ok_or("--assume needs literals")?)?,
            "--luby" => luby = true,
            "--stats" => stats = true,
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => file = Some(a.clone()),
        }
    }
    let file = file.ok_or("solve needs a CNF file")?;
    let t0 = Instant::now();
    let (cnf, header) = parse_cnf_with_header(&read(&file)?).map_err(|e| format!("{file}: {e}"))?;
    let mut config = Config::default();
    if luby {
        config.restarts = Restarts::Luby;
    }
    let mut s = Solver::with_config(config);
    let failed = Rc::new(Cell::new(false));
    if let Some(p) = &proof {
        let f = std::fs::File::create(p).map_err(|e| format!("{p}: {e}"))?;
        s.set_proof_sink(Box::new(FileProof {
            out: std::io::BufWriter::with_capacity(1 << 20, f),
            format: if binary { DratFormat::Binary } else { DratFormat::Text },
            buf: Vec::new(),
            failed: failed.clone(),
        }));
    }
    if header.clauses.is_some_and(|n| n != cnf.len() as u64) {
        println!("c warning: header says {} clauses, file has {}", header.clauses.unwrap(), cnf.len());
    }
    println!("c {} variables, {} clauses, {} literals", cnf.num_vars(), cnf.len(), cnf.num_lits());
    cnf.load_into(&mut s);
    let mut deadline = deadline_fn(time);
    let limits = Limits { conflicts, propagations: None };
    let status = s.solve_limited(&assume, limits, Some(&mut deadline));
    drop(s.take_proof_sink());
    if failed.get() {
        return Err(format!("{}: write failed", proof.unwrap()));
    }
    let st = s.stats();
    if stats {
        println!(
            "c conflicts {} decisions {} propagations {} restarts {} learned {} (avg {:.1} literals) deleted {}",
            st.conflicts,
            st.decisions,
            st.propagations,
            st.restarts,
            st.learned,
            st.learned_literals as f64 / st.learned.max(1) as f64,
            st.deleted
        );
    }
    println!("c time {:.3} s", t0.elapsed().as_secs_f64());
    let out = std::io::stdout();
    let mut out = out.lock();
    match status {
        Status::Sat => {
            let _ = writeln!(out, "s SATISFIABLE");
            let mut m = s.model().to_vec();
            m.resize(cnf.num_vars() as usize, false);
            let _ = out.write_all(&dimacs::write_model(&m));
            Ok(ExitCode::from(10))
        }
        Status::Unsat => {
            if !assume.is_empty() {
                let f: Vec<String> = s.failed_assumptions().iter().map(|l| l.to_string()).collect();
                let _ = writeln!(out, "c failed {}", f.join(" "));
            }
            let _ = writeln!(out, "s UNSATISFIABLE");
            Ok(ExitCode::from(20))
        }
        Status::Unknown => {
            let _ = writeln!(out, "s UNKNOWN");
            Ok(ExitCode::from(0))
        }
    }
}

fn cmd_check(args: &[String]) -> Result<ExitCode, String> {
    let [cnf_path, proof_path] = args else { return Err("check needs FILE.cnf PROOF".into()) };
    let cnf = dimacs::parse_cnf(&read(cnf_path)?).map_err(|e| format!("{cnf_path}: {e}"))?;
    let proof = read(proof_path)?;
    let t0 = Instant::now();
    match check_drat(&cnf, &proof) {
        Ok(r) => {
            println!(
                "c {} lemmas, {} deletions ({} ignored), refuted at step {}",
                r.lemmas,
                r.deletions,
                r.ignored_deletions,
                r.refuted_at.map_or("0 (formula)".to_string(), |s| s.to_string())
            );
            println!("c time {:.3} s", t0.elapsed().as_secs_f64());
            println!("s VERIFIED");
            Ok(ExitCode::SUCCESS)
        }
        Err(e) => {
            println!("c {e}");
            println!("s NOT VERIFIED");
            Ok(ExitCode::from(1))
        }
    }
}

fn cmd_model(args: &[String]) -> Result<ExitCode, String> {
    let [cnf_path, model_path] = args else { return Err("model needs FILE.cnf MODEL".into()) };
    let cnf = dimacs::parse_cnf(&read(cnf_path)?).map_err(|e| format!("{cnf_path}: {e}"))?;
    let m = dimacs::parse_model(&read(model_path)?, cnf.num_vars()).map_err(|e| format!("{model_path}: {e}"))?;
    let missing = m.iter().filter(|x| x.is_none()).count();
    let model: Vec<bool> = m.iter().map(|x| x.unwrap_or(false)).collect();
    match cnf.first_falsified(&model) {
        None => {
            if missing > 0 {
                println!("c {missing} variables unset (taken as false)");
            }
            println!("s VERIFIED");
            Ok(ExitCode::SUCCESS)
        }
        Some(i) => {
            let c: Vec<String> = cnf.clause(i).iter().map(|l| l.to_string()).collect();
            println!("c clause {} is false: {} 0", i + 1, c.join(" "));
            println!("s NOT VERIFIED");
            Ok(ExitCode::from(1))
        }
    }
}

fn cmd_maxsat(args: &[String]) -> Result<ExitCode, String> {
    let mut opts = Options::default();
    let mut time = None;
    let mut file = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--time" => time = Some(it.next().and_then(|t| t.parse::<f64>().ok()).ok_or("--time needs seconds")?),
            "--algo" => {
                opts.algorithm = match it.next().map(String::as_str) {
                    Some("oll") => Algorithm::Oll,
                    Some("linear") => Algorithm::Linear,
                    _ => return Err("--algo is oll or linear".into()),
                }
            }
            "--no-stratify" => opts.stratify = false,
            "--step-conflicts" => {
                opts.step_conflicts =
                    it.next().and_then(|t| t.parse::<u64>().ok()).ok_or("--step-conflicts needs a number")?
            }
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => file = Some(a.clone()),
        }
    }
    let file = file.ok_or("maxsat needs a WCNF file")?;
    let t0 = Instant::now();
    let (w, _) = parse_wcnf_with_header(&read(&file)?).map_err(|e| format!("{file}: {e}"))?;
    println!(
        "c {} variables, {} hard, {} soft (total weight {})",
        w.num_vars(),
        w.hard.len(),
        w.soft.len(),
        w.total_weight()
    );
    let mut deadline = deadline_fn(time);
    let mut improved = |c: u64, _: &[bool]| {
        println!("o {c}");
    };
    let mut hooks = Hooks { terminate: Some(&mut deadline), improved: Some(&mut improved) };
    let r = maxsat::solve(&w, &opts, &mut hooks);
    println!(
        "c time {:.3} s, {} SAT calls, {} cores, {:?}",
        t0.elapsed().as_secs_f64(),
        r.sat_calls,
        r.cores,
        r.algorithm
    );
    let code = match r.outcome {
        Outcome::Optimum => {
            println!("s OPTIMUM FOUND");
            30
        }
        Outcome::Feasible => {
            println!("c lower bound {}", r.lower_bound);
            println!("s SATISFIABLE");
            10
        }
        Outcome::HardUnsat => {
            println!("s UNSATISFIABLE");
            20
        }
        Outcome::Unknown => {
            println!("s UNKNOWN");
            0
        }
    };
    if r.cost.is_some() {
        let v: String = r.model.iter().map(|&b| if b { '1' } else { '0' }).collect();
        println!("v {v}");
        let vi: Vec<String> = r.violated.iter().map(|i| (i + 1).to_string()).collect();
        println!("c violated {} soft clauses: {}", r.violated.len(), vi.join(" "));
    }
    Ok(ExitCode::from(code))
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("solve") => cmd_solve(&args[1..]),
        Some("check") => cmd_check(&args[1..]),
        Some("model") => cmd_model(&args[1..]),
        Some("maxsat") => cmd_maxsat(&args[1..]),
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(c) => c,
        Err(e) => {
            eprintln!("satkit: {e}");
            ExitCode::from(2)
        }
    }
}
