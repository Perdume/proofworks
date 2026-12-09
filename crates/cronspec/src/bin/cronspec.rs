//! cronspec: next/prev runs and cross-dialect lint for cron expressions.

use std::process::ExitCode;

use cronspec::civil::{Civil, Offset, Utc, parse_datetime};
use cronspec::{Dialect, DstPolicy, LintOptions, Severity, Zone, lint_with, parse};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
cronspec - cron expressions as cronie, Kubernetes, Quartz, GitHub Actions and
AWS EventBridge read them: next/prev runs, DST policies, cross-dialect lint

usage:
  cronspec next    [-d DIALECT] [-z ZONE] [--from TIME] [-n N] [--dst POLICY] EXPR
  cronspec prev    [-d DIALECT] [-z ZONE] [--from TIME] [-n N] [--dst POLICY] EXPR
  cronspec lint    [-d D1,D2,..] [-z ZONE] [--from TIME] [--years N] EXPR...
  cronspec lint    [-z ZONE] --crontab FILE      (lint each schedule in a crontab)
  cronspec lint    --tsv [...]                   machine-readable lint; with no EXPR,
                                                 one expression per line of standard input
  cronspec explain [-d DIALECT] EXPR

dialects: cronie (default), k8s, quartz, github, aws
ZONE:     IANA name from /usr/share/zoneinfo (or $TZDIR), a POSIX TZ rule, or UTC
TIME:     2026-03-08T02:30:00Z, an offset, or a wall-clock time in ZONE; default now
POLICY:   cronie | robfig | <skip|transition|shift>/<early|late|twice>
          (default: what the dialect's scheduler does)

options:
  --fail-on L    lint fails on findings at or above L: error, warning (default) or never
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success / lint clean, 1 an expression does not parse or lint
found a finding at or above --fail-on, 2 usage or I/O error
";

struct Args {
    cmd: String,
    dialects: Option<Vec<Dialect>>,
    zone: Option<String>,
    from: Option<String>,
    n: usize,
    years: u32,
    policy: Option<DstPolicy>,
    crontab: Option<String>,
    tsv: bool,
    fail_on: Option<Severity>,
    exprs: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().ok_or("missing command")?;
    let mut a = Args { cmd, dialects: None, zone: None, from: None, n: 10, years: 2, policy: None, crontab: None, tsv: false, fail_on: Some(Severity::Warning), exprs: Vec::new() };
    while let Some(x) = it.next() {
        let mut val = |name: &str| it.next().ok_or(format!("{name} needs a value"));
        match x.as_str() {
            "-d" | "--dialect" => {
                let v = val("-d")?;
                let mut ds = Vec::new();
                for p in v.split(',') {
                    ds.push(Dialect::from_name(p).ok_or(format!("unknown dialect {p}"))?);
                }
                a.dialects = Some(ds);
            }
            "-z" | "--zone" | "--tz" => a.zone = Some(val("-z")?),
            "--from" => a.from = Some(val("--from")?),
            "-n" => a.n = val("-n")?.parse().map_err(|_| "bad -n")?,
            "--years" => a.years = val("--years")?.parse().map_err(|_| "bad --years")?,
            "--dst" => a.policy = Some(DstPolicy::from_name(&val("--dst")?).ok_or("bad --dst")?),
            "--crontab" => a.crontab = Some(val("--crontab")?),
            "--tsv" => a.tsv = true,
            "--fail-on" => {
                a.fail_on = match val("--fail-on")?.as_str() {
                    "error" => Some(Severity::Error),
                    "warning" => Some(Severity::Warning),
                    "info" => Some(Severity::Info),
                    "never" => None,
                    v => return Err(format!("bad --fail-on {v} (want error, warning, info or never)")),
                }
            }
            "--" => a.exprs.extend(it.by_ref()),
            _ if x.len() > 2 && x.starts_with("--") => return Err(format!("unknown option '{x}'")),
            _ => a.exprs.push(x),
        }
    }
    Ok(a)
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn start(a: &Args, z: &Zone) -> Result<i64, String> {
    match &a.from {
        None => Ok(now()),
        Some(s) => {
            let (t, off) = parse_datetime(s).ok_or(format!("bad time {s}"))?;
            Ok(match off {
                Some(o) => t - o as i64,
                None => match z.resolve(t) {
                    cronspec::LocalResult::Unique(u) => u,
                    cronspec::LocalResult::Gap { at, .. } => at,
                    cronspec::LocalResult::Fold { early, .. } => early,
                },
            })
        }
    }
}

fn zone(a: &Args) -> Result<Zone, String> {
    match &a.zone {
        None => Ok(Zone::utc()),
        Some(n) => Zone::load(n).map_err(|e| format!("cannot load zone {n}: {e:?}")),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    if std::env::args().len() < 2 {
        cli::stdin_or_usage(USAGE);
    }
    let a = match parse_args() {
        Ok(a) => a,
        Err(e) => cli::usage_error(e),
    };
    if !matches!(a.cmd.as_str(), "next" | "prev" | "lint" | "explain") {
        cli::usage_error(format_args!("unknown command '{}'", a.cmd));
    }
    match run(a) {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("cronspec: {e}");
            ExitCode::from(2)
        }
    }
}

/// An expression that does not parse: report it and exit 1 (rejected input).
fn rejected(expr: &str, e: impl std::fmt::Display) -> Result<u8, String> {
    eprintln!("cronspec: {expr}: {e}");
    Ok(1)
}

fn run(a: Args) -> Result<u8, String> {
    let z = zone(&a)?;
    match a.cmd.as_str() {
        "next" | "prev" => {
            let d = a.dialects.as_ref().map_or(Dialect::Cronie, |v| v[0]);
            let expr = a.exprs.join(" ");
            let s = match parse(d, &expr) {
                Ok(s) => s,
                Err(e) => return rejected(&expr, e),
            };
            let zz = match s.tz() {
                Some(n) if a.zone.is_none() => Zone::load(n).map_err(|e| format!("cannot load zone {n}: {e:?}"))?,
                _ => z,
            };
            let policy = a.policy.unwrap_or(DstPolicy::of(d));
            let mut t = start(&a, &zz)?;
            for _ in 0..a.n {
                let r = if a.cmd == "next" { s.next_after_with(t, &zz, policy) } else { s.prev_before_with(t, &zz, policy) };
                match r {
                    Some(x) => {
                        println!("{}  {}", Utc(x), Offset(x, zz.offset_at(x)));
                        t = x;
                    }
                    None => {
                        println!("(no more runs)");
                        break;
                    }
                }
            }
            Ok(0)
        }
        "explain" => {
            let d = a.dialects.as_ref().map_or(Dialect::Cronie, |v| v[0]);
            let expr = a.exprs.join(" ");
            let s = match parse(d, &expr) {
                Ok(s) => s,
                Err(e) => return rejected(&expr, e),
            };
            let list = |bits: u64, lo: u32, hi: u32| -> String {
                let v: Vec<String> = (lo..=hi).filter(|i| bits >> i & 1 == 1).map(|i| i.to_string()).collect();
                if v.len() as u32 == hi - lo + 1 { "*".into() } else { v.join(",") }
            };
            println!("dialect   {d} ({})", d.source());
            if d.has_seconds() {
                println!("second    {}", list(s.seconds(), 0, 59));
            }
            println!("minute    {}", list(s.minutes(), 0, 59));
            println!("hour      {}", list(s.hours() as u64, 0, 23));
            println!("month     {}", list(s.months() as u64, 1, 12));
            println!("days      {:?}", s.day_rule());
            println!("dom       {}", list(s.days_of_month() as u64, 1, 31));
            let dn = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
            let w: Vec<&str> = (0..7).filter(|i| s.days_of_week() >> i & 1 == 1).map(|i| dn[i]).collect();
            println!("dow       {}", w.join(","));
            println!("dst       {} ({})", DstPolicy::of(d).name(), if s.is_wildcard_job() { "wildcard job" } else { "fixed-time job" });
            if let Some(tz) = s.tz() {
                println!("zone      {tz}");
            }
            Ok(0)
        }
        "lint" => {
            let mut exprs: Vec<(String, String)> = a.exprs.iter().map(|e| (e.clone(), e.clone())).collect();
            if let Some(path) = &a.crontab {
                let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
                for (i, line) in text.lines().enumerate() {
                    let l = line.trim();
                    if l.is_empty() || l.starts_with('#') || l.split_whitespace().next().is_some_and(|w| w.contains('=')) {
                        continue;
                    }
                    let sched = if l.starts_with('@') {
                        l.split_whitespace().next().unwrap().to_string()
                    } else {
                        l.split_whitespace().take(5).collect::<Vec<_>>().join(" ")
                    };
                    exprs.push((format!("{path}:{}", i + 1), sched));
                }
            }
            if a.tsv && exprs.is_empty() {
                // One expression per stdin line (machine-readable output).
                cli::stdin_or_usage(USAGE);
                for l in std::io::stdin().lines() {
                    let l = l.map_err(|e| e.to_string())?;
                    exprs.push((l.clone(), l));
                }
            }
            if exprs.is_empty() {
                return Err("nothing to lint".into());
            }
            let from = start(&a, &z)?;
            let opts = LintOptions { dialects: a.dialects.clone(), zone: a.zone.as_ref().map(|_| &z), from, years: a.years };
            let mut failed = false;
            for (label, e) in &exprs {
                let fs = lint_with(e, &opts);
                if a.tsv {
                    // expr, code, severity, dialects, witness zone, witness start, runs
                    for f in &fs {
                        let ds: Vec<&str> = f.dialects.iter().map(|d| d.name()).collect();
                        let (wz, ws, wr) = match &f.witness {
                            Some(w) => (
                                w.zone.clone(),
                                w.start.to_string(),
                                w.runs
                                    .iter()
                                    .map(|(d, r)| format!("{}={}", d.name(), r.map_or("none".into(), |x| x.to_string())))
                                    .collect::<Vec<_>>()
                                    .join(","),
                            ),
                            None => (String::new(), String::new(), String::new()),
                        };
                        println!("{e}\t{}\t{}\t{}\t{wz}\t{ws}\t{wr}", f.code, f.severity.name(), ds.join(","));
                    }
                    if fs.is_empty() {
                        println!("{e}\t-\t-\t-\t\t\t");
                    }
                    continue;
                }
                let shown: Vec<_> =
                    fs.iter().filter(|f| f.severity >= Severity::Warning || a.dialects.is_some() || a.zone.is_some() || exprs.len() == 1).collect();
                if label != e {
                    println!("{label}: {e}");
                } else {
                    println!("{e}");
                }
                if shown.is_empty() {
                    println!("  ok");
                }
                for f in shown {
                    println!("  {}[{}] {}", f.severity.name(), f.code, f.message);
                    if let Some(w) = &f.witness {
                        let wz = if w.zone == "UTC" { Zone::utc() } else { Zone::load(&w.zone).unwrap_or(Zone::utc()) };
                        println!("    after {} ({}):", Offset(w.start, wz.offset_at(w.start)), w.zone);
                        for (d, r) in &w.runs {
                            match r {
                                Some(x) => println!("      {:7} next run {}", d.name(), Offset(*x, wz.offset_at(*x))),
                                None => println!("      {:7} no run", d.name()),
                            }
                        }
                    }
                    failed |= a.fail_on.is_some_and(|t| f.severity >= t);
                }
            }
            let _ = Civil::from_secs(0);
            Ok(u8::from(failed))
        }
        other => Err(format!("unknown command {other}")),
    }
}
