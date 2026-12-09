//! `urlguard` command line: WHATWG URL parsing and SSRF parser-confusion checks.

use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use urlguard::confusion::Reading;
use urlguard::{analyze, check, Backend, Finding, Url, Verdict};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
urlguard - WHATWG URL parser and SSRF parser-confusion detector (zero dependencies)

usage:
  urlguard diff  [--json] [URL...]
      Which host does each parser extract, and where do clients connect?
      WHATWG (browsers, fetch, undici), Go net/url (1.24), Python
      urllib.parse (3.13), urllib3 parse_url (2.8) and the destination of
      Python requests (2.34). Exit 1 if any URL is DIVERGENT (some parser
      or client reads a different host or port).
  urlguard check [--json] [--schemes http,https] [URL...]
      Reject-if-ambiguous: accept only URLs every parser reads the same way,
      print the canonical URL, host and port. Exit 1 if any URL is rejected.
  urlguard parse [--json] [--base URL] [URL...]
      WHATWG URL components (href, protocol, username, password, host,
      hostname, port, pathname, search, hash, origin).

With no URL arguments, URLs are read from standard input, one per line.

options:
  --json         one JSON object per URL with \"input\" and \"ok\"; diff and check
                 add \"findings\": [{\"rule\", \"severity\", \"message\"}]
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 clean, 1 findings or rejections, 2 usage or I/O error
";

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn show_input(s: &str) -> String {
    s.chars().flat_map(|c| if c.is_control() { c.escape_default().collect::<Vec<_>>() } else { vec![c] }).collect()
}

fn reading_json(r: Option<Reading>, err: Option<String>) -> String {
    match (r, err) {
        (Some(r), _) => format!(
            "{{\"host\":{},\"port\":{},\"userinfo\":{}}}",
            json_str(&r.host.to_string()),
            r.port.map(|p| p.to_string()).unwrap_or_else(|| "null".into()),
            r.has_userinfo
        ),
        (None, Some(e)) => format!("{{\"error\":{}}}", json_str(&e)),
        (None, None) => "null".into(),
    }
}

fn diff(urls: &[String], json: bool, out: &mut impl Write) -> io::Result<bool> {
    let mut divergent = false;
    for u in urls {
        let a = analyze(u);
        let v = a.verdict();
        divergent |= v == Verdict::Divergent;
        let findings = a.findings();
        let err = |b: Backend| -> Option<String> {
            match b {
                Backend::Go => a.go.as_ref().err().map(|e| e.to_string()),
                Backend::Python => a.python.as_ref().err().map(|e| e.to_string()),
                Backend::Urllib3 => a.urllib3.as_ref().err().map(|e| e.to_string()),
                Backend::Requests => a.requests.as_ref().err().map(|e| e.to_string()),
            }
        };
        let w_err = a.whatwg.as_ref().err().map(|e| e.to_string());
        let groups = a.host_groups();
        if json {
            let f: Vec<String> = findings
                .iter()
                .map(|f| {
                    let (rule, sev) = match f {
                        Finding::HostMismatch { .. } => ("host-mismatch", "high"),
                        Finding::PortMismatch { .. } => ("port-mismatch", "high"),
                        Finding::BackendRejects(_) => ("backend-rejects", "low"),
                        Finding::WhatwgRejects(_) => ("whatwg-rejects", "low"),
                    };
                    format!(
                        "{{\"rule\":\"urlguard/{rule}\",\"severity\":\"{sev}\",\"message\":{}}}",
                        json_str(&f.to_string())
                    )
                })
                .collect();
            let b: Vec<String> = Backend::ALL.iter().map(|&b| format!("\"{}\":{}", b.short(), reading_json(a.reading(b), err(b)))).collect();
            let g: Vec<String> = groups
                .iter()
                .map(|(h, ps)| format!("{{\"host\":{},\"parsers\":[{}]}}", json_str(&h.to_string()), ps.iter().map(|p| json_str(p)).collect::<Vec<_>>().join(",")))
                .collect();
            writeln!(
                out,
                "{{\"input\":{},\"ok\":{},\"verdict\":{},\"whatwg\":{},{},\"hosts\":[{}],\"findings\":[{}]}}",
                json_str(u),
                v != Verdict::Divergent,
                json_str(&v.to_string()),
                reading_json(a.whatwg_reading(), w_err),
                b.join(","),
                g.join(","),
                f.join(",")
            )?;
            continue;
        }
        writeln!(out, "{}  {v}", show_input(u))?;
        let line = |r: Option<Reading>, e: Option<String>| match (r, e) {
            (Some(r), _) => r.to_string(),
            (None, Some(e)) => format!("error: {e}"),
            (None, None) => "error".into(),
        };
        writeln!(out, "  whatwg (browser/fetch)  {}", line(a.whatwg_reading(), w_err))?;
        writeln!(out, "  go net/url              {}", line(a.reading(Backend::Go), err(Backend::Go)))?;
        writeln!(out, "  python urllib           {}", line(a.reading(Backend::Python), err(Backend::Python)))?;
        writeln!(out, "  urllib3 parse_url       {}", line(a.reading(Backend::Urllib3), err(Backend::Urllib3)))?;
        writeln!(out, "  requests connects to    {}", line(a.reading(Backend::Requests), err(Backend::Requests)))?;
        if groups.len() > 1 {
            let g: Vec<String> = groups.iter().map(|(h, ps)| format!("{h} <- {}", ps.join(", "))).collect();
            writeln!(out, "  hosts: {}", g.join(" | "))?;
        }
        for f in &findings {
            let mark = if matches!(f, Finding::HostMismatch { .. } | Finding::PortMismatch { .. }) { "!" } else { "-" };
            writeln!(out, "  {mark} {f}")?;
        }
    }
    Ok(divergent)
}

