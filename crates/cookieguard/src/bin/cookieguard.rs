//! cookieguard: check cookies the way RFC 6265bis browsers and real server
//! stacks read them.
//!
//!     cookieguard audit  [-x] HEADER...        Cookie request header: pieces and findings
//!     cookieguard desync [-x] HEADER...        what each server stack sees
//!     cookieguard check  [-x] URL LINE...      Set-Cookie from URL: stored or rejected, and why
//!     cookieguard lint   [-x] LINE...          Set-Cookie against the server grammar
//!
//! With no HEADER or LINE, reads one per line from standard input. `-x` reads
//! `\xHH`, `\t`, `\r`, `\n` and `\\` escapes. Exit status: 0 clean, 1 when
//! something was found (any audit finding, any stack that differs, a
//! rejected cookie, a lint error), 2 for usage errors.
use std::io::{BufRead, Write};
use std::process::ExitCode;

use cookieguard::desync::{self, Kind};
use cookieguard::jar::{self, Jar, Origin, SetContext};
use cookieguard::lint::{self, Severity};
use cookieguard::models::Model;
use cookieguard::{prefix, request, set_cookie};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
cookieguard - cookies the way RFC 6265bis browsers and ten real server stacks read them

usage:
  cookieguard audit  [-x] HEADER...    Cookie request header: pieces and findings
  cookieguard desync [-x] HEADER...    what each server stack sees
  cookieguard check  [-x] URL LINE...  Set-Cookie from URL: stored or rejected, and why
  cookieguard lint   [-x] LINE...      Set-Cookie against the server grammar

With no HEADER or LINE, reads one per line from standard input.

options:
  -x             read \\xHH, \\t, \\r, \\n and \\\\ escapes in the input
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 clean, 1 something was found (an audit finding, a stack that
differs, a rejected cookie, a lint error), 2 usage or I/O error
";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let (_, mut args) = cli::flags_and_operands(&[]);
    let escapes = if let Some(i) = args.iter().position(|a| a == "-x") {
        args.remove(i);
        true
    } else {
        false
    };
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command (audit, desync, check or lint)");
    }
    let cmd = args.remove(0);
    if !matches!(cmd.as_str(), "audit" | "desync" | "check" | "lint") {
        cli::usage_error(format_args!("unknown command '{cmd}'"));
    }
    let url = if cmd == "check" {
        if args.is_empty() {
            cli::usage_error("check needs a URL");
        }
        Some(args.remove(0))
    } else {
        None
    };
    let inputs: Vec<Vec<u8>> = if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        let stdin = std::io::stdin();
        let mut v = Vec::new();
        for line in stdin.lock().split(b'\n') {
            let mut l = line.unwrap_or_else(|e| cli::fatal(format_args!("cannot read standard input: {e}")));
            if l.last() == Some(&b'\r') {
                l.pop();
            }
            v.push(l);
        }
        v
    } else {
        args.iter().map(|a| a.as_bytes().to_vec()).collect()
    };
    let inputs: Vec<Vec<u8>> = if escapes {
        match inputs.iter().map(|i| unescape(i)).collect::<Option<Vec<_>>>() {
            Some(v) => v,
            None => {
                cli::usage_error("bad escape in the input (-x)");
            }
        }
    } else {
        inputs
    };
    let out = std::io::stdout();
    let mut out = out.lock();
    let found = match cmd.as_str() {
        "audit" => inputs.iter().fold(false, |f, h| audit(&mut out, h) | f),
        "desync" => inputs.iter().fold(false, |f, h| desync(&mut out, h) | f),
        "lint" => inputs.iter().fold(false, |f, l| lint(&mut out, l) | f),
        "check" => {
            let url = url.unwrap_or_default();
            let Some((host, path, secure)) = parse_url(&url) else {
                eprintln!("not an http(s) URL: {url}");
                return ExitCode::from(2);
            };
            let origin = Origin { host: host.as_bytes(), path: path.as_bytes(), secure };
            inputs.iter().fold(false, |f, l| check(&mut out, &origin, l) | f)
        }
        _ => unreachable!("command checked above"),
    };
    let _ = out.flush();
    if found { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

/// Bytes as text: printable ASCII as is, the rest as `\xHH`.
fn show(b: &[u8]) -> String {
    let mut s = String::new();
    for &c in b {
        match c {
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7E => s.push(c as char),
            _ => s.push_str(&format!("\\x{c:02x}")),
        }
    }
    s
}

fn unescape(s: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] != b'\\' {
            out.push(s[i]);
            i += 1;
            continue;
        }
        match s.get(i + 1)? {
            b'\\' => out.push(b'\\'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            b'n' => out.push(b'\n'),
            b'x' => {
                let h = std::str::from_utf8(s.get(i + 2..i + 4)?).ok()?;
                out.push(u8::from_str_radix(h, 16).ok()?);
                i += 2;
            }
            _ => return None,
        }
        i += 2;
    }
    Some(out)
}

