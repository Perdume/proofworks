//! `ipresolve`: show how the C library reads a host string, and whether an
//! SSRF filter should let a connection to it through.
//!
//! ```text
//! ipresolve [--json] [--resolve] [--glibc | --musl] [--allow-legacy] [--escapes] HOST...
//! ipresolve [options] -        read hosts from stdin, one per line
//! ```
//!
//! Exit status: 0 when every host is allowed (or is an ordinary name and,
//! with `--resolve`, every address it resolves to is allowed), 1 when any
//! host is blocked, 2 on a usage error.

use std::io::{BufRead, Write};
use std::net::IpAddr;
use std::process::ExitCode;

use ipresolve::net::{Error, SystemInterfaces};
use ipresolve::{Gai, Hints, Libc, Policy, Reason, Verdict, check, classify, glibc};

const USAGE: &str = "usage: ipresolve [--json] [--resolve] [--glibc | --musl] [--allow-legacy] [--escapes] HOST... | -";

struct Opts {
    json: bool,
    resolve: bool,
    escapes: bool,
    policy: Policy<'static>,
}

fn unescape(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        match *b.get(i + 1)? {
            b'\\' => out.push(b'\\'),
            b't' => out.push(b'\t'),
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b'v' => out.push(0x0b),
            b'f' => out.push(0x0c),
            b'0' => out.push(0),
            b'x' => {
                let h = std::str::from_utf8(b.get(i + 2..i + 4)?).ok()?;
                out.push(u8::from_str_radix(h, 16).ok()?);
                i += 2;
            }
            _ => return None,
        }
        i += 2;
    }
    Some(out)
}

fn show_bytes(b: &[u8]) -> String {
    let mut s = String::new();
    for &c in b {
        match c {
            b'\\' => s.push_str("\\\\"),
            b'"' => s.push_str("\\\""),
            0x20..=0x7e => s.push(c as char),
            _ => s.push_str(&format!("\\x{c:02x}")),
        }
    }
    s
}

fn gai_text(g: Gai) -> String {
    match g {
        Gai::Addr(a) if a.scope_id != 0 => format!("{}%{}", a.ip, a.scope_id),
        Gai::Addr(a) => a.ip.to_string(),
        Gai::Lookup => "name lookup (/etc/hosts, DNS)".into(),
        Gai::Error(e) => format!("error {e:?} ({})", e.code()),
    }
}

fn gai_json(g: Gai) -> String {
    match g {
        Gai::Addr(a) => format!("{{\"addr\":\"{}\",\"scope_id\":{}}}", a.ip, a.scope_id),
        Gai::Lookup => "\"lookup\"".into(),
        Gai::Error(e) => format!("{{\"error\":\"{e:?}\",\"code\":{}}}", e.code()),
    }
}

fn reason_text(r: &Reason) -> String {
    match r {
        Reason::NotPublic { ip, dials, info } if ip != dials => {
            format!("not public: {ip} dials {dials}, {:?}", info.kind)
        }
        Reason::NotPublic { dials, info, .. } => match info.embedded {
            Some(v4) => format!("not public: {dials} is {:?} carrying {v4} ({:?})", info.kind, classify(IpAddr::V4(v4)).kind),
            None => format!("not public: {dials} is {:?}", info.kind),
        },
        Reason::LegacyForm(ip) => format!("legacy IPv4 form for {ip} (only inet_aton reads it)"),
        Reason::InetAtonPrefix(a) => format!("inet_aton reads {a} from the start and ignores the rest"),
        other => format!("{other:?}"),
    }
}

fn reason_name(r: &Reason) -> String {
    let s = format!("{r:?}");
    s.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_string()
}

