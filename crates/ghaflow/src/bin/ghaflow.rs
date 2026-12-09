//! ghaflow: GitHub Actions matrix expansion on the command line.

use std::io::Read;
use std::process::ExitCode;

use ghaflow::matrix::{Note, Origin};
use ghaflow::value::write_json_string as jstr;
use ghaflow::workflow::{self, Inputs, JobReport, Outcome};
use ghaflow::{parse_json, Value};

#[path = "../cli_std.rs"]
mod cli;

const HELP: &str = "\
ghaflow - the jobs a GitHub Actions strategy.matrix really produces

Usage:
  ghaflow matrix [OPTIONS] <WORKFLOW.yml | ->
  ghaflow matrix --matrix JSON [--name NAME] [--json]
  ghaflow check [--json] <WORKFLOW.yml>...
  ghaflow --help | --version

Commands:
  matrix   List every job each matrix produces, in GitHub's order: its index,
           its display name (the check name branch protection asks for) and
           its matrix values. Exit 1 if GitHub would reject a matrix.
  check    Report matrices GitHub rejects, include entries that add a job
           instead of extending one, exclude entries that remove nothing,
           duplicate jobs, an exclude that removes every job, and values such
           as 3.10 that GitHub reads as 3.1.
           Exit 1 if there is anything to report.

Options:
  --job ID          Only this job.
  --matrix JSON     Expand a matrix given as JSON (what fromJSON returns),
                    or the whole matrix of --job when it is ${{ ... }}.
  --set KEY=JSON    Value for one vector, include or exclude written as
                    ${{ ... }} (applies to --job, or to every job).
  --name NAME       Job name for --matrix without a workflow (default: job).
  --json            One JSON line per job on stdout: input, ok, findings,
                    then the job's matrix report.
  -h, --help        Show this help.
  -V, --version     Show the version.

Exit status: 0 ok, 1 rejected matrix (matrix) or findings (check),
2 usage or input error.

Rules (checked against real workflow runs; see the crate README):
  product of the vectors, first key outermost; exclude entries are partial
  matches; include entries extend every original combination whose vector
  values they match, otherwise they add a job; at most 256 jobs.
";

struct Opts {
    cmd: String,
    job: Option<String>,
    matrix: Option<String>,
    sets: Vec<(String, String)>,
    name: Option<String>,
    json: bool,
    files: Vec<String>,
}

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("ghaflow: {}", msg);
    eprintln!("Try '{} --help'.", cli::invocation());
    ExitCode::from(2)
}

pub fn main() -> ExitCode {
    let args: Vec<String> = cli::args().skip(1).collect();
    if args.is_empty() {
        eprint!("{}", cli::usage_text(HELP));
        return ExitCode::from(2);
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{}", cli::usage_text(HELP));
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("{} {}", cli::invocation(), cli::VERSION);
        return ExitCode::SUCCESS;
    }
    let mut o = Opts { cmd: String::new(), job: None, matrix: None, sets: Vec::new(), name: None, json: false, files: Vec::new() };
    let mut it = args.into_iter();
    o.cmd = it.next().unwrap();
    if o.cmd != "matrix" && o.cmd != "check" {
        return usage_error(&format!("unknown command '{}'", o.cmd));
    }
    while let Some(a) = it.next() {
        let mut val = |flag: &str| it.next().ok_or_else(|| format!("{} needs a value", flag));
        let r: Result<(), String> = match a.as_str() {
            "--job" => val("--job").map(|v| o.job = Some(v)),
            "--matrix" => val("--matrix").map(|v| o.matrix = Some(v)),
            "--name" => val("--name").map(|v| o.name = Some(v)),
            "--set" => val("--set").and_then(|v| match v.split_once('=') {
                Some((k, j)) if !k.is_empty() => {
                    o.sets.push((k.to_string(), j.to_string()));
                    Ok(())
                }
                _ => Err(format!("--set expects KEY=JSON, got '{}'", v)),
            }),
            "--json" => {
                o.json = true;
                Ok(())
            }
            "-" => {
                o.files.push(a);
                Ok(())
            }
            s if s.starts_with('-') => Err(format!("unknown option '{}'", s)),
            _ => {
                o.files.push(a);
                Ok(())
            }
        };
        if let Err(m) = r {
            return usage_error(&m);
        }
    }
    match o.cmd.as_str() {
        "matrix" => run(&o, false),
        _ => run(&o, true),
    }
}

fn read_input(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map_err(|e| format!("cannot read standard input: {}", e))?;
        Ok(s)
    } else {
        std::fs::read_to_string(path).map_err(|e| format!("cannot read '{}': {}", path, e))
    }
}

