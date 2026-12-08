//! `tarsync` command line: verify tar archives, list verified members,
//! explain rules.

use std::io::{self, Read, Write};
use std::process::ExitCode;
use tarsync::{gz, Ambiguity, Kind, Policy, Rule};

const USAGE: &str = "\
usage:
  tarsync verify [--policy strict|ambiguity] [--json] [--quiet] FILE...
  tarsync list   [--policy strict|ambiguity] FILE
  tarsync explain [RULE]

Accepts an archive only if GNU tar, CPython tarfile, Go archive/tar, tar-rs
and node-tar all read it the same way. FILE may be '-' for stdin. gzip input
(.tar.gz, .tgz, .crate) is decompressed with the built-in strict decoder.

exit status: 0 all accepted, 1 some rejected, 2 usage or I/O error";

enum Failure {
    Rejected(Ambiguity),
    Gzip(gz::GzError),
    Unsupported(&'static str),
    Io(io::Error),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Rejected(a) => write!(f, "{a}"),
            Failure::Gzip(e) => write!(f, "{e}"),
            Failure::Unsupported(m) => write!(f, "{m}"),
            Failure::Io(e) => write!(f, "{e}"),
        }
    }
}

const MAX_INPUT: usize = 8 << 30;

fn load(path: &str) -> Result<Vec<u8>, Failure> {
    let mut raw = Vec::new();
    if path == "-" {
        io::stdin().lock().read_to_end(&mut raw).map_err(Failure::Io)?;
    } else {
        raw = std::fs::read(path).map_err(Failure::Io)?;
    }
    if gz::is_gzip(&raw) {
        return gz::gunzip(&raw, MAX_INPUT).map_err(Failure::Gzip);
    }
    if raw.starts_with(b"\xfd7zXZ\0") || raw.starts_with(b"\x28\xb5\x2f\xfd") || raw.starts_with(b"BZh") {
        return Err(Failure::Unsupported("xz/zstd/bzip2 input: decompress first and pipe to `tarsync verify -`"));
    }
    Ok(raw)
}

fn check(path: &str, policy: Policy) -> Result<(Vec<u8>, tarsync::Canonical), Failure> {
    let data = load(path)?;
    let canon = tarsync::verify_with(&data, policy).map_err(Failure::Rejected)?;
    Ok((data, canon))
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

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let mut policy = Policy::STRICT;
    let (mut json, mut quiet) = (false, false);
    let mut files = Vec::new();
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--quiet" | "-q" => quiet = true,
            "--policy" => match it.next().map(String::as_str) {
                Some("strict") => policy = Policy::STRICT,
                Some("ambiguity") => policy = Policy::AMBIGUITY_ONLY,
                _ => {
                    eprintln!("--policy takes strict or ambiguity");
                    return ExitCode::from(2);
                }
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ => files.push(a.clone()),
        }
    }
    let out = io::stdout();
    let mut out = out.lock();
    match cmd.as_str() {
        "verify" => {
            if files.is_empty() {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
            let mut status = 0u8;
            for f in &files {
                let r = check(f, policy);
                let code = match &r {
                    Ok(_) => 0,
                    Err(Failure::Rejected(_) | Failure::Gzip(_)) => 1,
                    Err(_) => 2,
                };
                status = status.max(code);
                if json {
                    let line = match &r {
                        Ok((_, c)) => format!("{{\"file\":{},\"ok\":true,\"members\":{}}}", json_str(f), c.members.len()),
                        Err(Failure::Rejected(a)) => format!(
                            "{{\"file\":{},\"ok\":false,\"code\":\"{}\",\"rule\":\"{}\",\"offset\":{},\"field\":{}}}",
                            json_str(f),
                            a.rule.code(),
                            a.rule.name(),
                            a.offset,
                            a.field.map_or("null".to_string(), |x| json_str(x.name()))
                        ),
                        Err(e) => format!("{{\"file\":{},\"ok\":false,\"error\":{}}}", json_str(f), json_str(&e.to_string())),
                    };
                    let _ = writeln!(out, "{line}");
                } else {
                    match &r {
                        Ok((_, c)) if !quiet => {
                            let _ = writeln!(out, "OK      {f} ({} members)", c.members.len());
                        }
                        Ok(_) => {}
                        Err(e) => {
                            let _ = writeln!(out, "REJECT  {f}: {e}");
                        }
                    }
                }
            }
            ExitCode::from(status)
        }
        "list" => {
            let [f] = files.as_slice() else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            match check(f, policy) {
                Ok((_, c)) => {
                    for m in &c.members {
                        let link = match m.kind {
                            Kind::Symlink => format!(" -> {}", m.link),
                            Kind::Hardlink => format!(" link to {}", m.link),
                            _ => String::new(),
                        };
                        let _ = writeln!(out, "{} {:04o} {:>10} {}{}", m.kind.letter(), m.mode, m.size, m.path, link);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("REJECT  {f}: {e}");
                    ExitCode::from(1)
                }
            }
        }
        "explain" => {
            if let Some(name) = files.first() {
                let Some(r) = Rule::parse(name) else {
                    eprintln!("unknown rule {name}");
                    return ExitCode::from(2);
                };
                let _ = writeln!(out, "{} {}\n\n{}", r.code(), r.name(), r.explain().trim_end());
            } else {
                for r in Rule::ALL {
                    let first = r.explain().lines().next().unwrap_or("");
                    let _ = writeln!(out, "{}  {:<20} {}", r.code(), r.name(), first.trim());
                }
            }
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
