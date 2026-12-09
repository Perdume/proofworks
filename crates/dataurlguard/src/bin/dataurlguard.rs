//! dataurlguard command line.
//!
//! ```text
//! dataurlguard [--json] [--fail-on low|medium|high] [URL...]
//! dataurlguard --canon [--base64|--percent] [URL...]
//! dataurlguard --decode URL
//! ```
//! Without URLs, reads one URL per line from standard input.
//!
//! Exit status: 0 when every URL passes, 1 when a finding reaches the
//! `--fail-on` level (default `medium`) or `--canon`/`--decode` get a URL that
//! browsers do not load, 2 on a usage error.

use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use dataurlguard::{Encoding, Kind, Quirk, Severity, canonicalize, check};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
dataurlguard - data: URLs exactly as browsers decode them (WHATWG), and the
ones backend parsers decode differently

usage:
  dataurlguard [--json] [--fail-on low|medium|high] [URL...]   check each URL
  dataurlguard --canon [--base64|--percent] [URL...]           print the canonical form
  dataurlguard --decode URL                                    write the decoded body

Without URL, reads one URL per line from standard input (blank lines skipped).

options:
  --json         print one JSON object per URL: {\"input\", \"ok\", \"browser\",
                 \"canonical\", \"backends\", \"findings\": [{\"rule\", \"severity\",
                 \"message\", \"backend\", \"kind\", \"detail\"}], ...}
  --fail-on L    exit 1 when a finding reaches L: low, medium (default) or high
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 every URL passes, 1 a finding reached --fail-on (or --canon or
--decode got a URL browsers do not load), 2 usage or I/O error
";

enum Mode {
    Check,
    Canon(Option<Encoding>),
    Decode,
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let mut mode = Mode::Check;
    let mut json = false;
    let mut fail_on = Severity::Medium;
    let mut urls: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--json" => json = true,
            "--canon" => mode = Mode::Canon(None),
            "--base64" | "--percent" => {
                let e = if a == "--base64" { Encoding::Base64 } else { Encoding::Percent };
                mode = Mode::Canon(Some(e));
            }
            "--decode" => mode = Mode::Decode,
            "--fail-on" => {
                fail_on = match args.next().as_deref() {
                    Some("low") => Severity::Low,
                    Some("medium") => Severity::Medium,
                    Some("high") => Severity::High,
                    _ => cli::usage_error("--fail-on needs low, medium or high"),
                }
            }
            "--" => urls.extend(args.by_ref()),
            s if s.starts_with("--") => cli::usage_error(format_args!("unknown option '{s}'")),
            _ => urls.push(a),
        }
    }
    if urls.is_empty() {
        cli::stdin_or_usage(USAGE);
        for line in io::stdin().lock().lines() {
            match line {
                Ok(l) if !l.is_empty() => urls.push(l),
                Ok(_) => {}
                Err(e) => {
                    eprintln!("dataurlguard: {e}");
                    return ExitCode::from(2);
                }
            }
        }
    }
    let out = io::stdout();
    let mut out = out.lock();
    let mut failed = false;
    match mode {
        Mode::Decode => {
            if urls.len() != 1 {
                cli::usage_error("--decode takes exactly one URL");
            }
            match dataurlguard::parse(&urls[0]) {
                Ok(d) => {
                    let _ = out.write_all(&d.body);
                }
                Err(e) => {
                    eprintln!("dataurlguard: browsers do not load this URL: {e}");
                    failed = true;
                }
            }
        }
        Mode::Canon(enc) => {
            for u in &urls {
                let r = match enc {
                    None => dataurlguard::canonical(u).map(Some),
                    Some(e) => dataurlguard::parse(u).map(|d| canonicalize(&d, e)),
                };
                match r {
                    Ok(Some(c)) => {
                        let _ = writeln!(out, "{c}");
                    }
                    Ok(None) => {
                        eprintln!("dataurlguard: body is not UTF-8, use --base64: {u}");
                        failed = true;
                    }
                    Err(e) => {
                        eprintln!("dataurlguard: browsers do not load this URL ({e}): {u}");
                        failed = true;
                    }
                }
            }
        }
        Mode::Check => {
            for u in &urls {
                let r = check(u);
                let fails = r.max_severity().is_some_and(|s| s >= fail_on);
                failed |= fails;
                let _ = if json { write_json(&mut out, u, &r, !fails) } else { write_text(&mut out, u, &r) };
            }
        }
    }
    if failed { ExitCode::from(1) } else { ExitCode::SUCCESS }
}


fn sev(s: Severity) -> &'static str {
    match s {
        Severity::Low => "low",
        Severity::Medium => "medium",
        Severity::High => "high",
    }
}