fn run(o: &Opts, check: bool) -> ExitCode {
    let mut inputs = Inputs::default();
    for (k, j) in &o.sets {
        match parse_json(j) {
            Ok(v) => inputs.values.push((o.job.clone(), Some(k.clone()), v)),
            Err(e) => return usage_error(&format!("--set {}: {}", k, e)),
        }
    }
    let matrix_value = match &o.matrix {
        Some(j) => match parse_json(j) {
            Ok(v) => Some(v),
            Err(e) => return usage_error(&format!("--matrix: {}", e)),
        },
        None => None,
    };

    // --matrix without a workflow file: expand the JSON directly.
    if o.files.is_empty() {
        let Some(v) = matrix_value else {
            return usage_error("no workflow file (or --matrix JSON) given");
        };
        let id = o.name.clone().unwrap_or_else(|| "job".into());
        let report = JobReport { id: id.clone(), line: 0, name: None, outcome: workflow::outcome_for(&id, None, &v), rewrites: Vec::new(), expressions: Vec::new() };
        let (rejected, findings) = print_report(None, &report, o.json, check);
        return exit(check, rejected, findings);
    }
    if let Some(v) = matrix_value {
        inputs.values.push((o.job.clone(), None, v));
    }

    let mut rejected = false;
    let mut findings = false;
    for file in &o.files {
        let text = match read_input(file) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("ghaflow: {}", e);
                return ExitCode::from(2);
            }
        };
        let reports = match workflow::analyze(&text, &inputs) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("ghaflow: {}: {}", file, e);
                return ExitCode::from(2);
            }
        };
        if let Some(j) = &o.job {
            if !reports.iter().any(|r| &r.id == j) {
                eprintln!("ghaflow: {}: no job '{}'", file, j);
                return ExitCode::from(2);
            }
        }
        for r in &reports {
            if o.job.as_ref().is_some_and(|j| j != &r.id) {
                continue;
            }
            if check && matches!(r.outcome, Outcome::NoMatrix) {
                continue;
            }
            let (rj, fd) = print_report(Some(file), r, o.json, check);
            rejected |= rj;
            findings |= fd;
        }
    }
    exit(check, rejected, findings)
}

