//! multiguard command line.
//!
//!   multiguard verify [OPTIONS] FILE...     accept or reject each body (exit 0 / 1)
//!   multiguard list [OPTIONS] FILE          the parts of an accepted body
//!   multiguard explain [RULE]               the rules and the parser split behind each
//!   multiguard targets                      the parsers rules protect
//!   multiguard filename NAME...             is a filename safe as a path, and its safe form
//!
//! OPTIONS
//!   -c, --content-type CT   the request's Content-Type header value
//!   -b, --boundary B        shorthand for -c 'multipart/form-data; boundary=B'
//!       --http              FILE is a raw HTTP request; Content-Type comes from its headers
//!   -t, --targets LIST      only these parsers (comma separated, see `targets`); default all
//!       --policy P          strict (default: ambiguity rules + P01 unsafe filenames) or ambiguity
//!       --json              one JSON object per file
//!   -q, --quiet             no output, exit status only
//!
//! FILE `-` reads standard input. Exit status: 0 accepted, 1 rejected, 2 usage or I/O error.

use std::io::{Read, Write};
use std::process::ExitCode;

use multiguard::{Form, Policy, Rejection, Rule, Target, Targets, filename};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
multiguard - multipart/form-data that every major form parser reads the same way

usage:
  multiguard verify [OPTIONS] FILE...     accept or reject each body
  multiguard list [OPTIONS] FILE          the parts of an accepted body
  multiguard explain [RULE]               the rules and the parser split behind each
  multiguard targets                      the parsers rules protect
  multiguard filename NAME...             is a filename safe as a path, and its safe form

FILE '-' reads standard input.

options:
  -c, --content-type CT   the request's Content-Type header value
  -b, --boundary B        shorthand for -c 'multipart/form-data; boundary=B'
      --http              FILE is a raw HTTP request; Content-Type comes from its headers
  -t, --targets LIST      only these parsers (comma separated, see `targets`); default all
      --policy P          strict (default: ambiguity rules + P01 unsafe filenames) or ambiguity
      --json              one JSON object per file: {\"input\", \"ok\", \"parts\"} or
                          {\"input\", \"ok\": false, \"findings\": [{\"rule\", \"code\",
                          \"severity\", \"message\", \"offset\", \"part\"}]}
  -q, --quiet             no output, exit status only
  -h, --help              print this help
  -V, --version           print the version

exit status: 0 accepted / safe, 1 rejected / unsafe, 2 usage or I/O error
";

struct Opts {
    content_type: Option<Vec<u8>>,
    http: bool,
    policy: Policy,
    json: bool,
    quiet: bool,
    files: Vec<String>,
}


fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { content_type: None, http: false, policy: Policy::STRICT, json: false, quiet: false, files: Vec::new() };
    let mut targets: Option<Targets> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            "-c" | "--content-type" => o.content_type = Some(val(a)?.into_bytes()),
            "-b" | "--boundary" => o.content_type = Some(format!("multipart/form-data; boundary={}", val(a)?).into_bytes()),
            "--http" => o.http = true,
            "-t" | "--targets" => {
                let mut t = Targets::NONE;
                for n in val(a)?.split(',') {
                    t = t.with(Target::from_name(n.trim()).ok_or(format!("unknown target {n:?} (see `multiguard targets`)"))?);
                }
                targets = Some(t);
            }
            "--policy" => {
                o.policy = match val(a)?.as_str() {
                    "strict" => Policy::STRICT,
                    "ambiguity" => Policy::AMBIGUITY_ONLY,
                    p => return Err(format!("unknown policy {p:?}")),
                }
            }
            "--json" => o.json = true,
            "-q" | "--quiet" => o.quiet = true,
            "--" => o.files.extend(it.by_ref().cloned()),
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option '{s}'")),
            _ => o.files.push(a.clone()),
        }
    }
    if let Some(t) = targets {
        o.policy.targets = t;
    }
    if o.files.is_empty() {
        return Err("no FILE".into());
    }
    if o.content_type.is_none() && !o.http {
        return Err("give the Content-Type (-c), the boundary (-b), or --http".into());
    }
    Ok(o)
}

