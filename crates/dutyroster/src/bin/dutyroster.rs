//! `dutyroster`: make next month's shift roster, check a roster, write the printable .xlsx.
//! Follows the workspace's command-line conventions (CLI.md).

use std::process::ExitCode;

#[rustfmt::skip]
#[path = "../cli_std.rs"]
mod cli;

use dutyroster::legend;
use dutyroster::model::{self, Model, Roster};
use dutyroster::wasm::{check_op, progress_json, solve_json, wcnf_op, xlsx_op};

const USAGE: &str = "\
dutyroster: next month's shift roster, made on this computer

usage:
  dutyroster solve MODEL.json [--seconds S] [--polls N] [--json] [-o ROSTER.json]
      Make the roster. Prints it with what it breaks (shortfalls, unmet requests).
      --seconds  time limit (default 20); --polls N  deterministic budget instead
      --json     one JSON line: input, ok, findings (every broken rule), then the
                 full report the web page uses
      -o         write the roster as {\"rows\": [...]} for check and xlsx
  dutyroster check MODEL.json ROSTER.json [--json]
      Check a roster (for example one edited by hand) against every rule.
  dutyroster xlsx MODEL.json ROSTER.json [-o OUT.xlsx] [--title TEXT]
      Write the printable workbook (roster with colors, counts, a sheet of problems).
  dutyroster wcnf MODEL.json [-o OUT.wcnf]
      Write the rules as weighted MaxSAT (DIMACS WCNF) for any MaxSAT solver.

MODEL.json is the settings file the web page saves (crates/dutyroster/README.md);
- reads it from standard input.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 every hard rule holds, 1 the roster breaks a hard rule, none was
found, or a file cannot be read as settings or a roster; 2 usage or I/O error";

/// Why a command did not finish: bad input (the input, why; exit 1, an `error` line with
/// `--json`) or a usage problem (exit 2).
enum Fail {
    Input(Vec<String>, String),
    Usage(String),
}

impl From<String> for Fail {
    fn from(e: String) -> Self {
        Fail::Usage(e)
    }
}

impl From<&str> for Fail {
    fn from(e: &str) -> Self {
        Fail::Usage(e.to_string())
    }
}

/// A finding per violation (`dutyroster/cover-min`, high for a hard rule).
fn findings(j: &dutyroster::json::Json) -> Vec<String> {
    use dutyroster::json::Json;
    let list = j.get("violations").and_then(Json::as_array).unwrap_or(&[]);
    list.iter()
        .map(|v| {
            let rule = v.get("rule").and_then(Json::as_str).unwrap_or("rule").replace('_', "-");
            let hard = v.get("hard").and_then(Json::as_bool).unwrap_or(false);
            let text = v.get("text").and_then(Json::as_str).unwrap_or("");
            let mut extra = Vec::new();
            for k in ["who", "day"] {
                if let Some(n) = v.get(k).and_then(Json::as_usize) {
                    extra.push(format!("\"{k}\":{n}"));
                }
            }
            let sev = if hard { "high" } else { "medium" };
            cli::finding_with(&format!("dutyroster/{rule}"), sev, text, &extra.join(","))
        })
        .collect()
}

/// Reads a file (`-`: standard input); an I/O error ends the program with exit 2.
fn read(path: &str) -> Result<String, Fail> {
    if path == "-" {
        return Ok(cli::read_stdin_text(USAGE));
    }
    Ok(std::fs::read_to_string(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}"))))
}

/// Writes a file; an I/O error ends the program with exit 2.
fn write(path: &str, data: &[u8]) -> Result<(), Fail> {
    std::fs::write(path, data).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
    Ok(())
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
        println!("{} {}", if v.hard { "[꼭]" } else { "[가능하면]" }, v.text);
    }
    println!("벌점 {} / 꼭 지킬 조건 위반 {}", c.cost, c.hard_units);
    c.valid()
}

fn run(args: &[String]) -> Result<bool, Fail> {
    let cmd = args.first().map(String::as_str).ok_or("give a command: solve, check, xlsx or wcnf")?;
    let mut pos: Vec<&str> = Vec::new();
    let (mut json, mut out, mut seconds, mut polls, mut title) = (false, None, None, None, None);
    let mut it = args[1..].iter();
    let mut rest = false;
    while let Some(a) = it.next() {
        if rest {
            pos.push(a);
            continue;
        }
        let mut val = |n: &str| it.next().cloned().ok_or(format!("{n} needs a value"));
        match a.as_str() {
            "--" => rest = true,
            "--json" => json = true,
            "-o" | "--out" => out = Some(val("-o")?),
            "--seconds" => seconds = Some(val("--seconds")?.parse::<f64>().map_err(|_| "--seconds needs a number")?),
            "--polls" => polls = Some(val("--polls")?.parse::<u64>().map_err(|_| "--polls needs a whole number")?),
            "--title" => title = Some(val("--title")?),
            "-" => pos.push(a),
            s if s.starts_with('-') => cli::usage_error(format_args!("unknown option '{s}'")),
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
            let bad = |e: String| Fail::Input(vec![model_path.to_string()], e);
            let m = model::model_from_json(&src).map_err(|e| bad(e.0))?;
            let report = solve_json(&src, &opts, &mut now, &mut progress).map_err(bad)?;
            let j = dutyroster::json::parse(&report).ok_or("internal: report is not JSON")?;
            let rows = j.get("result").and_then(|r| r.get("rows"));
            let roster = match rows {
                Some(rows) => {
                    let text = format!("{{\"rows\":{}}}", json_array_text(rows));
                    Some((
                        model::roster_from_json(&m, &text).map_err(|e| Fail::Usage(format!("internal: {}", e.0)))?,
                        text,
                    ))
                }
                None => None,
            };
            if let (Some(path), Some((_, text))) = (&out, &roster) {
                write(path, text.as_bytes())?;
            }
            if json {
                let result = j.get("result");
                let ok = result.and_then(|r| r.get("valid")).and_then(dutyroster::json::Json::as_bool).unwrap_or(false);
                let fs = result.map(findings).unwrap_or_default();
                println!("{}", cli::json_line(model_path, ok, &fs, &report));
                return Ok(ok);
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
            let bad = |e: String| Fail::Input(vec![model_path.to_string(), roster_path.to_string()], e);
            if json {
                let report = check_op(&ms, &rs).map_err(bad)?;
                let j = dutyroster::json::parse(&report).ok_or("internal: report is not JSON")?;
                let ok = j.get("valid").and_then(dutyroster::json::Json::as_bool).unwrap_or(false);
                let inputs = [model_path.to_string(), roster_path.to_string()];
                println!("{}", cli::json_line_all(&inputs, ok, &findings(&j), &report));
                return Ok(ok);
            }
            let m = model::model_from_json(&ms).map_err(|e| bad(e.0))?;
            let r = model::roster_from_json(&m, &rs).map_err(|e| bad(e.0))?;
            Ok(print_check(&m, &r))
        }
        ("xlsx", [model_path, roster_path]) => {
            let (ms, mut rs) = (read(model_path)?, read(roster_path)?);
            if let Some(t) = &title {
                let trimmed = rs.trim_end().trim_end_matches('}').to_string();
                rs = format!("{trimmed},\"title\":{}}}", dutyroster::json::string(t));
            }
            let (meta, bytes) =
                xlsx_op(&ms, &rs).map_err(|e| Fail::Input(vec![model_path.to_string(), roster_path.to_string()], e))?;
            let j = dutyroster::json::parse(&meta).ok_or("internal: meta is not JSON")?;
            let name = j.get("filename").and_then(dutyroster::json::Json::as_str).unwrap_or("roster.xlsx").to_string();
            let path = out.unwrap_or(name);
            write(&path, &bytes)?;
            eprintln!("{path}: {} bytes", bytes.len());
            Ok(true)
        }
        ("wcnf", [model_path]) => {
            let (meta, bytes) =
                wcnf_op(&read(model_path)?).map_err(|e| Fail::Input(vec![model_path.to_string()], e))?;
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
        _ => Err(Fail::Usage(format!("unknown command or wrong number of files: {cmd}"))),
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
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("give a command: solve, check, xlsx or wcnf");
    }
    if args[0] != "--" && args[0] != "-" {
        cli::reject_option(&args[0]);
    }
    let json = args.iter().take_while(|a| *a != "--").any(|a| a == "--json");
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(Fail::Input(input, e)) => {
            if json {
                let line = match input.as_slice() {
                    [one] => cli::json_line(one, false, &[], "{}"),
                    many => cli::json_line_all(many, false, &[], "{}"),
                };
                println!("{},\"error\":{}}}", &line[..line.len() - 1], cli::json_str(&e));
            } else {
                eprintln!("{}: {e}", cli::tool());
            }
            ExitCode::from(1)
        }
        Err(Fail::Usage(e)) => cli::usage_error(e),
    }
}