fn describe(k: &Kind) -> String {
    match k {
        Kind::Body => "decodes different body bytes".into(),
        Kind::Type { backend: Some(t) } => format!("reports type {t}"),
        Kind::Type { backend: None } => "reports no type".into(),
        Kind::BackendRejects => "rejects a URL browsers load".into(),
        Kind::BrowserRejects => "loads a URL browsers reject".into(),
    }
}

fn shown(body: &[u8]) -> String {
    let s: String = body.iter().take(48).flat_map(|&b| std::ascii::escape_default(b)).map(char::from).collect();
    if body.len() > 48 { format!("{s}...") } else { s }
}

fn write_text(out: &mut impl Write, u: &str, r: &dataurlguard::Report) -> io::Result<()> {
    writeln!(out, "{}", u.escape_debug())?;
    match &r.browser {
        Ok(d) => writeln!(out, "  browser: {} \"{}\" ({} bytes)", d.mime_type, shown(&d.body), d.body.len())?,
        Err(e) => writeln!(out, "  browser: not loaded ({e})")?,
    }
    for f in &r.findings {
        let detail = match r.backends.iter().find(|(b, _)| *b == f.backend).map(|(_, x)| x) {
            Some(Ok(d)) if f.kind == Kind::Body => format!(": \"{}\"", shown(&d.body)),
            _ => String::new(),
        };
        writeln!(out, "  [{}] {} {}{detail}", sev(f.severity), f.backend.name(), describe(&f.kind))?;
    }
    for q in &r.chromium_quirks {
        writeln!(out, "  [{}] chromium {}", sev(q.severity()), quirk_text(*q))?;
    }
    if r.browser.is_ok() && !r.canonical {
        if let Ok(c) = dataurlguard::canonical(u) {
            writeln!(out, "  canonical: {c}")?;
        }
    }
    Ok(())
}

fn quirk_text(q: Quirk) -> &'static str {
    match q {
        Quirk::TabOrNewline => "keeps a tab or newline the standard removes",
        Quirk::Hierarchical => "reads the type of a data:/ or data:// URL differently",
        Quirk::Charset => "reads this charset parameter differently",
    }
}

fn jstr(s: &str) -> String {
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

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn write_json(out: &mut impl Write, u: &str, r: &dataurlguard::Report, ok: bool) -> io::Result<()> {
    let browser = match &r.browser {
        Ok(d) => format!(
            "{{\"ok\":true,\"type\":{},\"essence\":{},\"base64\":{},\"body_hex\":\"{}\"}}",
            jstr(&d.mime_type.to_string()),
            jstr(&d.mime_type.essence()),
            d.base64,
            hex(&d.body)
        ),
        Err(e) => format!("{{\"ok\":false,\"error\":{}}}", jstr(&e.to_string())),
    };
    let backends: Vec<String> = r
        .backends
        .iter()
        .map(|(b, x)| match x {
            Ok(d) => format!(
                "{}:{{\"ok\":true,\"type\":{},\"body_hex\":\"{}\"}}",
                jstr(b.name()),
                d.type_.as_deref().map(jstr).unwrap_or("null".into()),
                hex(&d.body)
            ),
            Err(e) => format!("{}:{{\"ok\":false,\"error\":{}}}", jstr(b.name()), jstr(e)),
        })
        .collect();
    let findings: Vec<String> = r
        .findings
        .iter()
        .map(|f| {
            let kind = match &f.kind {
                Kind::Body => "body",
                Kind::Type { .. } => "type",
                Kind::BackendRejects => "backend-rejects",
                Kind::BrowserRejects => "browser-rejects",
            };
            let detail = jstr(&describe(&f.kind));
            format!(
                "{{\"rule\":\"dataurlguard/{kind}\",\"severity\":\"{}\",\"message\":{detail},\"backend\":{},\"kind\":\"{kind}\",\"detail\":{detail}}}",
                sev(f.severity),
                jstr(f.backend.name()),
            )
        })
        .collect();
    let canon = match dataurlguard::canonical(u) {
        Ok(c) => jstr(&c),
        Err(_) => "null".into(),
    };
    writeln!(
        out,
        "{{\"input\":{},\"ok\":{ok},\"browser\":{browser},\"canonical\":{},\"canonical_form\":{canon},\"backends\":{{{}}},\"findings\":[{}],\"chromium_quirks\":[{}]}}",
        jstr(u),
        r.canonical,
        backends.join(","),
        findings.join(","),
        r.chromium_quirks.iter().map(|q| jstr(q.name())).collect::<Vec<_>>().join(",")
    )
}
