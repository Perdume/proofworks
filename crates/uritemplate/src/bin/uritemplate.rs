//! CLI: `uritemplate <template> [name=value ...]`
//!
//! Expands a URI Template against the given string variables and prints the
//! result. A `name=a,b,c` argument binds a list; plain `name=value` binds a
//! string. Exits non-zero if the template is invalid.

use std::process::ExitCode;

use uritemplate::{expand, Value};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
uritemplate - RFC 6570 URI Template expansion (all four levels; the official
uritemplate-test suite passes)

usage:
  uritemplate [--json] TEMPLATE [NAME=VALUE | NAME=A,B,C ...]

Expands TEMPLATE and prints the result. NAME=VALUE binds a string,
NAME=A,B,C binds a list.

options:
  --json         print one JSON object: {\"input\", \"ok\", \"expanded\" | \"error\"}
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 expanded, 1 the template is invalid, 2 usage or I/O error
";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let (flags, ops) = cli::flags_and_operands(&["--json"]);
    let json = !flags.is_empty();
    let Some(template) = ops.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing TEMPLATE");
    };
    let mut vars: Vec<(&str, Value)> = Vec::new();
    for a in &ops[1..] {
        let Some((name, val)) = a.split_once('=') else {
            cli::usage_error(format_args!("'{a}' is not NAME=VALUE"));
        };
        if val.contains(',') {
            vars.push((name, Value::List(val.split(',').map(|s| s.to_string()).collect())));
        } else {
            vars.push((name, Value::string(val)));
        }
    }
    match expand(template, &vars) {
        Ok(s) => {
            if json {
                println!("{{\"input\":{},\"ok\":true,\"expanded\":{}}}", cli::json_str(template), cli::json_str(&s));
            } else {
                println!("{s}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            if json {
                println!(
                    "{{\"input\":{},\"ok\":false,\"error\":{}}}",
                    cli::json_str(template),
                    cli::json_str(&format!("{e:?}"))
                );
            } else {
                eprintln!("uritemplate: invalid URI template: {template}");
            }
            ExitCode::from(1)
        }
    }
}
