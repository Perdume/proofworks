//! `protocanon` command line: check that protobuf messages are in their one
//! canonical encoding, rewrite them into it, dump them, list rules.

use std::io::{self, BufRead, Read, Write};
use std::process::exit;

use protocanon::{CanonicalizeError, Class, Limits, Rule, Schema, Verdict};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
protocanon - is this protobuf message the one canonical encoding of its value,
and do the major parsers all read it the same way?

usage:
  protocanon check --descriptor SET --type NAME [--hex] [--json] FILE...
  protocanon canonicalize --descriptor SET --type NAME [--hex] [--drop-unknown] [FILE]
  protocanon dump --descriptor SET --type NAME [--hex] [FILE]
  protocanon batch --descriptor SET
  protocanon types --descriptor SET
  protocanon rules

SET is a FileDescriptorSet (protoc --include_imports --descriptor_set_out=SET,
or buf build -o SET). NAME is a fully qualified message name (pkg.Msg).
FILE '-' or no FILE reads standard input.

check prints one line per FILE: its verdict and the first rule it breaks.
  canonical      the one encoding of its message; every parser of the
                 differential reads it as that message
  non-canonical  a message every parser reads the same way, in another form
                 (malleable: signing or hashing these bytes is unsafe)
  ambiguous      bytes that parsers are known to read differently
  invalid        not a message of this type
canonicalize writes the canonical encoding (refuses ambiguous and invalid
input, and input with unknown fields unless --drop-unknown).
dump prints the decoded value in the differential's neutral JSON format.
batch reads lines 'TYPE HEX' on standard input and prints
'VERDICT RULE OFFSET RULES DUMP' for each: the verdict, its rule and offset,
every rule broken (comma-separated) and the decoded value ('-' if invalid).

options:
  --descriptor SET  the schema
  --type NAME       the message type
  --hex             input is hex text (whitespace ignored), output of
                    canonicalize is hex too
  --json            check: one JSON object per FILE, {\"input\", \"ok\",
                    \"findings\": [{\"rule\", \"severity\", \"message\", \"offset\"}],
                    \"verdict\", \"type\"}
  --drop-unknown    canonicalize: drop unknown fields instead of refusing
  --max-depth N     nesting limit (default 99: the deepest nesting every
                    parser of the differential reads)
  -h, --help        print this help
  -V, --version     print the version

exit status: 0 every input canonical (check) or done, 1 some input not
canonical or refused, 2 usage or I/O error
";

struct Opts {
    descriptor: Option<String>,
    ty: Option<String>,
    hex: bool,
    json: bool,
    drop_unknown: bool,
    max_depth: u32,
    files: Vec<String>,
}

fn parse_args(args: Vec<String>) -> Opts {
    let mut o = Opts {
        descriptor: None,
        ty: None,
        hex: false,
        json: false,
        drop_unknown: false,
        max_depth: protocanon::decode::DEFAULT_MAX_DEPTH,
        files: Vec::new(),
    };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => {
                o.files.extend(it.by_ref());
            }
            "--descriptor" | "--type" | "--max-depth" => {
                let Some(v) = it.next() else { cli::usage_error(format_args!("option '{a}' needs a value")) };
                match a.as_str() {
                    "--descriptor" => o.descriptor = Some(v),
                    "--type" => o.ty = Some(v),
                    _ => {
                        o.max_depth = v
                            .parse()
                            .unwrap_or_else(|_| cli::usage_error(format_args!("--max-depth: not a number: '{v}'")))
                    }
                }
            }
            "--hex" => o.hex = true,
            "--json" => o.json = true,
            "--drop-unknown" => o.drop_unknown = true,
            _ => {
                cli::reject_option(&a);
                o.files.push(a);
            }
        }
    }
    o
}

fn load_schema(o: &Opts) -> Schema {
    let Some(path) = &o.descriptor else { cli::usage_error("--descriptor SET is required") };
    let bytes = std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
    protocanon::parse_descriptor_set(&bytes).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
}

fn type_index(schema: &Schema, o: &Opts) -> usize {
    let Some(name) = &o.ty else { cli::usage_error("--type NAME is required") };
    schema.message_index(name).unwrap_or_else(|| cli::fatal(format_args!("no message type '{name}' in the descriptor set")))
}

