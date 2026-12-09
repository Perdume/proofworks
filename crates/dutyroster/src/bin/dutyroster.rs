//! `dutyroster`: make next month's shift roster, check a roster, write the printable .xlsx.

use std::process::ExitCode;

use dutyroster::model::{self, Model, Roster};
use dutyroster::wasm::{check_op, progress_json, solve_json, wcnf_op, xlsx_op};
use dutyroster::{describe, legend};

const USAGE: &str = "\
dutyroster: next month's shift roster, made on this computer

usage:
  dutyroster solve MODEL.json [--seconds S] [--polls N] [--json] [-o ROSTER.json]
      Make the roster. Prints it with what it breaks (shortfalls, unmet requests).
      --seconds  time limit (default 20); --polls N  deterministic budget instead
      --json     the full report the web page uses
      -o         write the roster as {\"rows\": [...]} for check and xlsx
  dutyroster check MODEL.json ROSTER.json [--json]
      Check a roster (for example one edited by hand) against every rule.
  dutyroster xlsx MODEL.json ROSTER.json [-o OUT.xlsx] [--title TEXT]
      Write the printable workbook (roster with colors, counts, a sheet of problems).
  dutyroster wcnf MODEL.json [-o OUT.wcnf]
      Write the rules as weighted MaxSAT (DIMACS WCNF) for any MaxSAT solver.

MODEL.json is the settings file the web page saves (crates/dutyroster/README.md).
exit status: 0 every hard rule holds, 1 the roster breaks a hard rule or none was
found, 2 usage or I/O error";

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

fn write(path: &str, data: &[u8]) -> Result<(), String> {
    std::fs::write(path, data).map_err(|e| format!("{path}: {e}"))
}

fn print_roster(m: &Model, r: &Roster) {
    let width = m.people.iter().map(|p| p.name.chars().count()).max().unwrap_or(2).max(2);
    let mut head = format!("{:width$} ", "");
    for d in 0..m.days {
        head.push_str(&format!("{:>3}", m.date(d).2));
    }
    println!("{head}");
    for (p, person) in m.people.iter().enumerate() {
        let pad = width - person.name.chars().count();
        let mut line = format!("{}{} ", person.name, " ".repeat(pad));
        for d in 0..m.days {
            line.push_str(&format!("{:>3}", m.code_name(r.cells[p][d])));
        }
        println!("{line}");
    }
    println!("({})", legend(m));
}

fn print_check(m: &Model, r: &Roster) -> bool {
    let c = model::check(m, r);
    if c.violations.is_empty() {
        println!("정한 조건을 모두 지켰어요.");
    }
    for v in &c.violations {
        println!("{} {}", if v.hard { "[꼭]" } else { "[가능하면]" }, describe(m, v));
    }
    println!("벌점 {} / 꼭 지킬 조건 위반 {}", c.cost, c.hard_units);
    c.valid()
}

fn run(args: &[String]) -> Result<bool, String> {
    let cmd = args.first().map(String::as_str).ok_or("give a command: solve, check, xlsx or wcnf")?;
    let mut pos: Vec<&str> = Vec::new();
    let (mut json, mut out, mut seconds, mut polls, mut title) = (false, None, None, None, None);
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        let mut val = |n: &str| it.next().cloned().ok_or(format!("{n} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "-o" | "--out" => out = Some(val("-o")?),
            "--seconds" => seconds = Some(val("--seconds")?.parse::<f64>().map_err(|_| "--seconds needs a number")?),
            "--polls" => polls = Some(val("--polls")?.parse::<u64>().map_err(|_| "--polls needs a whole number")?),
            "--title" => title = Some(val("--title")?),
            s if s.starts_with('-') => return Err(format!("unknown option {s:?}")),
            s => pos.push(s),
        }
    }
    match (cmd, pos.as_slice()) {
        ("solve", [model_path]) => {
            let src = read(model_path)?;
            let mut opts = String::from("{");
            if let Some(s) = seconds {
                opts.push_str(&format!("\"seconds\":{s}"));
            }
            if let Some(p) = polls {
                if opts.len() > 1 {
                    opts.push(',');
                }
                opts.push_str(&format!("\"polls\":{p}"));
            }
            if let Ok(a) = std::env::var("DUTYROSTER_ALGORITHM") {
                if opts.len() > 1 {
                    opts.push(',');
                }
                opts.push_str(&format!("\"algorithm\":{}", dutyroster::json::string(&a)));
            }
            opts.push('}');
            let t0 = std::time::Instant::now();
            let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
            let mut last_shown = 0usize;
            let mut progress = |cost: u64, m: &Model, r: &Roster| {
                let _ = progress_json(m, cost, r);
                last_shown += 1;
                if !json {
                    eprintln!("  더 나은 근무표: 벌점 {cost}");
                }
            };
            let report = solve_json(&src, &opts, &mut now, &mut progress)?;
            let m = model::model_from_json(&src).map_err(|e| e.0)?;
            let j = dutyroster::json::parse(&report).ok_or("internal: report is not JSON")?;
            let rows = j.get("result").and_then(|r| r.get("rows"));
            let roster = match rows {
                Some(rows) => {
                    let text = format!("{{\"rows\":{}}}", json_array_text(rows));
                    Some((model::roster_from_json(&m, &text).map_err(|e| e.0)?, text))
                }
                None => None,
            };
            if let (Some(path), Some((_, text))) = (&out, &roster) {
                write(path, text.as_bytes())?;
            }
            if json {
                println!("{report}");
                return Ok(j
                    .get("result")
                    .and_then(|r| r.get("valid"))
                    .and_then(dutyroster::json::Json::as_bool)
                    .unwrap_or(false));
            }
            let status = j.get("status").and_then(dutyroster::json::Json::as_str).unwrap_or("");
            match &roster {
                None => {
                    println!("시간 안에 근무표를 찾지 못했어요.");
                    Ok(false)
                }
                Some((r, _)) => {
                    print_roster(&m, r);
                    println!(
                        "{}",
                        match status {
                            "optimal" => "더 좋은 근무표는 없어요(최적).",
                            "best" => "시간 안에 찾은 가장 좋은 근무표예요.",
                            _ => "꼭 지킬 조건끼리 맞지 않아, 가장 적게 어기는 근무표예요.",
                        }
                    );
                    Ok(print_check(&m, r))
                }
            }
        }
        ("check", [model_path, roster_path]) => {
            let (ms, rs) = (read(model_path)?, read(roster_path)?);
            if json {
                let report = check_op(&ms, &rs)?;
                println!("{report}");
                let j = dutyroster::json::parse(&report).ok_or("internal: report is not JSON")?;
                return Ok(j.get("valid").and_then(dutyroster::json::Json::as_bool).unwrap_or(false));
            }
            let m = model::model_from_json(&ms).map_err(|e| e.0)?;
            let r = model::roster_from_json(&m, &rs).map_err(|e| e.0)?;
            Ok(print_check(&m, &r))
        }
        ("xlsx", [model_path, roster_path]) => {
            let (ms, mut rs) = (read(model_path)?, read(roster_path)?);
            if let Some(t) = &title {
                let trimmed = rs.trim_end().trim_end_matches('}').to_string();
                rs = format!("{trimmed},\"title\":{}}}", dutyroster::json::string(t));
            }
            let (meta, bytes) = xlsx_op(&ms, &rs)?;
            let j = dutyroster::json::parse(&meta).ok_or("internal: meta is not JSON")?;
            let name = j.get("filename").and_then(dutyroster::json::Json::as_str).unwrap_or("roster.xlsx").to_string();
            let path = out.unwrap_or(name);
            write(&path, &bytes)?;
            eprintln!("{path}: {} bytes", bytes.len());
            Ok(true)
        }
        ("wcnf", [model_path]) => {
            let (meta, bytes) = wcnf_op(&read(model_path)?)?;
            match out {
                Some(p) => {
                    write(&p, &bytes)?;
                    eprintln!("{p}: {meta}");
                }
                None => {
                    use std::io::Write as _;
                    // a closed pipe (`| head`) is not an error
                    let _ = std::io::stdout().write_all(&bytes);
                }
            }
            Ok(true)
        }
        _ => Err(format!("unknown command or wrong number of files: {cmd}")),
    }
}

/// Re-serializes a parsed JSON array of arrays of strings (the roster rows).
fn json_array_text(j: &dutyroster::json::Json) -> String {
    use dutyroster::json::Json;
    match j {
        Json::Array(a) => format!("[{}]", a.iter().map(json_array_text).collect::<Vec<_>>().join(",")),
        Json::String(s) => dutyroster::json::string(s),
        _ => String::from("null"),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some("-V" | "--version") => {
            println!("dutyroster {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("dutyroster: {e}");
            ExitCode::from(2)
        }
    }
}
