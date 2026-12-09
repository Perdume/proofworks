//! `fname`: file name checks and rename plans from the command line. Nothing is renamed.

use std::process::ExitCode;

use fname::api;
use fname::json::{self, Value};
use fname::{Kind, Level, Os};

#[rustfmt::skip]
#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
fname: file name checks, roster matching and rename plans (nothing is renamed)

usage:
  fname check [--target T] [--json] [NAME...]
      Problems with each name on target T: one line per problem, or with --json one
      JSON line per name ({\"input\", \"ok\", \"findings\"}).
  fname plan REQUEST.json
      A plan for a JSON request (files, rules, roster, target; see the README) as
      plan JSON: new names, steps in a safe order, issues, roster report.
  fname plan [--target T] [--rule JSON]... [--roster FILE] [--var KEY=VALUE]... [--json] [NAME...]
      The same from arguments, shown as a table (with --json, the plan JSON).
      Example rules: '{\"type\":\"strip_copy\"}', '{\"type\":\"number\",\"width\":2}'.
  fname undo PLAN.json
      The plan that puts every name back.
  fname csv PLAN.json
      The plan's steps as CSV for Excel (the undo list).
  fname match --roster FILE [--json] [NAME...]
      Who on the roster (CSV or TSV: 학번, 이름, 별칭, other columns) each name
      belongs to: one, check (확인 필요) or none, with the reason.
  fname table
      The name rule table with its sources, as JSON.

T is windows, macos, linux, onedrive or all (default all). Without NAME arguments
the names are read from standard input, one per line. A file name of `-` reads
standard input.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 ok (check: every name is valid; plan: no errors; match: every
name belongs to exactly one person), 1 otherwise, 2 usage or input error
";

fn read(path: &str) -> Result<String, String> {
    if path == "-" {
        return Ok(cli::read_stdin_text(USAGE));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    String::from_utf8(bytes).map_err(|_| format!("{path}: not UTF-8 text"))
}

#[derive(Default)]
struct Opts {
    target: Option<Os>,
    json: bool,
    rules: Vec<String>,
    roster: Option<String>,
    vars: Vec<(String, String)>,
    names: Vec<String>,
}

/// Options a command accepts (`allowed`) and its operands; anything else that looks like an
/// option is a usage error.
fn opts(args: &[String], allowed: &[&str]) -> Opts {
    let mut o = Opts::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            o.names.extend(args[i + 1..].iter().cloned());
            break;
        }
        let is_option = a.starts_with("--") || matches!(a, "-t" | "-r");
        if is_option && !allowed.contains(&a) {
            cli::usage_error(format_args!("unknown option '{a}'"));
        }
        let mut value = || -> String {
            i += 1;
            match args.get(i) {
                Some(v) => v.clone(),
                None => cli::usage_error(format_args!("{a} needs a value")),
            }
        };
        match a {
            "--target" | "-t" => {
                let v = value();
                o.target = Some(Os::parse(&v).unwrap_or_else(|| {
                    cli::usage_error(format_args!("unknown target '{v}' (windows, macos, linux, onedrive or all)"))
                }));
            }
            "--json" => o.json = true,
            "--rule" | "-r" => o.rules.push(value()),
            "--roster" => o.roster = Some(value()),
            "--var" => {
                let v = value();
                match v.split_once('=') {
                    Some((k, x)) => o.vars.push((k.to_string(), x.to_string())),
                    None => cli::usage_error("--var needs KEY=VALUE"),
                }
            }
            _ => o.names.push(a.to_string()),
        }
        i += 1;
    }
    o
}

fn severity(l: Level) -> &'static str {
    match l {
        Level::Error => "high",
        Level::Warning => "medium",
        Level::Info => "low",
    }
}

fn level_ko(l: Level) -> &'static str {
    match l {
        Level::Error => "오류",
        Level::Warning => "주의",
        Level::Info => "참고",
    }
}

/// JSON text safe for JSON Lines: U+2028 and U+2029 escaped too.
fn json_line(v: &Value) -> String {
    json::to_string(v).replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029").replace('\u{7f}', "\\u007f")
}

fn check(rest: &[String]) -> i32 {
    let o = opts(rest, &["--target", "-t", "--json"]);
    let target = o.target.unwrap_or(Os::All);
    let mut bad = false;
    for n in cli::operands_or_lines(o.names, USAGE) {
        let issues = fname::check(&n, target);
        let ok = issues.iter().all(|i| i.level != Level::Error);
        bad |= !ok;
        if o.json {
            let findings: Vec<Value> = issues
                .iter()
                .map(|i| {
                    json::obj([
                        ("rule", json::s(&format!("fname/{}", i.code.name().replace('_', "-")))),
                        ("severity", json::s(severity(i.level))),
                        ("message", json::s(&i.message)),
                        ("code", json::s(i.code.name())),
                        ("os", i.os.map_or(Value::Null, |o| json::s(o.name()))),
                        ("at", i.at.map_or(Value::Null, json::int)),
                    ])
                })
                .collect();
            let line = json::obj([
                ("input", json::s(&n)),
                ("ok", Value::Bool(ok)),
                ("target", json::s(target.name())),
                ("findings", Value::Arr(findings)),
            ]);
            println!("{}", json_line(&line));
        } else if issues.is_empty() {
            println!("{n}: 문제 없음 ({})", target.label());
        } else {
            for i in issues {
                println!("{n}: {} [{}] {}", level_ko(i.level), i.code.name(), i.message);
            }
        }
    }
    if bad { cli::EXIT_FAIL } else { cli::EXIT_OK }
}