fn unhex(text: &[u8]) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text.iter().copied().filter(|c| !c.is_ascii_whitespace()).collect();
    if digits.len() % 2 != 0 {
        return None;
    }
    let val = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    digits.chunks(2).map(|p| Some(val(p[0])? << 4 | val(p[1])?)).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn read_input(path: &str, o: &Opts) -> Result<Vec<u8>, String> {
    let raw = if path == "-" {
        cli::stdin_or_usage(USAGE);
        let mut v = Vec::new();
        io::stdin().lock().read_to_end(&mut v).map_err(|e| format!("cannot read standard input: {e}"))?;
        v
    } else {
        std::fs::read(path).map_err(|e| format!("{path}: {e}"))?
    };
    if o.hex {
        unhex(&raw).ok_or_else(|| format!("{path}: not hex"))
    } else {
        Ok(raw)
    }
}

fn severity(v: Verdict) -> &'static str {
    match v {
        Verdict::NonCanonical(_) => "medium",
        _ => "high",
    }
}

fn verdict_line(v: Verdict) -> String {
    match v.finding() {
        None => "canonical".to_string(),
        Some(f) => format!("{} {} at byte {}: {}", v.name(), f.rule.code(), f.offset, f.rule.describe()),
    }
}

fn cmd_check(o: Opts) -> i32 {
    let schema = load_schema(&o);
    let mi = type_index(&schema, &o);
    let limits = Limits { max_depth: o.max_depth };
    let files = if o.files.is_empty() { vec!["-".to_string()] } else { o.files.clone() };
    let mut all_ok = true;
    let mut io_err = false;
    let mut out = io::stdout().lock();
    for path in &files {
        let data = match read_input(path, &o) {
            Ok(d) => d,
            Err(e) => {
                all_ok = false;
                io_err = true;
                if o.json {
                    let _ = writeln!(out, "{{\"input\":{},\"ok\":false,\"findings\":[],\"error\":{}}}", cli::json_str(path), cli::json_str(&e));
                } else {
                    eprintln!("{}: {e}", cli::NAME);
                }
                continue;
            }
        };
        let r = protocanon::check(&schema, mi, &data, limits);
        let ok = r.verdict == Verdict::Canonical;
        all_ok &= ok;
        if o.json {
            let mut findings = Vec::new();
            let mut list = r.scan.findings.clone();
            list.extend(r.scan.malformed);
            list.sort_by_key(|f| f.offset);
            for f in list {
                let sev = match f.rule.class() {
                    Class::NonCanonical => "medium",
                    _ => "high",
                };
                let obj = cli::finding_json(&format!("protocanon/{}", f.rule.code()), sev, f.rule.describe());
                findings.push(format!("{},\"offset\":{}}}", &obj[..obj.len() - 1], f.offset));
            }
            let report = format!(
                "{{\"verdict\":{},\"severity\":{},\"type\":{}}}",
                cli::json_str(r.verdict.name()),
                cli::json_str(if ok { "none" } else { severity(r.verdict) }),
                cli::json_str(&schema.messages[mi].name)
            );
            let _ = writeln!(out, "{}", cli::json_line(path, ok, &findings, &report));
        } else {
            let _ = writeln!(out, "{path}: {}", verdict_line(r.verdict));
        }
    }
    if io_err && !o.json {
        return cli::EXIT_USAGE;
    }
    if all_ok { cli::EXIT_OK } else { cli::EXIT_FAIL }
}

fn single_input(o: &Opts) -> Vec<u8> {
    if o.files.len() > 1 {
        cli::usage_error("expects at most one FILE");
    }
    let path = o.files.first().map(String::as_str).unwrap_or("-");
    read_input(path, o).unwrap_or_else(|e| cli::fatal(e))
}