/// Returns true when the host is allowed.
fn report(host: &[u8], o: &Opts, out: &mut impl Write) -> std::io::Result<bool> {
    let ifs = SystemInterfaces;
    let aton = glibc::inet_aton(host);
    let gg = Libc::Glibc.getaddrinfo(host, Hints::default(), &ifs);
    let gm = Libc::Musl.getaddrinfo(host, Hints::default(), &ifs);
    let v6text = host.split(|&b| b == b'%').next().unwrap_or(host);
    let strict = glibc::inet_pton4(host).is_some() || glibc::inet_pton6(v6text).is_some();
    let mut verdict = check(host, &o.policy);
    let mut resolved: Vec<IpAddr> = Vec::new();
    let mut resolve_err: Option<String> = None;
    if o.resolve && verdict == Verdict::Resolve {
        match std::str::from_utf8(host) {
            Ok(h) => match ipresolve::net::resolve(h, 0, &o.policy) {
                Ok(addrs) => {
                    resolved = addrs.iter().map(|a| a.ip()).collect();
                    resolved.dedup();
                }
                Err(Error::BlockedAddress(ip, r)) => {
                    resolved.push(ip);
                    verdict = Verdict::Block(r);
                }
                Err(e) => resolve_err = Some(e.to_string()),
            },
            Err(_) => resolve_err = Some("not UTF-8".into()),
        }
    }
    let allowed = match verdict {
        Verdict::Allow(_) => true,
        Verdict::Resolve => resolve_err.is_none(),
        Verdict::Block(_) => false,
    };
    if o.json {
        let (v, reason) = match &verdict {
            Verdict::Allow(ip) => (format!("\"allow\",\"dials\":\"{ip}\""), String::new()),
            Verdict::Resolve => ("\"resolve\"".to_string(), String::new()),
            Verdict::Block(r) => {
                let mut extra = format!(",\"reason\":\"{}\",\"detail\":\"{}\"", reason_name(r), show_bytes(reason_text(r).as_bytes()));
                if let Reason::NotPublic { dials, info, .. } = r {
                    extra.push_str(&format!(",\"dials\":\"{dials}\",\"kind\":\"{:?}\"", info.kind));
                }
                ("\"block\"".to_string(), extra)
            }
        };
        let res: Vec<String> = resolved.iter().map(|ip| format!("\"{ip}\"")).collect();
        writeln!(
            out,
            "{{\"host\":\"{}\",\"glibc_inet_aton\":{},\"glibc_getaddrinfo\":{},\"musl_getaddrinfo\":{},\"strict_literal\":{},\"verdict\":{}{}{}{}}}",
            show_bytes(host),
            aton.map_or("null".into(), |a| format!("\"{a}\"")),
            gai_json(gg),
            gai_json(gm),
            strict,
            v,
            reason,
            if o.resolve { format!(",\"resolved\":[{}]", res.join(",")) } else { String::new() },
            resolve_err.map_or(String::new(), |e| format!(",\"resolve_error\":\"{}\"", show_bytes(e.as_bytes()))),
        )?;
    } else {
        writeln!(out, "{}", show_bytes(host))?;
        writeln!(out, "  glibc inet_aton/inet_addr   {}", aton.map_or("invalid".into(), |a| a.to_string()))?;
        writeln!(out, "  glibc getaddrinfo           {}", gai_text(gg))?;
        writeln!(out, "  musl  getaddrinfo           {}", gai_text(gm))?;
        writeln!(out, "  inet_pton / strict parsers  {}", if strict { "valid" } else { "invalid" })?;
        if !resolved.is_empty() {
            let r: Vec<String> = resolved.iter().map(|ip| ip.to_string()).collect();
            writeln!(out, "  resolved                    {}", r.join(", "))?;
        }
        if let Some(e) = &resolve_err {
            writeln!(out, "  resolve error               {e}")?;
        }
        let v = match &verdict {
            Verdict::Allow(ip) => format!("ALLOW {ip}"),
            Verdict::Resolve if o.resolve && resolve_err.is_none() => "ALLOW (every resolved address is public)".into(),
            Verdict::Resolve => "RESOLVE (a name: check every address it resolves to)".into(),
            Verdict::Block(r) => format!("BLOCK {}", reason_text(r)),
        };
        writeln!(out, "  verdict                     {v}")?;
    }
    Ok(allowed)
}

fn main() -> ExitCode {
    let mut o = Opts { json: false, resolve: false, escapes: false, policy: Policy::default() };
    let mut hosts: Vec<Vec<u8>> = Vec::new();
    let mut stdin = false;
    let mut only_hosts = false;
    for a in std::env::args().skip(1) {
        if !only_hosts && a.starts_with('-') && a != "-" {
            match a.as_str() {
                "--json" => o.json = true,
                "--resolve" => o.resolve = true,
                "--escapes" => o.escapes = true,
                "--glibc" => o.policy = o.policy.only(Libc::Glibc),
                "--musl" => o.policy = o.policy.only(Libc::Musl),
                "--allow-legacy" => o.policy = o.policy.allow_legacy_forms(true),
                "--allow-single-label" => o.policy = o.policy.allow_single_label(true),
                "--" => only_hosts = true,
                "-h" | "--help" => {
                    println!("{USAGE}");
                    return ExitCode::SUCCESS;
                }
                _ => {
                    eprintln!("ipresolve: unknown option {a}\n{USAGE}");
                    return ExitCode::from(2);
                }
            }
        } else if a == "-" && !only_hosts {
            stdin = true;
        } else {
            hosts.push(a.into_bytes());
        }
    }
    if stdin {
        for line in std::io::stdin().lock().split(b'\n') {
            match line {
                Ok(mut l) => {
                    if l.last() == Some(&b'\r') {
                        l.pop();
                    }
                    hosts.push(l)
                }
                Err(e) => {
                    eprintln!("ipresolve: {e}");
                    return ExitCode::from(2);
                }
            }
        }
    }
    if hosts.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let mut all = true;
    for h in hosts {
        let h = if o.escapes {
            match std::str::from_utf8(&h).ok().and_then(unescape) {
                Some(b) => b,
                None => {
                    eprintln!("ipresolve: bad escape in {}", show_bytes(&h));
                    return ExitCode::from(2);
                }
            }
        } else {
            h
        };
        match report(&h, &o, &mut out) {
            Ok(ok) => all &= ok,
            Err(e) => {
                eprintln!("ipresolve: {e}");
                return ExitCode::from(2);
            }
        }
    }
    let _ = out.flush();
    if all { ExitCode::SUCCESS } else { ExitCode::from(1) }
}