fn check_cmd(urls: &[String], schemes: &[String], json: bool, out: &mut impl Write) -> io::Result<bool> {
    let schemes: Vec<&str> = schemes.iter().map(String::as_str).collect();
    let mut rejected = false;
    for u in urls {
        match check(u, &schemes) {
            Ok(c) => {
                if json {
                    writeln!(out, "{{\"input\":{},\"ok\":true,\"href\":{},\"host\":{},\"port\":{}}}", json_str(u), json_str(&c.url.href()), json_str(&c.host.to_string()), c.port)?;
                } else {
                    writeln!(out, "ok   {}  host {} port {}", c.url.href(), c.host, c.port)?;
                }
            }
            Err(r) => {
                rejected = true;
                if json {
                    let reason = json_str(&r.to_string());
                    writeln!(
                        out,
                        "{{\"input\":{},\"ok\":false,\"rule\":{},\"reason\":{reason},\"findings\":[{{\"rule\":{},\"severity\":\"high\",\"message\":{reason}}}]}}",
                        json_str(u),
                        json_str(r.code()),
                        json_str(&format!("urlguard/{}", r.code())),
                    )?;
                } else {
                    writeln!(out, "FAIL {}  {r}", show_input(u))?;
                }
            }
        }
    }
    Ok(rejected)
}

fn parse_cmd(urls: &[String], base: Option<&str>, json: bool, out: &mut impl Write) -> io::Result<bool> {
    let mut failed = false;
    for u in urls {
        let r = match base {
            Some(b) => Url::parse_with_base(u, b),
            None => Url::parse(u),
        };
        match r {
            Ok(p) => {
                let fields = [
                    ("href", p.href()),
                    ("protocol", p.protocol()),
                    ("username", p.username().to_owned()),
                    ("password", p.password().to_owned()),
                    ("host", p.host_str()),
                    ("hostname", p.hostname()),
                    ("port", p.port_str()),
                    ("pathname", p.pathname()),
                    ("search", p.search()),
                    ("hash", p.hash()),
                    ("origin", p.origin()),
                ];
                if json {
                    let body: Vec<String> = fields.iter().map(|(k, v)| format!("{}:{}", json_str(k), json_str(v))).collect();
                    writeln!(out, "{{\"input\":{},\"ok\":true,{}}}", json_str(u), body.join(","))?;
                } else {
                    for (k, v) in fields {
                        writeln!(out, "{k:9} {v}")?;
                    }
                    writeln!(out)?;
                }
            }
            Err(e) => {
                failed = true;
                if json {
                    writeln!(out, "{{\"input\":{},\"ok\":false,\"error\":{}}}", json_str(u), json_str(&e.to_string()))?;
                } else {
                    writeln!(out, "error     {e}  ({})\n", show_input(u))?;
                }
            }
        }
    }
    Ok(failed)
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let mut args = cli::args().skip(1);
    let Some(cmd) = args.next() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    };
    if cmd == "help" {
        print!("{}", cli::usage_text(USAGE));
        return ExitCode::SUCCESS;
    }
    if !matches!(cmd.as_str(), "diff" | "check" | "parse") {
        cli::usage_error(format_args!("unknown command '{cmd}'"));
    }
    let mut json = false;
    let mut base = None;
    let mut schemes: Vec<String> = vec!["http".into(), "https".into()];
    let mut urls = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--json" => json = true,
            "--base" => base = Some(args.next().unwrap_or_else(|| cli::usage_error("--base needs a URL"))),
            "--schemes" => {
                let v = args.next().unwrap_or_else(|| cli::usage_error("--schemes needs a list"));
                schemes = v.split(',').map(|s| s.trim().to_ascii_lowercase()).collect();
            }
            "--" => urls.extend(args.by_ref()),
            o if o.len() > 2 && o.starts_with("--") => cli::usage_error(format_args!("unknown option '{o}'")),
            _ => urls.push(a),
        }
    }
    if urls.is_empty() {
        cli::stdin_or_usage(USAGE);
        urls = io::stdin().lock().lines().map_while(Result::ok).filter(|l| !l.is_empty()).collect();
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    let r = match cmd.as_str() {
        "diff" => diff(&urls, json, &mut out),
        "check" => check_cmd(&urls, &schemes, json, &mut out),
        "parse" => parse_cmd(&urls, base.as_deref(), json, &mut out),
        _ => unreachable!("command checked above"),
    };
    let _ = out.flush();
    match r {
        Ok(false) => ExitCode::SUCCESS,
        Ok(true) => ExitCode::from(1),
        Err(e) => {
            eprintln!("urlguard: {e}");
            ExitCode::from(2)
        }
    }
}
