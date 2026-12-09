//! `fname`: file name checks and rename plans from the command line. Nothing is renamed.
//!
//! ```text
//! fname check [--target T] NAME...          problems with each name (exit 1 if any error)
//! fname plan REQUEST.json|-                  plan JSON for a request (see fname::api)
//! fname plan [--target T] [--rule JSON]... [--roster FILE] [--var K=V]... NAME...
//!                                            the same from arguments, shown as a table
//! fname undo PLAN.json|-                     the undo plan of a plan
//! fname csv PLAN.json|-                      the plan's steps as CSV for Excel
//! fname match --roster FILE NAME...          who on the roster each name belongs to
//! fname table                                the rule table and its sources (JSON)
//! ```
//!
//! T is windows, macos, linux, onedrive or all (default all). `--json` prints JSON instead of
//! a table for `check`, `plan` (with names) and `match`.

use std::io::Read;
use std::process::ExitCode;

use fname::api;
use fname::json;
use fname::{Level, Os};

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  fname check [--target T] [--json] NAME...\n  fname plan REQUEST.json|-\n  \
         fname plan [--target T] [--rule JSON]... [--roster FILE] [--var K=V]... [--json] NAME...\n  \
         fname undo PLAN.json|-\n  fname csv PLAN.json|-\n  fname match --roster FILE [--json] NAME...\n  fname table\n\
         T: windows, macos, linux, onedrive, all (default all)"
    );
    ExitCode::from(2)
}

fn read_arg(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map_err(|e| format!("stdin: {e}"))?;
        Ok(s)
    } else {
        std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
    }
}

struct Opts {
    target: Os,
    json: bool,
    rules: Vec<String>,
    roster: Option<String>,
    vars: Vec<(String, String)>,
    names: Vec<String>,
}

fn opts(args: &[String]) -> Result<Opts, String> {
    let mut o =
        Opts { target: Os::All, json: false, rules: Vec::new(), roster: None, vars: Vec::new(), names: Vec::new() };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let mut value = || -> Result<String, String> {
            i += 1;
            args.get(i).cloned().ok_or_else(|| format!("{a} needs a value"))
        };
        match a.as_str() {
            "--target" | "-t" => {
                let v = value()?;
                o.target = Os::parse(&v).ok_or_else(|| format!("unknown target: {v}"))?;
            }
            "--json" => o.json = true,
            "--rule" | "-r" => o.rules.push(value()?),
            "--roster" => o.roster = Some(value()?),
            "--var" => {
                let v = value()?;
                let (k, x) = v.split_once('=').ok_or("--var needs KEY=VALUE")?;
                o.vars.push((k.to_string(), x.to_string()));
            }
            "--" => {
                o.names.extend(args[i + 1..].iter().cloned());
                break;
            }
            _ => o.names.push(a.clone()),
        }
        i += 1;
    }
    Ok(o)
}