fn read(path: &str) -> std::io::Result<Vec<u8>> {
    if path == "-" {
        cli::stdin_or_usage(USAGE);
        let mut v = Vec::new();
        std::io::stdin().read_to_end(&mut v)?;
        Ok(v)
    } else {
        std::fs::read(path)
    }
}

/// Splits a raw HTTP/1.x request into (Content-Type, body).
fn split_http(raw: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no end of the request headers (CRLF CRLF)")?;
    let head = &raw[..end];
    let body = &raw[end + 4..];
    let mut ct: Option<Vec<u8>> = None;
    let mut cl: Option<usize> = None;
    for line in head.split(|&c| c == b'\n').skip(1) {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some(colon) = line.iter().position(|&c| c == b':') else { continue };
        let name = &line[..colon];
        let value = line[colon + 1..].trim_ascii();
        if name.eq_ignore_ascii_case(b"content-type") {
            if ct.is_some() {
                return Err("Content-Type header given twice: front ends and applications pick different ones".into());
            }
            ct = Some(value.to_vec());
        } else if name.eq_ignore_ascii_case(b"content-length") {
            cl = Some(std::str::from_utf8(value).ok().and_then(|s| s.parse().ok()).ok_or("bad Content-Length")?);
        } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
            return Err("Transfer-Encoding is not supported: give the decoded body".into());
        }
    }
    let ct = ct.ok_or("no Content-Type header")?;
    if let Some(n) = cl {
        if n != body.len() {
            return Err(format!("Content-Length {n} but {} bytes follow the headers", body.len()));
        }
    }
    Ok((ct, body.to_vec()))
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn json_opt(s: Option<&str>) -> String {
    s.map(json_str).unwrap_or("null".into())
}

fn report(file: &str, res: &Result<Form, Rejection>, body: &[u8], o: &Opts, out: &mut impl Write) -> std::io::Result<()> {
    if o.quiet {
        return Ok(());
    }
    match (res, o.json) {
        (Ok(f), false) => writeln!(out, "{file}: accepted, {} part{}", f.parts.len(), if f.parts.len() == 1 { "" } else { "s" }),
        (Err(r), false) => writeln!(out, "{file}: rejected: {r}"),
        (Ok(f), true) => {
            let parts: Vec<String> = f
                .parts
                .iter()
                .map(|p| {
                    format!(
                        "{{\"name\":{},\"filename\":{},\"content_type\":{},\"offset\":{},\"size\":{}}}",
                        json_str(&p.name),
                        json_opt(p.filename.as_deref()),
                        json_opt(p.content_type.as_deref()),
                        p.data.start,
                        f.data(body, p).len()
                    )
                })
                .collect();
            let f = json_str(file);
            writeln!(out, "{{\"input\":{f},\"ok\":true,\"file\":{f},\"accepted\":true,\"parts\":[{}]}}", parts.join(","))
        }
        (Err(r), true) => {
            let f = json_str(file);
            writeln!(
                out,
                "{{\"input\":{f},\"ok\":false,\"file\":{f},\"accepted\":false,\"findings\":[{{\"rule\":\"multiguard/{}\",\"code\":\"{}\",\"severity\":\"high\",\"message\":{},\"offset\":{},\"part\":{}}}]}}",
                r.rule.name(),
                r.rule.code(),
                json_str(r.rule.info().what),
                r.offset,
                r.part.map(|p| p.to_string()).unwrap_or("null".into()),
            )
        }
    }
}

fn load(file: &str, o: &Opts) -> Result<(Vec<u8>, Vec<u8>), String> {
    let raw = read(file).map_err(|e| format!("{file}: {e}"))?;
    if o.http { split_http(&raw).map_err(|e| format!("{file}: {e}")) } else { Ok((o.content_type.clone().unwrap(), raw)) }
}

