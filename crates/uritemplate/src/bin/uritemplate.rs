//! CLI: `uritemplate <template> [name=value ...]`
//!
//! Expands a URI Template against the given string variables and prints the
//! result. A `name=a,b,c` argument binds a list; plain `name=value` binds a
//! string. Exits non-zero if the template is invalid.

use std::process::ExitCode;

use uritemplate::{expand, Value};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: {} <template> [name=value | name=a,b,c ...]", args[0]);
        return ExitCode::from(2);
    }
    let template = &args[1];
    let mut vars: Vec<(&str, Value)> = Vec::new();
    for a in &args[2..] {
        if let Some(eq) = a.find('=') {
            let name = &a[..eq];
            let val = &a[eq + 1..];
            if val.contains(',') {
                vars.push((name, Value::List(val.split(',').map(|s| s.to_string()).collect())));
            } else {
                vars.push((name, Value::string(val)));
            }
        }
    }
    match expand(template, &vars) {
        Ok(s) => {
            println!("{}", s);
            ExitCode::SUCCESS
        }
        Err(_) => {
            eprintln!("invalid URI template: {}", template);
            ExitCode::from(1)
        }
    }
}