fn level_mark(l: Level) -> &'static str {
    match l {
        Level::Error => "오류",
        Level::Warning => "주의",
        Level::Info => "참고",
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some(cmd) = args.first() else { return Ok(usage()) };
    let rest = &args[1..];
    match cmd.as_str() {
        "check" => {
            let o = opts(rest)?;
            if o.names.is_empty() {
                return Ok(usage());
            }
            let mut bad = false;
            for n in &o.names {
                let issues = fname::check(n, o.target);
                bad |= issues.iter().any(|i| i.level == Level::Error);
                if o.json {
                    let req = json::obj([("name", json::s(n)), ("target", json::s(o.target.name()))]);
                    println!("{}", api::check_json(&json::to_string(&req))?);
                } else if issues.is_empty() {
                    println!("{n:?}: 문제 없음 ({})", o.target.label());
                } else {
                    for i in issues {
                        println!("{n:?}: {} [{}] {}", level_mark(i.level), i.code.name(), i.message);
                    }
                }
            }
            Ok(if bad { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        "plan" => {
            let o = opts(rest)?;
            let request = if o.rules.is_empty()
                && o.roster.is_none()
                && o.names.len() == 1
                && (o.names[0] == "-" || o.names[0].ends_with(".json"))
            {
                read_arg(&o.names[0])?
            } else {
                let mut rules = Vec::new();
                for r in &o.rules {
                    rules.push(json::parse(r).map_err(|e| format!("--rule {r}: {e}"))?);
                }
                let roster = match &o.roster {
                    Some(p) => json::s(&read_arg(p)?),
                    None => json::Value::Null,
                };
                let vars = json::Value::Obj(o.vars.iter().map(|(k, v)| (k.clone(), json::s(v))).collect());
                json::to_string(&json::obj([
                    ("target", json::s(o.target.name())),
                    ("files", json::Value::Arr(o.names.iter().map(|n| json::s(n)).collect())),
                    ("rules", json::Value::Arr(rules)),
                    ("roster", roster),
                    ("vars", vars),
                ]))
            };
            let out = api::plan_json(&request)?;
            let from_names = !(o.names.len() == 1 && (o.names[0] == "-" || o.names[0].ends_with(".json")));
            if o.json || !from_names {
                println!("{out}");
                return Ok(ExitCode::SUCCESS);
            }
            let v = json::parse(&out).map_err(|e| format!("{e}"))?;
            let plan = api::plan_from_value(&v)?;
            for (f, r) in plan.files.iter().enumerate() {
                if r.from == r.to {
                    println!("  {}", r.from);
                } else {
                    println!("→ {}  ⇒  {}   ({})", r.from, r.to, r.reasons.join(", "));
                }
                if let Some(json::Value::Arr(issues)) = v.get("issues") {
                    for i in issues {
                        if i.get("file") == Some(&json::Value::Int(f as i64)) {
                            if let (Some(json::Value::Str(l)), Some(json::Value::Str(m))) =
                                (i.get("level"), i.get("message"))
                            {
                                println!("      {l}: {m}");
                            }
                        }
                    }
                }
            }
            println!("{}개 중 {}개 바뀜, 실행 단계 {}개", plan.files.len(), plan.changed(), plan.steps.len());
            Ok(ExitCode::SUCCESS)
        }
        "undo" => {
            let [path] = rest else { return Ok(usage()) };
            println!("{}", api::undo_json(&read_arg(path)?)?);
            Ok(ExitCode::SUCCESS)
        }
        "csv" => {
            let [path] = rest else { return Ok(usage()) };
            let v = json::parse(&read_arg(path)?).map_err(|e| format!("{e}"))?;
            print!("{}", api::plan_from_value(&v)?.to_csv());
            Ok(ExitCode::SUCCESS)
        }
        "match" => {
            let o = opts(rest)?;
            let Some(roster) = &o.roster else { return Ok(usage()) };
            let req = json::obj([
                ("roster", json::s(&read_arg(roster)?)),
                ("names", json::Value::Arr(o.names.iter().map(|n| json::s(n)).collect())),
            ]);
            let out = api::match_json(&json::to_string(&req))?;
            if o.json {
                println!("{out}");
                return Ok(ExitCode::SUCCESS);
            }
            let r = fname::Roster::from_csv(&read_arg(roster)?);
            for n in &o.names {
                let m = fname::match_roster(n, &r);
                let who = m.person.map_or(String::from("-"), |p| format!("{} {}", r.people[p].id, r.people[p].name));
                println!("{n}\t{}\t{who}\t{}", m.kind.name(), m.reason);
            }
            Ok(ExitCode::SUCCESS)
        }
        "table" => {
            println!("{}", api::table_json());
            Ok(ExitCode::SUCCESS)
        }
        "-h" | "--help" | "help" => {
            usage();
            Ok(ExitCode::SUCCESS)
        }
        _ => Ok(usage()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("fname: {e}");
            ExitCode::from(2)
        }
    }
}
