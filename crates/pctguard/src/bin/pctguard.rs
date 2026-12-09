//! `pctguard` CLI: strict percent-decode, or detect cross-decoder hazards.
//!
//!   pctguard decode '%2e%2e%2f'   # strict; prints decoded bytes as %XX-safe text or error
//!   pctguard detect '%C0%80'      # prints hazards, exit 1 if any
//!
//! With no argument, reads one line from stdin.

use pctguard::{hazards, decode_strict, Hazard};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
pctguard - strict percent-decoding, and a detector for strings that
Go, Python and Node decode differently

usage:
  pctguard decode [--json] [VALUE]    strict decode: print the decoded text, or ERROR
  pctguard detect [--json] [VALUE]    list the cross-decoder divergence hazards

Without VALUE, the value is read from standard input (trailing newlines are
removed). Decoded bytes that are not UTF-8 are printed as hex.
Put '--' before a VALUE that starts with '--'.

options:
  --json         print one JSON object: {\"input\", \"ok\", \"decoded\" | \"decoded_hex\" | \"error\"}
                 for decode, {\"input\", \"ok\", \"findings\"} for detect
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 the value decodes / no hazard, 1 rejected / a hazard was found,
2 usage or I/O error
";

fn message(h: Hazard) -> &'static str {
    match h {
        Hazard::MalformedPercent => "a % not followed by two hex digits: Python keeps it literally, Go and Node reject",
        Hazard::InvalidUtf8 => "the decoded bytes are not UTF-8: Python substitutes U+FFFD, Node throws, Go keeps the raw bytes",
        Hazard::PlusChar => "a literal +: Go QueryUnescape turns it into a space, Python, Node and Go PathUnescape keep it",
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
                match String::from_utf8(v.clone()) {
                    Ok(text) if json => {
                        println!("{{\"input\":{input},\"ok\":true,\"decoded\":{}}}", cli::json_str(&text));
                    }
                    Ok(text) => println!("{text}"),
                    Err(_) => {
                        // not UTF-8: show as hex so the bytes are unambiguous
                        let mut h = String::new();
                        for b in v {
                            h.push_str(&format!("{b:02x}"));
                        }
                        if json {
                            println!("{{\"input\":{input},\"ok\":true,\"decoded_hex\":\"{h}\"}}");
                        } else {
                            println!("(non-UTF-8 bytes) {h}");
                        }
                    }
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
                .map(|h| cli::finding_json(&format!("pctguard/{}", cli::kebab(&format!("{h:?}"))), "medium", message(*h)))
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
