//! `rostermodel`: roster rules to WCNF, solver output back to a roster, and rule checks.

use std::io::Write;
use std::process::ExitCode;

use rostermodel::{Model, Roster, capacity, check, decode, encode};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
rostermodel: shift-roster rules as weighted MaxSAT, and a rule checker

usage:
  rostermodel encode [--cnf] [-o OUT] MODEL.json
      Write the model as DIMACS WCNF (2022 format: `h` hard lines, `weight lits 0`
      soft lines), or with --cnf the hard clauses alone as `p cnf`. Sizes go to stderr.
  rostermodel decode MODEL.json SOLUTION
      Read a solver's answer (`v` bit string as `satkit maxsat` prints it, or `v`
      literal lines) and print the roster as JSON.
  rostermodel check [--json] MODEL.json ROSTER.json
      Check a roster against every rule: one line per violation in plain Korean,
      or a JSON report with --json.
  rostermodel capacity [--json] MODEL.json
      Compare the people the cover rules need with the days the people can work.
  rostermodel stats MODEL.json
      Encoding size as JSON (variables, hard and soft clauses, literals).

A file name of `-` reads standard input.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 ok (check: no violations; capacity: enough people), 1 violations
or not enough people, 2 usage or input error";

fn read(path: &str) -> Result<String, String> {
    let bytes = if path == "-" {
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut v).map_err(|e| format!("stdin: {e}"))?;
        v
    } else {
        std::fs::read(path).map_err(|e| format!("{path}: {e}"))?
    };
    String::from_utf8(bytes).map_err(|_| format!("{path}: not UTF-8 text"))
}

fn model(path: &str) -> Result<Model, String> {
    Model::from_json(&read(path)?).map_err(|e| format!("{path}: {e}"))
}