fn cmd_canonicalize(o: Opts) -> i32 {
    let schema = load_schema(&o);
    let mi = type_index(&schema, &o);
    let data = single_input(&o);
    let limits = Limits { max_depth: o.max_depth };
    match protocanon::canonicalize(&schema, mi, &data, limits, o.drop_unknown) {
        Ok(bytes) => {
            let mut out = io::stdout().lock();
            let _ = if o.hex { writeln!(out, "{}", hex(&bytes)) } else { out.write_all(&bytes) };
            cli::EXIT_OK
        }
        Err(e) => {
            match e {
                CanonicalizeError::Invalid(f) | CanonicalizeError::Ambiguous(f) => {
                    let kind = if matches!(e, CanonicalizeError::Invalid(_)) { "invalid" } else { "ambiguous" };
                    eprintln!("{}: refused, {kind}: {} at byte {}: {}", cli::NAME, f.rule.code(), f.offset, f.rule.describe());
                }
                CanonicalizeError::NotUtf8 => {
                    eprintln!("{}: refused: a string field holds invalid UTF-8, which has no canonical form", cli::NAME)
                }
                CanonicalizeError::Unknown => {
                    eprintln!("{}: refused: the message has unknown fields, which the canonical form drops (pass --drop-unknown)", cli::NAME)
                }
            }
            cli::EXIT_FAIL
        }
    }
}

fn cmd_dump(o: Opts) -> i32 {
    let schema = load_schema(&o);
    let mi = type_index(&schema, &o);
    let data = single_input(&o);
    match protocanon::decode(&schema, mi, &data, Limits { max_depth: o.max_depth }) {
        Ok(m) => {
            println!("{}", protocanon::dump(&schema, mi, &m));
            cli::EXIT_OK
        }
        Err(f) => {
            eprintln!("{}: invalid: {} at byte {}: {}", cli::NAME, f.rule.code(), f.offset, f.rule.describe());
            cli::EXIT_FAIL
        }
    }
}

fn cmd_batch(o: Opts) -> i32 {
    let schema = load_schema(&o);
    let limits = Limits { max_depth: o.max_depth };
    cli::stdin_or_usage(USAGE);
    let stdin = io::stdin();
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        let line = line.unwrap_or_else(|e| cli::fatal(format_args!("cannot read standard input: {e}")));
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (ty, hx) = line.split_once(' ').unwrap_or((line, ""));
        let Some(mi) = schema.message_index(ty) else { cli::fatal(format_args!("no message type '{ty}'")) };
        let Some(data) = unhex(hx.as_bytes()) else { cli::fatal(format_args!("not hex: '{hx}'")) };
        let r = protocanon::check(&schema, mi, &data, limits);
        let (rule, off) = match r.verdict.finding() {
            Some(f) => (f.rule.code(), f.offset.to_string()),
            None => ("-", "-".to_string()),
        };
        let d = match protocanon::decode(&schema, mi, &data, limits) {
            Ok(m) => protocanon::dump(&schema, mi, &m),
            Err(_) => "-".to_string(),
        };
        let all: Vec<&str> = Rule::ALL.iter().filter(|&&x| r.scan.has(x)).map(|x| x.code()).collect();
        let all = if all.is_empty() { "-".to_string() } else { all.join(",") };
        let _ = writeln!(out, "{} {rule} {off} {all} {d}", r.verdict.name());
    }
    cli::EXIT_OK
}

fn cmd_types(o: Opts) -> i32 {
    let schema = load_schema(&o);
    for m in &schema.messages {
        if !m.map_entry {
            println!("{}", m.name);
        }
    }
    cli::EXIT_OK
}

fn cmd_rules() -> i32 {
    for r in Rule::ALL {
        let class = match r.class() {
            Class::NonCanonical => "non-canonical",
            Class::Ambiguous => "ambiguous",
            Class::Invalid => "invalid",
        };
        println!("{:<22} {:<13} {}", r.code(), class, r.describe());
    }
    cli::EXIT_OK
}

fn main() {
    cli::std_flags(USAGE);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        cli::usage_error("missing command");
    }
    let cmd = args.remove(0);
    let o = parse_args(args);
    let code = match cmd.as_str() {
        "check" => cmd_check(o),
        "canonicalize" => cmd_canonicalize(o),
        "dump" => cmd_dump(o),
        "batch" => cmd_batch(o),
        "types" => cmd_types(o),
        "rules" => cmd_rules(),
        _ => cli::usage_error(format_args!("unknown command '{cmd}'")),
    };
    exit(code)
}