fn exit(check: bool, rejected: bool, findings: bool) -> ExitCode {
    if rejected || (check && findings) { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn compact(v: &Value) -> String {
    v.to_json()
}

/// (kind, is_warning, message)
fn note_text(n: &Note, include: &[Value], exclude: &[Value]) -> (String, bool, String) {
    let (k, m) = note_parts(n, include, exclude);
    (k, n.is_warning(), m)
}

fn note_parts(n: &Note, include: &[Value], exclude: &[Value]) -> (String, String) {
    match n {
        Note::IncludeAddedJob { index, conflicts, missing } => {
            let entry = include.get(*index).map(compact).unwrap_or_default();
            let mut s = format!("include[{}] {} matches no original combination", index, entry);
            if !conflicts.is_empty() {
                s.push_str(&format!(" ({} not among the vector values)", conflicts.join(", ")));
            }
            s.push_str(", so it adds a separate job");
            if !missing.is_empty() {
                s.push_str(&format!(" without {}", missing.iter().map(|m| format!("matrix.{}", m)).collect::<Vec<_>>().join(", ")));
            }
            ("include-adds-job".into(), s)
        }
        Note::ExcludeUnused { index } => {
            let entry = exclude.get(*index).map(compact).unwrap_or_default();
            ("exclude-unused".into(), format!("exclude[{}] {} removes no job", index, entry))
        }
        Note::IncludeOverwrote { index, key, jobs } => (
            "include-overwrites".into(),
            format!("include[{}] replaces '{}' added by an earlier include in {} job{}", index, key, jobs, if *jobs == 1 { "" } else { "s" }),
        ),
        Note::DuplicateJob { first, second } => ("duplicate-job".into(), format!("jobs {} and {} have the same matrix values", first + 1, second + 1)),
        Note::AllExcluded => ("all-excluded".into(), "exclude removes every combination, so the job runs once with a null matrix".into()),
        Note::KeyIgnored { key, kept } => ("key-ignored".into(), format!("matrix key '{}' repeats '{}' (keys are case-insensitive); GitHub keeps the first and ignores it", key, kept)),
    }
}

/// Print one job's report. Returns (rejected, has findings).
fn print_report(file: Option<&str>, r: &JobReport, json: bool, check: bool) -> (bool, bool) {
    let loc = match file {
        Some(f) if r.line > 0 => format!("{}:{}", f, r.line),
        Some(f) => f.to_string(),
        None => String::new(),
    };
    let mut notes: Vec<(String, bool, String)> = Vec::new();
    for (line, src, shown) in &r.rewrites {
        notes.push(("yaml-number".into(), true, format!("line {}: {} is read as the number {}; quote it (\"{}\") to keep the text", line, src, shown, src)));
    }
    for (line, e) in &r.expressions {
        notes.push(("expression".into(), false, format!("line {}: {} is evaluated at run time; compared here as written", line, e)));
    }
    let (rejected, error, needs) = match &r.outcome {
        Outcome::Rejected(e) => (true, Some(e.to_string()), Vec::new()),
        Outcome::NeedsInput(n) => (false, None, n.clone()),
        _ => (false, None, Vec::new()),
    };
    if let Outcome::Expanded { expansion, .. } = &r.outcome {
        for n in &expansion.notes {
            notes.push(note_text(n, &expansion.include, &expansion.exclude));
        }
    }
    let findings = rejected || notes.iter().any(|(_, w, _)| *w);

    if json {
        let mut s = String::from("{");
        if let Some(f) = file {
            s.push_str("\"file\":");
            jstr(f, &mut s);
            s.push_str(&format!(",\"line\":{},", r.line));
        }
        s.push_str("\"job\":");
        jstr(&r.id, &mut s);
        let status = match &r.outcome {
            Outcome::NoMatrix => "no-matrix",
            Outcome::Expanded { .. } => "ok",
            Outcome::Rejected(_) => "rejected",
            Outcome::NeedsInput(_) => "needs-input",
        };
        s.push_str(&format!(",\"status\":\"{}\"", status));
        match &r.outcome {
            Outcome::Expanded { expansion, names, names_exact } => {
                s.push_str(&format!(",\"count\":{},\"names_exact\":{},\"jobs\":[", expansion.jobs.len(), names_exact));
                for (i, (j, n)) in expansion.jobs.iter().zip(names).enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    s.push_str(&format!("{{\"index\":{},\"name\":", i));
                    jstr(n, &mut s);
                    s.push_str(",\"matrix\":");
                    s.push_str(&j.to_value().to_json());
                    let from = match &j.origin {
                        Origin::Product { extended_by } if extended_by.is_empty() => "product".to_string(),
                        Origin::Product { extended_by } => format!("product+{}", extended_by.iter().map(|i| format!("include[{}]", i)).collect::<Vec<_>>().join("+")),
                        Origin::Include(i) => format!("include[{}]", i),
                    };
                    s.push_str(",\"from\":");
                    jstr(&from, &mut s);
                    s.push('}');
                }
                s.push(']');
            }
            Outcome::NoMatrix => {
                let name = r.name.clone().unwrap_or_else(|| r.id.clone());
                s.push_str(",\"count\":1,\"jobs\":[{\"index\":0,\"name\":");
                jstr(&name, &mut s);
                s.push_str(",\"matrix\":null,\"from\":\"none\"}]");
            }
            _ => {}
        }
        if let Some(e) = &error {
            s.push_str(",\"error\":");
            jstr(e, &mut s);
        }
        if !needs.is_empty() {
            s.push_str(",\"needs\":[");
            for (i, (k, e)) in needs.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push_str("{\"key\":");
                match k {
                    Some(k) => jstr(k, &mut s),
                    None => s.push_str("null"),
                }
                s.push_str(",\"expression\":");
                jstr(e, &mut s);
                s.push('}');
            }
            s.push(']');
        }
        s.push_str(",\"notes\":[");
        for (i, (k, w, m)) in notes.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str("{\"kind\":");
            jstr(k, &mut s);
            s.push_str(if *w { ",\"level\":\"warning\"" } else { ",\"level\":\"info\"" });
            s.push_str(",\"message\":");
            jstr(m, &mut s);
            s.push('}');
        }
        s.push_str("]}");
        // The shared fields first (CLI.md): rejected matrices and warning
        // notes are findings; a line is ok when it would not fail the run.
        let mut found: Vec<String> = Vec::new();
        if let Some(e) = &error {
            found.push(cli::finding_json("ghaflow/rejected", "high", e));
        }
        for (k, w, m) in &notes {
            found.push(cli::finding_json(&format!("ghaflow/{}", k), if *w { "medium" } else { "low" }, m));
        }
        let ok = !(rejected || (check && findings));
        println!("{}", cli::json_line(file.unwrap_or("--matrix"), ok, &found, &s));
        return (rejected, findings);
    }

    let head = if loc.is_empty() { r.id.clone() } else { format!("{} ({})", r.id, loc) };
    match &r.outcome {
        Outcome::NoMatrix => {
            if !check {
                println!("{}: no matrix, 1 job: {}", head, r.name.clone().unwrap_or_else(|| r.id.clone()));
            }
        }
        Outcome::Rejected(e) => println!("{}: GitHub rejects this matrix: {}", head, e),
        Outcome::NeedsInput(n) => {
            println!("{}: the matrix depends on run-time values; give them to expand it:", head);
            for (k, e) in n {
                match k {
                    None => println!("  --job {} --matrix JSON    for {}", r.id, e),
                    Some(k) => println!("  --job {} --set {}=JSON    for {}", r.id, k, e),
                }
            }
        }
        Outcome::Expanded { expansion, names, names_exact } => {
            if !check {
                println!("{}: {} job{}", head, expansion.jobs.len(), if expansion.jobs.len() == 1 { "" } else { "s" });
                let w = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
                for (i, (j, n)) in expansion.jobs.iter().zip(names).enumerate() {
                    let pad = w - n.chars().count();
                    println!("  {:>3}  {}{}  {}", i + 1, n, " ".repeat(pad), j.to_value().to_json());
                }
                if !names_exact {
                    println!("  (the job name uses an expression ghaflow does not evaluate; names are approximate)");
                }
            } else if findings {
                println!("{}:", head);
            }
        }
    }
    for (_, w, m) in &notes {
        if *w {
            println!("  warning: {}", m);
        } else if !check || findings {
            println!("  note: {}", m);
        }
    }
    (rejected, findings)
}