/// Solver output: a `v` bit string ("v 0110...") or `v` literal lines ("v 1 -2 3 0").
fn parse_solution(text: &str, nvars: usize) -> Result<Vec<bool>, String> {
    let mut bits = vec![false; nvars];
    let mut seen = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("s ") && line.contains("UNSAT") {
            return Err("the solver found no roster (hard rules cannot all hold)".into());
        }
        let Some(rest) = line.strip_prefix('v') else { continue };
        if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
            continue;
        }
        let toks: Vec<&str> = rest.split_whitespace().collect();
        if toks.len() == 1 && toks[0].len() > 1 && toks[0].bytes().all(|b| b == b'0' || b == b'1') {
            for (i, b) in toks[0].bytes().enumerate() {
                if i < nvars {
                    bits[i] = b == b'1';
                }
            }
            seen = true;
            continue;
        }
        for t in toks {
            let l: i64 = t.parse().map_err(|_| format!("bad literal '{t}' in solution"))?;
            if l == 0 {
                continue;
            }
            let v = l.unsigned_abs() as usize;
            if v <= nvars {
                bits[v - 1] = l > 0;
            }
            seen = true;
        }
    }
    if !seen {
        return Err("no `v` line in the solution".into());
    }
    Ok(bits)
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let mut flags = Vec::new();
    let mut out: Option<String> = None;
    let mut pos = Vec::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                i += 1;
                out = Some(args.get(i).ok_or("-o needs a file name")?.clone());
            }
            f if f.starts_with("--") => flags.push(f.to_string()),
            p => pos.push(p.to_string()),
        }
        i += 1;
    }
    let flag = |f: &str| flags.iter().any(|x| x == f);
    let known: &[&str] = match args[0].as_str() {
        "encode" => &["--cnf"],
        "check" | "capacity" => &["--json"],
        _ => &[],
    };
    if let Some(f) = flags.iter().find(|f| !known.contains(&f.as_str())) {
        return Err(format!("unknown option {f}\n\n{USAGE}"));
    }
    let need = |n: usize| -> Result<(), String> {
        if pos.len() == n { Ok(()) } else { Err(format!("{} needs {n} file name(s)\n\n{USAGE}", args[0])) }
    };
    match args[0].as_str() {
        "encode" => {
            need(1)?;
            let m = model(&pos[0])?;
            let (w, _) = encode(&m).map_err(|e| e.to_string())?;
            let text = if flag("--cnf") { w.hard_dimacs() } else { w.to_dimacs() };
            match out {
                Some(p) => std::fs::write(&p, text).map_err(|e| format!("{p}: {e}"))?,
                None => std::io::stdout().write_all(text.as_bytes()).map_err(|e| e.to_string())?,
            }
            eprintln!(
                "rostermodel: {} variables, {} hard clauses, {} soft clauses, {} literals",
                w.num_vars,
                w.hard.len(),
                w.soft.len(),
                w.hard.num_lits() + w.soft.num_lits()
            );
            Ok(ExitCode::SUCCESS)
        }
        "decode" => {
            need(2)?;
            let m = model(&pos[0])?;
            let (w, dec) = encode(&m).map_err(|e| e.to_string())?;
            let bits = parse_solution(&read(&pos[1])?, w.num_vars as usize)?;
            let r = decode(&dec, &bits).map_err(|e| e.to_string())?;
            println!("{}", r.to_json(&m));
            Ok(ExitCode::SUCCESS)
        }
        "check" => {
            need(2)?;
            let m = model(&pos[0])?;
            let r = Roster::from_json(&m, &read(&pos[1])?).map_err(|e| format!("{}: {e}", pos[1]))?;
            let rep = check(&m, &r).map_err(|e| e.to_string())?;
            if flag("--json") {
                // One line (CLI.md): hard rules broken are high, soft ones medium.
                let found: Vec<String> = rep
                    .violations
                    .iter()
                    .map(|v| {
                        let base = cli::finding_json(
                            &format!("rostermodel/{}", v.kind.as_str().replace('_', "-")),
                            if v.hard { "high" } else { "medium" },
                            &v.message,
                        );
                        format!("{},\"hard\":{},\"cost\":{}}}", &base[..base.len() - 1], v.hard, v.cost)
                    })
                    .collect();
                println!("{}", cli::json_line(&pos[1], rep.violations.is_empty(), &found, &rep.to_json(&m)));
            } else {
                for v in &rep.violations {
                    let tag = if v.hard { "반드시".to_string() } else { format!("비용 {}", v.cost) };
                    println!("[{tag}] {}", v.message);
                }
                println!(
                    "{}: 반드시 지킬 규칙 위반 {}건, 가능하면 지킬 규칙 비용 {}",
                    if rep.feasible() { "쓸 수 있는 근무표" } else { "쓸 수 없는 근무표" },
                    rep.hard,
                    rep.cost
                );
            }
            Ok(if rep.violations.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        "capacity" => {
            need(1)?;
            let m = model(&pos[0])?;
            let c = capacity(&m).map_err(|e| e.to_string())?;
            if flag("--json") {
                let found: Vec<String> = if c.bound == 0 {
                    Vec::new()
                } else {
                    vec![cli::finding_json("rostermodel/not-enough-people", "high", &c.message())]
                };
                println!("{}", cli::json_line(&pos[0], c.bound == 0, &found, &rostermodel::json::to_string(&c.to_value())));
            } else {
                println!("{}", c.message());
            }
            Ok(if c.bound == 0 { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        "stats" => {
            need(1)?;
            let m = model(&pos[0])?;
            let (w, _) = encode(&m).map_err(|e| e.to_string())?;
            println!(
                "{{\"variables\":{},\"cell_variables\":{},\"hard\":{},\"soft\":{},\"literals\":{},\"total_weight\":{}}}",
                w.num_vars,
                m.people.len() * m.days as usize * m.shifts.len(),
                w.hard.len(),
                w.soft.len(),
                w.hard.num_lits() + w.soft.num_lits(),
                w.total_weight()
            );
            Ok(ExitCode::SUCCESS)
        }
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("unknown command '{other}'\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    match run(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("rostermodel: {e}");
            ExitCode::from(2)
        }
    }
}
