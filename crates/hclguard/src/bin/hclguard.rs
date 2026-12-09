//! `hclguard`: Terraform-exact HCL checker and scanner-safety linter.

use hclguard::ast::{Block, Body};
use hclguard::eval::{eval_expr, json_string, to_json};
use hclguard::lint::{self, Finding, Rule};
use hclguard::parser::parse;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
hclguard - Terraform-exact HCL checker and scanner-safety linter

usage:
  hclguard check PATH...            fail if Terraform (hashicorp/hcl v2) would reject a file
  hclguard lint [--json] PATH...    syntax errors + constructs other HCL parsers mishandle
  hclguard fix [--stdout] PATH...   apply value-preserving rewrites (in place by default)
  hclguard json FILE                attributes and blocks as JSON (constant values evaluated)
  hclguard rules                    list lint rules

PATH may be a directory: *.tf, *.tfvars and *.hcl files below it are used
(.terraform and .git directories are skipped).

options:
  --json         lint: one JSON object per file, {\"input\", \"ok\", \"findings\":
                 [{\"rule\", \"code\", \"severity\", \"message\", \"line\", \"column\",
                 \"start\", \"end\", \"impact\", \"fix\"}]}
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 clean, 1 findings or syntax errors, 2 usage or I/O error
";

const RULES: [Rule; 5] = [
    Rule::Syntax,
    Rule::ExponentNumber,
    Rule::EmptyHeredoc,
    Rule::StripMarker,
    Rule::NestingLimit,
];

fn collect(paths: &[String]) -> Result<Vec<PathBuf>, String> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            let name = e.file_name();
            let name = name.to_string_lossy();
            if e.file_type()?.is_dir() {
                if name != ".terraform" && name != ".git" {
                    walk(&p, out)?;
                }
            } else if name.ends_with(".tf") || name.ends_with(".tfvars") || name.ends_with(".hcl") {
                out.push(p);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    for p in paths {
        let path = PathBuf::from(p);
        if path.is_dir() {
            walk(&path, &mut out).map_err(|e| format!("{p}: {e}"))?;
        } else {
            out.push(path);
        }
    }
    if out.is_empty() {
        return Err("no input files".into());
    }
    Ok(out)
}

fn read(p: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

fn print_finding(path: &Path, f: &Finding) {
    let fix = if f.fix.is_some() { " (fixable)" } else { "" };
    let detail = if f.detail.is_empty() {
        String::new()
    } else {
        format!(": {}", f.detail)
    };
    println!(
        "{}:{}:{}: {} {}{}{} - {}",
        path.display(),
        f.line,
        f.column,
        f.rule.id(),
        f.rule.name(),
        detail,
        fix,
        f.rule.impact()
    );
}

fn finding_json(path: &Path, f: &Finding) -> String {
    let fix = match &f.fix {
        None => "null".to_string(),
        Some(x) => format!(
            "{{\"start\":{},\"end\":{},\"replacement\":{}}}",
            x.start,
            x.end,
            json_string(&x.replacement)
        ),
    };
    let _ = path;
    let severity = if matches!(f.rule, Rule::Syntax) { "high" } else { "medium" };
    format!(
        "{{\"rule\":\"hclguard/{}\",\"code\":\"{}\",\"severity\":\"{severity}\",\"message\":{},\"line\":{},\"column\":{},\"start\":{},\"end\":{},\"impact\":{},\"fix\":{}}}",
        f.rule.name(),
        f.rule.id(),
        json_string(if f.detail.is_empty() { f.rule.impact().as_bytes() } else { f.detail.as_bytes() }),
        f.line,
        f.column,
        f.start,
        f.end,
        json_string(f.rule.impact().as_bytes()),
        fix
    )
}

fn cmd_check(paths: &[String]) -> Result<bool, String> {
    let mut ok = true;
    for p in collect(paths)? {
        let src = read(&p)?;
        if let Err(e) = parse(&src) {
            let f = lint::parse_finding(&src, &e);
            println!(
                "{}:{}:{}: {} {}: {}",
                p.display(),
                f.line,
                f.column,
                f.rule.id(),
                f.rule.name(),
                e.summary
            );
            ok = false;
        }
    }
    Ok(ok)
}

fn cmd_lint(args: &[String]) -> Result<bool, String> {
    let json = args.iter().any(|a| a == "--json");
    let paths: Vec<String> = args.iter().filter(|a| *a != "--json").cloned().collect();
    let mut clean = true;
    for p in collect(&paths)? {
        let src = read(&p)?;
        let fs = lint::lint(&src);
        clean &= fs.is_empty();
        if json {
            let items: Vec<String> = fs.iter().map(|f| finding_json(&p, f)).collect();
            println!(
                "{{\"input\":{},\"ok\":{},\"findings\":[{}]}}",
                json_string(p.display().to_string().as_bytes()),
                fs.is_empty(),
                items.join(",")
            );
        } else {
            for f in &fs {
                print_finding(&p, f);
            }
        }
    }
    Ok(clean)
}

fn cmd_fix(args: &[String]) -> Result<bool, String> {
    let to_stdout = args.iter().any(|a| a == "--stdout");
    let paths: Vec<String> = args.iter().filter(|a| *a != "--stdout").cloned().collect();
    let mut clean = true;
    for p in collect(&paths)? {
        let src = read(&p)?;
        let r = lint::fix(&src);
        if to_stdout {
            use std::io::Write;
            std::io::stdout()
                .write_all(&r.source)
                .map_err(|e| e.to_string())?;
        } else if r.applied > 0 {
            std::fs::write(&p, &r.source).map_err(|e| format!("{}: {e}", p.display()))?;
            eprintln!("{}: {} fix(es) applied", p.display(), r.applied);
        }
        for f in &r.remaining {
            if !to_stdout {
                print_finding(&p, f);
            }
            clean = false;
        }
    }
    Ok(clean)
}

fn body_json(src: &[u8], b: &Body) -> String {
    let mut attrs: Vec<_> = b.attributes.iter().collect();
    attrs.sort_by(|x, y| x.name.cmp(&y.name));
    let a: Vec<String> = attrs
        .iter()
        .map(|at| {
            let v = match eval_expr(&at.expr) {
                Ok((v, false)) => to_json(&v),
                _ => None,
            };
            let v = v.unwrap_or_else(|| {
                let (s, e) = at.expr.span;
                format!("{{\"expr\":{}}}", json_string(&src[s..e.min(src.len())]))
            });
            format!("{}:{}", json_string(&at.name), v)
        })
        .collect();
    let bl: Vec<String> = b.blocks.iter().map(|x| block_json(src, x)).collect();
    format!(
        "{{\"attributes\":{{{}}},\"blocks\":[{}]}}",
        a.join(","),
        bl.join(",")
    )
}

fn block_json(src: &[u8], b: &Block) -> String {
    let labels: Vec<String> = b.labels.iter().map(|(l, _)| json_string(l)).collect();
    format!(
        "{{\"type\":{},\"labels\":[{}],\"body\":{}}}",
        json_string(&b.ty),
        labels.join(","),
        body_json(src, &b.body)
    )
}

fn cmd_json(args: &[String]) -> Result<bool, String> {
    let [p] = args else {
        return Err("json takes exactly one file".into());
    };
    let src = read(Path::new(p))?;
    match parse(&src) {
        Err(e) => {
            let f = lint::parse_finding(&src, &e);
            eprintln!(
                "{p}:{}:{}: {} {}: {}",
                f.line,
                f.column,
                f.rule.id(),
                f.rule.name(),
                e.summary
            );
            Ok(false)
        }
        Ok(body) => {
            println!("{}", body_json(&src, &body));
            Ok(true)
        }
    }
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    };
    let rest = &args[1..];
    if let Some(o) = rest.iter().find(|a| a.starts_with("--") && !matches!(a.as_str(), "--json" | "--stdout")) {
        cli::usage_error(format_args!("unknown option '{o}'"));
    }
    let r = match cmd.as_str() {
        "check" => cmd_check(rest),
        "lint" => cmd_lint(rest),
        "fix" => cmd_fix(rest),
        "json" => cmd_json(rest),
        "rules" => {
            for r in RULES {
                println!("{} {:24} {}", r.id(), r.name(), r.impact());
            }
            Ok(true)
        }
        "help" => {
            print!("{}", cli::usage_text(USAGE));
            Ok(true)
        }
        _ => cli::usage_error(format_args!("unknown command '{cmd}'")),
    };
    match r {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("hclguard: {e}");
            ExitCode::from(2)
        }
    }
}
