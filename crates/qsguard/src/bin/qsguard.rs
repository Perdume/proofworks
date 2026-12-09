//! `qsguard` CLI: parse a query string under a chosen policy, or detect
//! HTTP-parameter-pollution hazards.
//!
//!   qsguard parse  [--policy strict|go|python|node] 'a=1&b=2'
//!   qsguard detect 'a=1;b=2'
//!
//! With no query argument, reads one line from stdin.

use qsguard::{diverges, hazards, parse, to_string_lossy, Hazard, Policy};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
qsguard - x-www-form-urlencoded / query-string parsing with an explicit
policy, and a detector for queries that Go, Python and Node split differently
(HTTP parameter pollution)

usage:
  qsguard parse [--policy strict|go|python|node] [--json] [QUERY]
                     print each KEY<TAB>VALUE pair in order (default policy strict)
  qsguard detect [--json] [QUERY]
                     list the HPP divergence hazards

Without QUERY, it is read from standard input (trailing newlines are removed).

options:
  --policy P     parse as strict, go, python or node does
  --json         print one JSON object: {\"input\", \"ok\", \"pairs\": [[KEY, VALUE]...],
                 \"rejected_semicolon\"} for parse, {\"input\", \"ok\", \"findings\"} for detect
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 parsed / no hazard, 1 a hazard was found, 2 usage or I/O error
";

fn message(h: Hazard) -> &'static str {
    match h {
        Hazard::SemicolonSeparator => {
            "a literal ';': Go rejects or partially parses it while Python and Node keep it in the value"
        }
        Hazard::BlankDrop => "a key with an empty value: Python drops it by default while Go and Node keep it",
        #[allow(unreachable_patterns)]
        _ => "parsers disagree",
    }
}

fn main() {
    cli::std_flags(USAGE);
    let mut json = false;
    let mut policy = Policy::strict();
    let mut ops = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => ops.extend(it.by_ref()),
            "--json" => json = true,
            "--policy" => {
                policy = match it.next().as_deref() {
                    Some("go") => Policy::go(),
                    Some("python") => Policy::python(),
                    Some("node") => Policy::node(),
                    Some("strict") => Policy::strict(),
                    Some(other) => cli::usage_error(format_args!("unknown policy '{other}' (want strict, go, python or node)")),
                    None => cli::usage_error("--policy needs a value"),
                };
            }
            _ => {
                cli::reject_option(&a);
                ops.push(a);
            }
        }
    }
    let cmd = match ops.first() {
        Some(c) if c == "parse" || c == "detect" => c.clone(),
        Some(c) => cli::usage_error(format_args!("unknown command '{c}'")),
        None => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (parse or detect)")
        }
    };
    let q = match &ops[1..] {
        [v] => v.clone(),
        [] => cli::read_stdin_text(USAGE).trim_end_matches(['\n', '\r']).to_string(),
        _ => cli::usage_error("too many arguments (one QUERY)"),
    };
    let qb = q.as_bytes();
    let input = cli::json_str(&q);
    if cmd == "parse" {
        let p = parse(qb, policy);
        if json {
            let pairs: Vec<String> = p
                .pairs
                .iter()
                .map(|(k, v)| format!("[{},{}]", cli::json_str(&to_string_lossy(k)), cli::json_str(&to_string_lossy(v))))
                .collect();
            println!(
                "{{\"input\":{input},\"ok\":true,\"pairs\":[{}],\"rejected_semicolon\":{}}}",
                pairs.join(","),
                p.rejected_semicolon
            );
            return;
        }
        if p.rejected_semicolon {
            println!("# note: a segment was rejected for containing ';'");
        }
        for (k, v) in &p.pairs {
            println!("{}\t{}", to_string_lossy(k), to_string_lossy(v));
        }
        return;
    }
    let hz = hazards(qb);
    if json {
        let f: Vec<String> = hz
            .iter()
            .map(|h| cli::finding_json(&format!("qsguard/{}", cli::kebab(&format!("{h:?}"))), "medium", message(*h)))
            .collect();
        println!("{{\"input\":{input},\"ok\":{},\"findings\":[{}]}}", hz.is_empty(), f.join(","));
    } else if hz.is_empty() {
        println!("ok: no HPP divergence (Go/Python/Node agree: {})", !diverges(qb));
    } else {
        for h in &hz {
            println!("HAZARD\t{h:?}");
        }
    }
    if !hz.is_empty() {
        std::process::exit(cli::EXIT_FAIL);
    }
}
