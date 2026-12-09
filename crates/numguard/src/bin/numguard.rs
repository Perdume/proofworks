//! `numguard` CLI: strict-parse an integer string, or detect cross-parser
//! divergence hazards.
//!
//!   numguard parse  '010'       # strict; prints the canonical i64 or the error
//!   numguard detect '10abc'     # prints hazards, exit 1 if any
//!
//! With no argument, reads one line from stdin.

use numguard::{hazards, parse_strict, Hazard};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
numguard - strict integer parsing, and a detector for integer strings that
Go, Python, Node and C read differently

usage:
  numguard parse [--json] [VALUE]     strict parse: print the canonical i64, or ERROR
  numguard detect [--json] [VALUE]    list the cross-parser divergence hazards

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
        Hazard::Whitespace => "surrounding whitespace: Python, Node and C strip it and accept, Go Atoi rejects",
        Hazard::LeadingZeroOctal => "leading zero then a digit (010): C and base-0 parsers read it as octal",
        Hazard::RadixPrefix => "0x/0o/0b prefix: the value depends on which parser and base is used",
        Hazard::TrailingGarbage => "a number followed by junk (10abc): C strtol and JavaScript parseInt truncate",
        Hazard::NonAsciiDigit => "a non-ASCII byte: Python int() accepts Unicode decimal digits, the others reject",
        Hazard::Overflow => "beyond i64: Python is exact, Go errors, Node rounds to a float, C saturates",
        Hazard::Underscore => "a _ digit separator: Python and Go base 0 accept, JavaScript parseInt and C truncate",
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
                .map(|h| cli::finding_json(&format!("numguard/{}", cli::kebab(&format!("{h:?}"))), "medium", message(*h)))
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