/// `http(s)://host[:port]/path?query#frag` to (lowercase host, path, secure).
fn parse_url(url: &str) -> Option<(String, String, bool)> {
    let (secure, rest) =
        if let Some(r) = url.strip_prefix("https://") { (true, r) } else { (false, url.strip_prefix("http://")?) };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let authority = authority.rsplit('@').next()?;
    let host =
        if authority.starts_with('[') { &authority[..=authority.find(']')?] } else { authority.split(':').next()? };
    if host.is_empty() {
        return None;
    }
    let path = &rest[end..];
    let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
    let path = if path.is_empty() { "/" } else { path };
    Some((host.to_ascii_lowercase(), path.to_string(), secure))
}

fn audit(out: &mut impl Write, h: &[u8]) -> bool {
    let a = request::audit(h);
    let _ = writeln!(out, "header: {}", show(h));
    for (i, p) in a.pieces.iter().enumerate() {
        let _ = writeln!(out, "  [{i}] name={} value={} ({:?})", show(p.name), show(p.value), p.origin);
    }
    for f in &a.findings {
        let _ = writeln!(out, "  finding: {} {:?}", f.describe(), f);
    }
    let _ = writeln!(
        out,
        "  {}",
        if a.findings.is_empty() {
            "clean: every modeled server stack reads it the same way"
        } else if a.from_browser() {
            "a browser can send this, but server stacks may read it differently"
        } else {
            "no conforming browser sends this header"
        }
    );
    !a.findings.is_empty()
}

fn desync(out: &mut impl Write, h: &[u8]) -> bool {
    let r = desync::analyze(h);
    let _ = writeln!(out, "header: {}", show(h));
    let browser: Vec<String> = r
        .audit
        .pieces
        .iter()
        .map(|p| match p.origin {
            request::Origin::Nameless => format!("[nameless] {}", show(p.value)),
            _ => format!("{}={}", show(p.name), show(p.value)),
        })
        .collect();
    let _ = writeln!(out, "  {:<16} {}", "browser", browser.join(" | "));
    for m in Model::ALL {
        let line = match r.view(m) {
            None => "REJECTS THE HEADER".to_string(),
            Some(v) => v
                .iter()
                .map(|(n, v)| match v {
                    Some(v) => format!("{}={}", show(n), show(v)),
                    None => format!("{}(no value)", show(n)),
                })
                .collect::<Vec<_>>()
                .join(" | "),
        };
        let mark = if r.differences.iter().any(|d| d.model == m) { "*" } else { " " };
        let _ = writeln!(out, "{mark} {:<16} {line}", m.id());
    }
    for d in &r.differences {
        let what = match d.kind {
            Kind::Rejected => String::new(),
            _ if d.name.is_empty() => " the nameless cookie".to_string(),
            _ => format!(" {}", show(&d.name)),
        };
        let _ = writeln!(out, "  difference: {} on{what}: {}", d.model.id(), d.kind.describe());
    }
    if r.consistent() {
        let _ = writeln!(out, "  consistent: all {} stacks see the cookies the header carries", Model::ALL.len());
    }
    !r.consistent()
}

fn lint(out: &mut impl Write, l: &[u8]) -> bool {
    let lints = lint::lint(l);
    let _ = writeln!(out, "set-cookie: {}", show(l));
    for x in &lints {
        let _ = writeln!(out, "  {:?}: {:?}", x.severity(), x);
    }
    if lints.is_empty() {
        let _ = writeln!(out, "  ok");
    }
    lints.iter().any(|x| x.severity() == Severity::Error)
}

fn check(out: &mut impl Write, origin: &Origin<'_>, l: &[u8]) -> bool {
    let _ = writeln!(out, "set-cookie: {}", show(l));
    let parsed = match set_cookie::parse(l) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(out, "  ignored by browsers: {e:?}");
            return true;
        }
    };
    for v in prefix::check(&parsed, jar::default_path(origin.path)) {
        let _ = writeln!(out, "  prefix: {}", v.reason());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    match Jar::new().check(&parsed, origin, &SetContext::HTTP, now) {
        Ok(c) => {
            let expiry = if c.persistent { c.expiry.to_string() } else { "session".to_string() };
            let _ = writeln!(
                out,
                "  stored: name={} value={} domain={}{} path={} expiry={} secure={} httponly={} samesite={:?}",
                show(&c.name),
                show(&c.value),
                show(&c.domain),
                if c.host_only { " (host-only)" } else { "" },
                show(&c.path),
                expiry,
                c.secure_only,
                c.http_only,
                c.same_site
            );
            for s in &parsed.skipped {
                let _ = writeln!(out, "  ignored attribute {}: {:?}", show(s.name), s.reason);
            }
            false
        }
        Err(e) => {
            let _ = writeln!(out, "  rejected ({}): {}", e.section(), e.reason());
            true
        }
    }
}
