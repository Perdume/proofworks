//! `jsonguard` CLI: strict-parse a JSON document, or detect cross-parser
//! divergence hazards.
//!
//!   jsonguard parse  '{"n": 1}'      # strict RFC 8259; prints OK or the error
//!   jsonguard detect '{"n": 1e999}'  # prints hazards, exit 1 if any
//!
//! With no document argument, reads all of stdin.

use jsonguard::{hazards, validate, Hazard};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
jsonguard - strict RFC 8259 JSON parsing, and a detector for documents that
Go, Python and Node parse differently

usage:
  jsonguard parse [--json] [VALUE]     strict parse: print OK, or ERROR with the byte offset
  jsonguard detect [--json] [VALUE]    list the cross-parser divergence hazards

Without VALUE, the document is read from all of standard input.
Put '--' before a VALUE that starts with '--'.
parse reads any depth (RFC 8259 sets no limit); detect says when a document
nests deeper than Go, Python and Node all read. Two things that readers part
on are not compared by detect: bytes in a string that are not UTF-8, and data
after the value.

options:
  --json         print one JSON object: {\"input\", \"ok\", \"error\", \"pos\" when rejected}
                 for parse, {\"input\", \"ok\", \"findings\"} for detect
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 the value parses / no hazard, 1 rejected / a hazard was found,
2 usage or I/O error
";

fn message(h: Hazard) -> &'static str {
    match h {
        Hazard::UnsafeInteger => "an integer beyond the exact range of f64: Python keeps it exact (and refuses more than 4,300 digits), Go and Node round it (and past 1.8e308 Go errors, Node gives Infinity)",
        Hazard::Overflow => "a number that overflows f64: Go errors, Python and Node give Infinity",
        Hazard::NanInfinityLiteral => "a NaN or Infinity literal: Python accepts, Go and Node reject",
        Hazard::LoneSurrogate => "a lone UTF-16 surrogate in a string: Go substitutes U+FFFD, Python and Node keep it",
        Hazard::NegativeZero => "the integer -0: Go and Node keep the sign, Python gives 0",
        Hazard::DeepNesting => "arrays and objects nested deeper than 9,998 levels: Python 3.13 raises RecursionError (3.14 goes by the stack it has left), Go refuses past 10,000, Node reads any depth",
        Hazard::ByteOrderMark => "a UTF-8 byte order mark before the document: Python's json.loads(bytes), a TextDecoder, fetch and require() drop it (two in a row: only fetch in Node), Go and JSON.parse(buffer.toString()) refuse the document",
        Hazard::Utf16OrUtf32 => "UTF-16 or UTF-32: Python's json.loads(bytes) decodes and reads it, Go and Node take the bytes for UTF-8 and refuse the document (of a bare number Go's json.Decoder may read the first digit)",
        #[allow(unreachable_patterns)]
        _ => "parsers disagree",
    }
}

pub fn main() {
    cli::std_flags(USAGE);
    let mut json = false;
    let mut ops = Vec::new();
    let mut it = cli::args().skip(1);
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
        [] => cli::read_stdin(USAGE),
        _ => cli::usage_error("too many arguments (one VALUE)"),
    };
    let input = cli::json_bytes(&s);
    let ok = if cmd == "parse" {
        // The verdict of the strict parser without its tree, so without its
        // limit of 128 levels: RFC 8259 sets none.
        match validate(&s) {
            Ok(()) => {
                if json {
                    println!("{{\"input\":{input},\"ok\":true}}");
                } else {
                    println!("OK: valid JSON (RFC 8259)");
                }
                true
            }
            Err(e) => {
                if json {
                    println!("{{\"input\":{input},\"ok\":false,\"error\":{},\"pos\":{}}}", cli::json_str(&format!("{:?}", e.kind)), e.pos);
                } else {
                    println!("ERROR: {:?} at byte {}", e.kind, e.pos);
                }
                false
            }
        }
    } else {
        let hz = hazards(&s);
        if json {
            let f: Vec<String> = hz
                .iter()
                .map(|h| cli::finding_json(&format!("jsonguard/{}", cli::kebab(&format!("{h:?}"))), "medium", message(*h)))
                .collect();
            println!("{{\"input\":{input},\"ok\":{},\"findings\":[{}]}}", hz.is_empty(), f.join(","));
        } else if hz.is_empty() {
            println!("ok: no hazard found (bytes that are not UTF-8 and data after the value are not compared)");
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
