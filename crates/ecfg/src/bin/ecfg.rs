//! `ecfg` CLI: resolve EditorConfig properties for a path by walking the real
//! filesystem, or test a single section pattern.
//!
//!   ecfg <absolute-path>                  # resolve properties
//!   ecfg match <config-path> <pat> <path> # 1 if the section matches, else 0

use std::fs;
use std::path::{Path, PathBuf};

use ecfg::{matches, resolve, EcFile};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
ecfg - EditorConfig properties exactly as the reference implementations
resolve them (full glob: **, {a,b}, {1..9}, [seq]; root=true)

usage:
  ecfg [--json] PATH...                    resolve the properties of each file
  ecfg match CONFIG-PATH PATTERN PATH      print 1 if the section PATTERN of the
                                           .editorconfig at CONFIG-PATH matches PATH, else 0

PATH is resolved against the current directory; .editorconfig files are read
from its directory upwards until one says root=true. For each PATH prints
KEY=VALUE lines (with several PATHs, each block starts with '# PATH').

options:
  --json         print one JSON object per PATH: {\"input\", \"ok\", \"properties\": {KEY: VALUE}}
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success (match: the pattern matches), 1 match: it does not,
2 usage or I/O error
";

fn collect(target: &str) -> Vec<EcFile> {
    let mut files = Vec::new();
    let mut dir = Path::new(target).parent().map(PathBuf::from);
    while let Some(d) = dir {
        let p = d.join(".editorconfig");
        if let Ok(text) = fs::read_to_string(&p) {
            files.push(EcFile { path: p.to_string_lossy().into_owned(), text });
        }
        dir = d.parent().map(PathBuf::from);
        if d == Path::new("/") {
            break;
        }
    }
    files
}

fn absolute(p: &str) -> String {
    if Path::new(p).is_absolute() {
        return p.to_string();
    }
    match std::env::current_dir() {
        Ok(d) => d.join(p).to_string_lossy().into_owned(),
        Err(e) => cli::fatal(format_args!("cannot read the current directory: {e}")),
    }
}

pub fn main() {
    cli::std_flags(USAGE);
    let (flags, ops) = cli::flags_and_operands(&["--json"]);
    let json = !flags.is_empty();
    if ops.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing PATH");
    }
    if ops[0] == "match" {
        let [_, config, pat, path] = ops.as_slice() else {
            cli::usage_error("want: match CONFIG-PATH PATTERN PATH");
        };
        let m = matches(config, pat, path);
        println!("{}", if m { 1 } else { 0 });
        if !m {
            std::process::exit(cli::EXIT_FAIL);
        }
        return;
    }
    let many = ops.len() > 1;
    for p in &ops {
        let target = absolute(p);
        let files = collect(&target);
        let props = resolve(&target, &files);
        if json {
            let kv: Vec<String> =
                props.iter().map(|(k, v)| format!("{}:{}", cli::json_str(k), cli::json_str(v))).collect();
            println!("{{\"input\":{},\"ok\":true,\"properties\":{{{}}}}}", cli::json_str(p), kv.join(","));
            continue;
        }
        if many {
            println!("# {p}");
        }
        for (k, v) in props {
            println!("{k}={v}");
        }
    }
}