fn cmd_verify(args: &[String], list: bool) -> ExitCode {
    let o = match parse_opts(args) {
        Ok(o) => o,
        Err(e) => cli::usage_error(e),
    };
    let mut out = std::io::stdout().lock();
    let mut worst = 0u8;
    for file in &o.files {
        let (ct, body) = match load(file, &o) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("multiguard: {e}");
                worst = 2;
                continue;
            }
        };
        let res = multiguard::verify_with(&ct, &body, &o.policy);
        if list && !o.json {
            match &res {
                Ok(f) => {
                    for (i, p) in f.parts.iter().enumerate() {
                        let kind = if p.is_file() { "file " } else { "field" };
                        let _ = writeln!(
                            out,
                            "{i}\t{kind}\t{}\t{}\t{}\t{}",
                            p.name,
                            p.filename.as_deref().unwrap_or("-"),
                            p.content_type.as_deref().unwrap_or("-"),
                            f.data(&body, p).len()
                        );
                    }
                }
                Err(r) => {
                    let _ = writeln!(out, "{file}: rejected: {r}");
                }
            }
        } else {
            let _ = report(file, &res, &body, &o, &mut out);
        }
        if res.is_err() {
            worst = worst.max(1);
        }
    }
    ExitCode::from(worst)
}

fn cmd_explain(args: &[String]) -> ExitCode {
    let mut out = std::io::stdout().lock();
    if let Some(a) = args.first() {
        let Some(r) = Rule::lookup(a) else {
            cli::usage_error(format_args!("no rule '{a}' (multiguard explain lists them)"));
        };
        let i = r.info();
        let _ = writeln!(out, "{} {}\n\n  rejects:  {}\n  split:    {}", i.code, i.name, i.what, i.split);
        let kind = if i.framing {
            "framing: always applies".to_string()
        } else if i.split == "policy" {
            "policy: applies under --policy strict".to_string()
        } else {
            let t: Vec<&str> = i.protects.iter().map(|t| t.name()).collect();
            format!("semantic: applies when a target is one of {}", t.join(", "))
        };
        let _ = writeln!(out, "  kind:     {kind}");
        return ExitCode::SUCCESS;
    }
    for r in Rule::ALL {
        let i = r.info();
        let tag = if i.framing {
            "framing".to_string()
        } else if i.split == "policy" {
            "policy".to_string()
        } else {
            let t: Vec<&str> = i.protects.iter().map(|t| t.name()).collect();
            t.join(",")
        };
        let _ = writeln!(out, "{} {:22} {:40} {}", i.code, i.name, tag, i.what);
    }
    ExitCode::SUCCESS
}

fn cmd_filename(args: &[String]) -> ExitCode {
    if args.is_empty() {
        cli::usage_error("filename needs NAME");
    }
    let mut out = std::io::stdout().lock();
    let mut code = 0;
    for a in args {
        match filename::check(a) {
            Ok(()) => {
                let _ = writeln!(out, "{a:?}: safe");
            }
            Err(e) => {
                code = 1;
                let s = filename::sanitize(a).map(|s| format!("{s:?}")).unwrap_or("(nothing usable)".into());
                let _ = writeln!(out, "{a:?}: unsafe ({e}); safe form {s}");
            }
        }
    }
    ExitCode::from(code)
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "verify" => cmd_verify(rest, false),
        "list" => cmd_verify(rest, true),
        "explain" => cmd_explain(rest),
        "targets" => {
            for t in Target::ALL {
                println!("{:11} {}", t.name(), t.build());
            }
            ExitCode::SUCCESS
        }
        "filename" => cmd_filename(rest),
        "help" => {
            print!("{}", cli::usage_text(USAGE));
            ExitCode::SUCCESS
        }
        c => cli::usage_error(format_args!("unknown command '{c}'")),
    }
}
