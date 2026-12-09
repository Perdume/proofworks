//! `floatparse` CLI: strict-parse a float string, or detect cross-parser
//! divergence hazards.
//!
//!   floatparse parse  '0x1p4'     # strict; prints the canonical f64 or the error
//!   floatparse detect '1.5abc'    # prints hazards, exit 1 if any
//!
//! With no argument, reads one line from stdin.

use floatparse::{hazards, parse_strict, Hazard};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
floatparse - strict float parsing, and a detector for float strings that
Go, Python, Node and C read differently

usage:
  floatparse parse [--json] [VALUE]     strict parse: print the f64, or ERROR
  floatparse detect [--json] [VALUE]    list the cross-parser divergence hazards

Without VALUE, the value is read from standard input (trailing newlines are
removed).
Put '--' before a VALUE that starts with '--'.

options:
  --json         print one JSON object: {\"input\", \"ok\", \"canonical\" | \"error\"}
                 for parse, {\"input\", \"ok\", \"findings\"} for detect
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 the value parses / no hazard, 1 rejected / a hazard was found,
2 usage or I/O error
";

fn message(h: Hazard) -> &'static str {
    match h {
        Hazard::Empty => "empty or whitespace-only: JavaScript Number(\"\") is 0, the others reject it",
        Hazard::Whitespace => "surrounding whitespace: Python, Node and C accept, Go ParseFloat rejects",
        Hazard::HexFloat => "a 0x...p... hex float: Go and C accept, Python and Node reject",
        Hazard::RadixPrefix => "a 0b/0o prefix: JavaScript Number(\"0b101\") is 5, the others reject or truncate",
        Hazard::TrailingGarbage => "a number followed by junk (1.5abc, 1,5): C strtod and JavaScript parseFloat truncate",
        Hazard::Underscore => "a _ separator: Python and Go accept, JavaScript parseFloat and C truncate, Number gives NaN",
        Hazard::InfNan => "an inf/nan spelling: Node Number rejects what Go, Python and C accept",
        Hazard::Overflow => "overflows f64 (1e999): Go reports a range error, the others give Infinity",
        #[allow(unreachable_patterns)]
        _ => "parsers disagree",
    }
}

fn main() {
    cli::std_flags(USAGE);
    let mut json = false;
    let mut ops = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => ops.extend(it.by_ref()),
            "--json" => json = true,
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
    let s: Vec<u8> = match &ops[1..] {
        [v] => v.clone().into_bytes(),
        [] => cli::read_stdin_text(USAGE).trim_end_matches(['\n', '\r']).as_bytes().to_vec(),
        _ => cli::usage_error("too many arguments (one VALUE)"),
    };
    let input = cli::json_bytes(&s);
    let ok = if cmd == "parse" {
        match parse_strict(&s) {
            Ok(v) => {
                if json {
                    println!("{{\"input\":{input},\"ok\":true,\"canonical\":\"{v}\"}}");
                } else {
                    println!("{v}");
                }
                true
            }
            Err(e) => {
                if json {
                    println!("{{\"input\":{input},\"ok\":false,\"error\":{}}}", cli::json_str(&format!("{e:?}")));
                } else {
                    println!("ERROR: {e:?}");
                }
                false
            }
        }
    } else {
        let hz = hazards(&s);
        if json {
            let f: Vec<String> = hz
                .iter()
                .map(|h| cli::finding_json(&format!("floatparse/{}", cli::kebab(&format!("{h:?}"))), "medium", message(*h)))
                .collect();
            println!("{{\"input\":{input},\"ok\":{},\"findings\":[{}]}}", hz.is_empty(), f.join(","));
        } else if hz.is_empty() {
            println!("ok: no cross-parser divergence (Go/Python/Node/C agree)");
        } else {
            for h in &hz {
                println!("HAZARD\t{h:?}");
            }
        }
        hz.is_empty()
    };
    if !ok {
        std::process::exit(cli::EXIT_FAIL);
    }
}