fn plan(rest: &[String]) -> i32 {
    let o = opts(rest, &["--target", "-t", "--json", "--rule", "-r", "--roster", "--var"]);
    let from_file = o.rules.is_empty() && o.roster.is_none() && o.vars.is_empty() && o.names.len() == 1 && {
        let n = &o.names[0];
        n == "-" || n.to_ascii_lowercase().ends_with(".json")
    };
    let request = if from_file {
        let text = read(&o.names[0]).unwrap_or_else(|e| cli::fatal(e));
        match (o.target, json::parse(&text)) {
            (Some(t), Ok(Value::Obj(mut m))) => {
                m.retain(|(k, _)| k != "target");
                m.push((String::from("target"), json::s(t.name())));
                json::to_string(&Value::Obj(m))
            }
            _ => text,
        }
    } else {
        let mut rules = Vec::new();
        for r in &o.rules {
            match json::parse(r) {
                Ok(v) => rules.push(v),
                Err(e) => cli::usage_error(format_args!("--rule {r}: {e}")),
            }
        }
        let roster = match &o.roster {
            Some(p) => json::s(&read(p).unwrap_or_else(|e| cli::fatal(e))),
            None => Value::Null,
        };
        let vars = Value::Obj(o.vars.iter().map(|(k, v)| (k.clone(), json::s(v))).collect());
        let names = cli::operands_or_lines(o.names.clone(), USAGE);
        json::to_string(&json::obj([
            ("target", json::s(o.target.unwrap_or(Os::All).name())),
            ("files", Value::Arr(names.iter().map(|n| json::s(n)).collect())),
            ("rules", Value::Arr(rules)),
            ("roster", roster),
            ("vars", vars),
        ]))
    };
    let out = api::plan_json(&request).unwrap_or_else(|e| cli::fatal(e));
    let v = json::parse(&out).unwrap_or_else(|e| cli::fatal(e));
    let issues: &[Value] = match v.get("issues") {
        Some(Value::Arr(is)) => is,
        _ => &[],
    };
    let errors = issues.iter().any(|i| i.get("level") == Some(&json::s("error")));
    let code = if errors { cli::EXIT_FAIL } else { cli::EXIT_OK };
    if o.json || from_file {
        println!("{}", json_line(&v));
        return code;
    }
    let p = api::plan_from_value(&v).unwrap_or_else(|e| cli::fatal(e));
    let say = |f: Option<i64>| {
        for i in issues.iter().filter(|i| match (i.get("file"), f) {
            (Some(Value::Int(x)), Some(y)) => *x == y,
            (Some(Value::Null), None) => true,
            _ => false,
        }) {
            if let (Some(Value::Str(l)), Some(Value::Str(m))) = (i.get("level"), i.get("message")) {
                println!("      {l}: {m}");
            }
        }
    };
    for (f, r) in p.files.iter().enumerate() {
        if r.from == r.to {
            println!("  {}", r.from);
        } else {
            println!("→ {}  ⇒  {}   ({})", r.from, r.to, r.reasons.join(", "));
        }
        say(Some(f as i64));
    }
    say(None);
    println!("{}개 중 {}개 바뀜, 실행 단계 {}개", p.files.len(), p.changed(), p.steps.len());
    code
}

fn plan_file(rest: &[String]) -> fname::Plan {
    let o = opts(rest, &[]);
    let [path] = &o.names[..] else { cli::usage_error("give one plan JSON file (or - for standard input)") };
    let text = read(path).unwrap_or_else(|e| cli::fatal(e));
    let v = json::parse(&text).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
    api::plan_from_value(&v).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
}

fn roster_match(rest: &[String]) -> i32 {
    let o = opts(rest, &["--roster", "--json"]);
    let Some(path) = &o.roster else { cli::usage_error("match needs --roster FILE") };
    let roster = fname::Roster::from_csv(&read(path).unwrap_or_else(|e| cli::fatal(e)));
    let mut all_one = true;
    for n in cli::operands_or_lines(o.names, USAGE) {
        let m = fname::match_roster(&n, &roster);
        all_one &= m.kind == Kind::One;
        if o.json {
            let mut v = api::match_value(&m, &n);
            if let Value::Obj(fields) = &mut v {
                fields.insert(0, (String::from("ok"), Value::Bool(m.kind == Kind::One)));
                fields.insert(0, (String::from("input"), json::s(&n)));
                if let Some(p) = m.person {
                    fields.push((String::from("id"), json::s(&roster.people[p].id)));
                    fields.push((String::from("name"), json::s(&roster.people[p].name)));
                }
                fields.push((String::from("findings"), Value::Arr(Vec::new())));
            }
            println!("{}", json_line(&v));
        } else {
            let who =
                m.person.map_or(String::from("-"), |p| format!("{} {}", roster.people[p].id, roster.people[p].name));
            println!("{n}\t{}\t{who}\t{}", m.kind.name(), m.reason);
        }
    }
    if all_one { cli::EXIT_OK } else { cli::EXIT_FAIL }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command (check, plan, undo, csv, match or table)");
    };
    let rest = &args[1..];
    let code = match cmd.as_str() {
        "check" => check(rest),
        "plan" => plan(rest),
        "undo" => {
            let p = plan_file(rest).undo();
            println!("{}", json_line(&api::plan_value(&p)));
            cli::EXIT_OK
        }
        "csv" => {
            print!("{}", plan_file(rest).to_csv());
            cli::EXIT_OK
        }
        "match" => roster_match(rest),
        "table" => {
            if let Some(a) = rest.first() {
                cli::usage_error(format_args!("table takes no arguments, got '{a}'"));
            }
            println!("{}", api::table_json());
            cli::EXIT_OK
        }
        other => {
            cli::reject_option(other);
            cli::usage_error(format_args!("unknown command '{other}'"))
        }
    };
    ExitCode::from(code as u8)
}
