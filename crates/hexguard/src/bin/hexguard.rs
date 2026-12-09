//! `hexguard` CLI: strict-decode a hex string, or detect cross-decoder hazards.
//!
//!   hexguard decode 'deadbeef'    # strict; prints bytes as hex, or the error
//!   hexguard detect 'dead beef'   # prints hazards, exit 1 if any
//!
//! With no argument, reads one line from stdin.

use hexguard::{hazards, decode_strict, Hazard};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
hexguard - strict hex decoding, and a detector for hex strings that
Go, Python and Node decode differently

usage:
  hexguard decode [--json] [VALUE]    strict decode: print the bytes as lowercase hex, or ERROR
  hexguard detect [--json] [VALUE]    list the cross-decoder divergence hazards

Without VALUE, the value is read from standard input (trailing newlines are
removed).
Put '--' before a VALUE that starts with '--'.

options:
  --json         print one JSON object: {\"input\", \"ok\", \"canonical\" | \"error\"}
                 for decode, {\"input\", \"ok\", \"findings\"} for detect
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 the value decodes / no hazard, 1 rejected / a hazard was found,
2 usage or I/O error
";

fn message(h: Hazard) -> &'static str {
    match h {
        Hazard::Whitespace => "ASCII whitespace: Python skips it, Go rejects, Node truncates",
        Hazard::InvalidChar => "a non-hex character: Go and Python reject, Node truncates at it",
        Hazard::OddLength => "an odd number of hex digits: Go and Python reject, Node drops the last nibble",
        #[allow(unreachable_patterns)]
        _ => "decoders disagree",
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
        Some(c) if c == "decode" || c == "detect" => c.clone(),
        Some(c) => cli::usage_error(format_args!("unknown command '{c}'")),
        None => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (decode or detect)")
        }
    };
    let s: Vec<u8> = match &ops[1..] {
        [v] => v.clone().into_bytes(),
        [] => cli::read_stdin_text(USAGE).trim_end_matches(['\n', '\r']).as_bytes().to_vec(),
        _ => cli::usage_error("too many arguments (one VALUE)"),
    };
    let input = cli::json_bytes(&s);
    let ok = if cmd == "decode" {
        match decode_strict(&s) {
            Ok(v) => {
                let mut hexed = String::with_capacity(v.len() * 2);
                for b in v {
                    hexed.push_str(&format!("{b:02x}"));
                }
                if json {
                    println!("{{\"input\":{input},\"ok\":true,\"canonical\":\"{hexed}\"}}");
                } else {
                    println!("{hexed}");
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
                .map(|h| cli::finding_json(&format!("hexguard/{}", cli::kebab(&format!("{h:?}"))), "medium", message(*h)))
                .collect();
            println!("{{\"input\":{input},\"ok\":{},\"findings\":[{}]}}", hz.is_empty(), f.join(","));
        } else if hz.is_empty() {
            println!("ok: no cross-decoder divergence (Go/Python/Node agree)");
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
