//! `blockmodel`: elective blocks to WCNF, solver output back to a plan, plan checks and
//! reasons choices must be left out.

use std::io::Write;
use std::process::ExitCode;

use blockmodel::{Model, Plan, bound, check, decode, encode};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
blockmodel: high-school elective blocks (고교학점제 선택과목 블록·분반 편성) as weighted MaxSAT

usage:
  blockmodel encode [--cnf] [-o OUT] MODEL.json
      Write the model as DIMACS WCNF (2022 format: `h` hard lines, `weight lits 0`
      soft lines; the cost is the number of choices left out), or with --cnf the hard
      clauses alone as `p cnf`. Sizes go to stderr.
  blockmodel decode MODEL.json SOLUTION
      Read a solver's answer (`v` bit string as `satkit maxsat` prints it, or `v`
      literal lines) and print the plan as JSON.
  blockmodel check [--json] MODEL.json PLAN.json
      Check a plan against every rule: one line per problem in plain Korean, or a
      JSON report with --json.
  blockmodel bound [--json] MODEL.json
      Reasons some choices must be left out, before solving, each checkable by hand.
  blockmodel stats MODEL.json
      Model and encoding size as JSON.

A file name of `-` reads standard input.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 ok (check: no problem; bound: nothing must be left out), 1 problems
found or choices must be left out, 2 usage or input error";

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
            return Err("the solver found no plan (hard rules cannot all hold)".into());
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
        "check" | "bound" => &["--json"],
        _ => &[],
    };
    if let Some(f) = flags.iter().find(|f| !known.contains(&f.as_str())) {
        return Err(format!("unknown option {f}\n\n{USAGE}"));
    }
    if out.is_some() && args[0] != "encode" {
        return Err(format!("-o is only for encode\n\n{USAGE}"));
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
                "blockmodel: {} variables, {} hard clauses, {} soft clauses, {} literals",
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
            let plan = decode(&dec, &bits).map_err(|e| e.to_string())?;
            println!("{}", plan.to_json(&m));
            Ok(ExitCode::SUCCESS)
        }
        "check" => {
            need(2)?;
            let m = model(&pos[0])?;
            let plan = Plan::from_json(&m, &read(&pos[1])?).map_err(|e| format!("{}: {e}", pos[1]))?;
            let rep = check(&m, &plan).map_err(|e| format!("{}: {e}", pos[0]))?;
            if flag("--json") {
                // One line (CLI.md): hard rules broken are high, choices left out medium.
                let found: Vec<String> = rep
                    .violations
                    .iter()
                    .map(|v| {
                        cli::finding_with(
                            &format!("blockmodel/{}", v.kind.as_str().replace('_', "-")),
                            if v.hard { "high" } else { "medium" },
                            &v.message,
                            &format!("\"hard\":{},\"cost\":{}", v.hard, v.cost),
                        )
                    })
                    .collect();
                println!(
                    "{}",
                    cli::json_line(
                        &pos[1],
                        rep.violations.is_empty(),
                        &found,
                        &blockmodel::json::to_string(&rep.to_value())
                    )
                );
            } else {
                for v in &rep.violations {
                    let tag = if v.hard { "반드시".to_string() } else { format!("비용 {}", v.cost) };
                    println!("[{tag}] {}", v.message);
                }
                println!(
                    "{}: 반드시 지킬 규칙 위반 {}건, 넣지 못한 선택 {}개",
                    if rep.feasible() { "쓸 수 있는 편성표" } else { "쓸 수 없는 편성표" },
                    rep.hard,
                    rep.cost
                );
            }
            Ok(if rep.violations.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        "bound" => {
            need(1)?;
            let m = model(&pos[0])?;
            let b = bound(&m).map_err(|e| format!("{}: {e}", pos[0]))?;
            let msgs = b.messages(&m);
            if flag("--json") {
                let found: Vec<String> =
                    msgs.iter().map(|msg| cli::finding_json("blockmodel/must-drop", "high", msg)).collect();
                println!(
                    "{}",
                    cli::json_line(&pos[0], b.drops == 0, &found, &blockmodel::json::to_string(&b.to_value(&m)))
                );
            } else {
                for msg in &msgs {
                    println!("{msg}");
                }
                if b.drops == 0 {
                    println!("미리 찾은 걸림돌 없음 (풀어 봐야 압니다)");
                } else if m.allow_drop {
                    println!("어떤 편성이든 선택을 최소 {}개 넣지 못합니다", b.drops);
                } else {
                    println!("모든 선택을 넣는 편성은 없습니다");
                }
            }
            Ok(if b.drops == 0 { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        "stats" => {
            need(1)?;
            let m = model(&pos[0])?;
            let (w, _) = encode(&m).map_err(|e| e.to_string())?;
            let choices: usize = m.students.iter().map(|s| s.courses.len()).sum();
            println!(
                "{{\"blocks\":{},\"courses\":{},\"teachers\":{},\"students\":{},\"choices\":{},\"variables\":{},\"hard\":{},\"soft\":{},\"literals\":{}}}",
                m.blocks.len(),
                m.courses.len(),
                m.teachers.len(),
                m.students.len(),
                choices,
                w.num_vars,
                w.hard.len(),
                w.soft.len(),
                w.hard.num_lits() + w.soft.num_lits()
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
    let args: Vec<String> = cli::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("blockmodel: {e}");
            ExitCode::from(2)
        }
    }
}
