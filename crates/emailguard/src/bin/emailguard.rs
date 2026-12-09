//! `emailguard`: email address syntax, and what real parsers make of it.
use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;

use emailguard::desync::{self, Verdict};
use emailguard::hazards;
use emailguard::models::{Kind, Model, Reading};
use emailguard::{html, rfc5321, rfc5322};

const USAGE: &str = "emailguard - email address syntax, and what real parsers make of it

usage:
  emailguard check  [--json] [-x] [--smtputf8] ADDRESS...
        RFC 5321 Mailbox, RFC 5322 addr-spec / mailbox, HTML valid email
        address, and hazards (percent hack, quoted @, comments, ...)
  emailguard desync [--json] [-x] ADDRESS...
        what 12 parser and validator models read (Python, email-validator,
        Django, Go, validator.js, PHP, Jakarta Mail, Ruby, Chromium), and
        whether a parser's returned address parses back to the same mailbox
  emailguard models [--json]
        the modeled libraries and versions

With no ADDRESS, reads one per line from standard input. -x reads \\xHH, \\t,
\\r, \\n and \\\\ escapes in each address. --json prints one JSON object per
address. Exit status: 0 clean; 1 when an address is not a valid RFC 5321
Mailbox or has a hazard (check), or when two models read different mailboxes
or a returned address does not parse back (desync); 2 usage error.";

fn fail(msg: &str) -> ExitCode {
    eprintln!("emailguard: {msg}");
    eprintln!("Try 'emailguard --help'.");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut json = false;
    let mut escapes = false;
    let mut smtputf8 = false;
    let mut words: Vec<String> = Vec::new();
    let mut only_args = false;
    for a in std::env::args().skip(1) {
        if only_args {
            words.push(a);
            continue;
        }
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--version" | "-V" => {
                println!("emailguard {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--json" => json = true,
            "-x" => escapes = true,
            "--smtputf8" => smtputf8 = true,
            "--" => only_args = true,
            s if s.starts_with('-') && s.len() > 1 => return fail(&format!("unknown option '{s}'")),
            _ => words.push(a),
        }
    }
    if words.is_empty() {
        if std::io::stdin().is_terminal() {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        return fail("missing command");
    }
    let cmd = words.remove(0);
    if cmd == "models" {
        if !words.is_empty() {
            return fail("models takes no arguments");
        }
        models(json);
        return ExitCode::SUCCESS;
    }
    if cmd != "check" && cmd != "desync" {
        return fail(&format!("unknown command '{cmd}'"));
    }
    if smtputf8 && cmd != "check" {
        return fail("--smtputf8 applies to check only");
    }
    let raw: Vec<Vec<u8>> = if words.is_empty() {
        if std::io::stdin().is_terminal() {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        let mut v = Vec::new();
        for line in std::io::stdin().lock().split(b'\n') {
            let mut l = match line {
                Ok(l) => l,
                Err(e) => return fail(&format!("reading standard input: {e}")),
            };
            if l.last() == Some(&b'\r') {
                l.pop();
            }
            v.push(l);
        }
        v
    } else {
        words.iter().map(|w| w.as_bytes().to_vec()).collect()
    };
    let mut inputs: Vec<String> = Vec::new();
    for r in raw {
        let b = if escapes {
            match unescape(&r) {
                Some(b) => b,
                None => return fail(&format!("bad escape in '{}'", String::from_utf8_lossy(&r))),
            }
        } else {
            r
        };
        match String::from_utf8(b) {
            Ok(s) => inputs.push(s),
            Err(e) => return fail(&format!("not UTF-8: {}", show(&String::from_utf8_lossy(e.as_bytes())))),
        }
    }
    let out = std::io::stdout();
    let mut out = out.lock();
    let mut found = false;
    for s in &inputs {
        let (line, f) = if cmd == "check" { check(s, smtputf8, json) } else { desync_one(s, json) };
        found |= f;
        if writeln!(out, "{line}").is_err() {
            return ExitCode::from(2);
        }
    }
    if found { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn unescape(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        match b.get(i + 1)? {
            b'x' => {
                let h = std::str::from_utf8(b.get(i + 2..i + 4)?).ok()?;
                out.push(u8::from_str_radix(h, 16).ok()?);
                i += 4;
            }
            b't' => {
                out.push(b'\t');
                i += 2;
            }
            b'r' => {
                out.push(b'\r');
                i += 2;
            }
            b'n' => {
                out.push(b'\n');
                i += 2;
            }
            b'\\' => {
                out.push(b'\\');
                i += 2;
            }
            _ => return None,
        }
    }
    Some(out)
}

/// The string with control characters and invisible/bidi characters escaped.
fn show(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => o.push_str(&format!("\\x{:02x}", c as u32)),
            c if (0x80..0xa0).contains(&(c as u32))
                || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}') =>
            {
                o.push_str(&format!("\\u{{{:x}}}", c as u32))
            }
            c => o.push(c),
        }
    }
    o
}

fn js(s: &str) -> String {
    let mut o = String::from("\"");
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

fn opt_js(s: Option<&str>) -> String {
    s.map_or("null".into(), js)
}

fn check(s: &str, smtputf8: bool, json: bool) -> (String, bool) {
    let o = rfc5321::Options { smtputf8, ..Default::default() };
    let m5321 = rfc5321::parse_mailbox(s, o);
    let strict = rfc5322::Options { obsolete: false, utf8: smtputf8 };
    let obs = rfc5322::Options { obsolete: true, utf8: smtputf8 };
    let (form, r5322) = match rfc5322::parse_addr_spec(s, obs) {
        Ok(a) => (if a.obsolete { "obsolete addr-spec" } else { "addr-spec" }, Ok(())),
        Err(e) => match rfc5322::parse_mailbox(s, obs) {
            Ok(m) => (if m.addr.obsolete { "obsolete mailbox" } else { "mailbox" }, Ok(())),
            Err(_) => ("invalid", Err(rfc5322::parse_mailbox(s, strict).err().unwrap_or(e))),
        },
    };
    let html_ok = html::is_valid_email(s);
    let hz = hazards::scan(s);
    let found = m5321.is_err() || !hz.is_empty();
    if json {
        let mb = match &m5321 {
            Ok(m) => format!(
                "{{\"valid\":true,\"local\":{},\"domain\":{},\"canonical\":{}}}",
                js(&m.local),
                js(&m.domain.to_string()),
                js(&m.canonical())
            ),
            Err(e) => format!("{{\"valid\":false,\"error\":{},\"at\":{}}}", js(&e.to_string()), e.at),
        };
        let r = match &r5322 {
            Ok(()) => format!("{{\"valid\":true,\"form\":{}}}", js(form)),
            Err(e) => format!("{{\"valid\":false,\"error\":{},\"at\":{}}}", js(&e.to_string()), e.at),
        };
        let h: Vec<String> = hz.iter().map(|h| format!("{{\"kind\":{},\"at\":{}}}", js(h.kind.name()), h.at)).collect();
        let line = format!(
            "{{\"input\":{},\"rfc5321\":{mb},\"rfc5322\":{r},\"html\":{html_ok},\"hazards\":[{}]}}",
            js(s),
            h.join(",")
        );
        return (line, found);
    }
    let mut o = format!("{}\n", show(s));
    let label = if smtputf8 { "rfc5321 (smtputf8)" } else { "rfc5321" };
    match &m5321 {
        Ok(m) => o.push_str(&format!("  {label}: valid, {}\n", show(&m.canonical()))),
        Err(e) => o.push_str(&format!("  {label}: invalid: {e}\n")),
    }
    match &r5322 {
        Ok(()) => o.push_str(&format!("  rfc5322: {form}\n")),
        Err(e) => o.push_str(&format!("  rfc5322: invalid: {e}\n")),
    }
    o.push_str(&format!("  html: {}\n", if html_ok { "valid" } else { "invalid" }));
    if hz.is_empty() {
        o.push_str("  hazards: none");
    } else {
        let names: Vec<String> = hz.iter().map(|h| format!("{} (byte {})", h.kind.name(), h.at)).collect();
        o.push_str(&format!("  hazards: {}", names.join(", ")));
    }
    (o, found)
}

fn desync_one(s: &str, json: bool) -> (String, bool) {
    let a = desync::analyze(s);
    let v = a.verdict();
    let unstable = a.unstable();
    let found = matches!(v, Verdict::LocalSplit | Verdict::DomainSplit) || !unstable.is_empty();
    if json {
        let views: Vec<String> = a
            .views
            .iter()
            .map(|w| {
                let (state, addr) = match &w.reading {
                    Reading::Accept(x) => ("accept", js(x)),
                    Reading::Reject => ("reject", "null".into()),
                    Reading::Unmodeled => ("unmodeled", "null".into()),
                };
                let stable = w.stable.map_or("null".into(), |b| b.to_string());
                format!(
                    "{{\"model\":{},\"reading\":{},\"address\":{addr},\"local\":{},\"domain\":{},\"stable\":{stable}}}",
                    js(w.model.id()),
                    js(state),
                    opt_js(w.local.as_deref()),
                    opt_js(w.domain.as_deref())
                )
            })
            .collect();
        let line = format!("{{\"input\":{},\"verdict\":{},\"models\":[{}]}}", js(s), js(v.name()), views.join(","));
        return (line, found);
    }
    let mut o = format!("{}: {}", show(s), v.name());
    if v == Verdict::Rejected {
        return (o, false);
    }
    for ((local, domain), ms) in a.mailboxes() {
        let ids: Vec<&str> = ms.iter().map(|m| m.id()).collect();
        let what = match domain {
            Some(d) => format!("local \"{}\" domain \"{}\"", show(local), show(d)),
            None => format!("local \"{}\" no domain", show(local)),
        };
        o.push_str(&format!("\n  {what}  {}", ids.join(" ")));
    }
    let rej: Vec<&str> = a.views.iter().filter(|w| w.reading == Reading::Reject).map(|w| w.model.id()).collect();
    if !rej.is_empty() {
        o.push_str(&format!("\n  rejected  {}", rej.join(" ")));
    }
    let un: Vec<&str> = a.views.iter().filter(|w| w.reading == Reading::Unmodeled).map(|w| w.model.id()).collect();
    if !un.is_empty() {
        o.push_str(&format!("\n  not modeled  {}", un.join(" ")));
    }
    if !unstable.is_empty() {
        let ids: Vec<&str> = unstable.iter().map(|m| m.id()).collect();
        o.push_str(&format!("\n  returned address reads differently when parsed again  {}", ids.join(" ")));
    }
    (o, found)
}

fn models(json: bool) {
    for m in Model::ALL {
        let kind = match m.kind() {
            Kind::Parser => "parser",
            Kind::Validator => "validator",
        };
        if json {
            println!(
                "{{\"model\":{},\"kind\":{},\"call\":{},\"scope\":{}}}",
                js(m.id()),
                js(kind),
                js(m.call()),
                opt_js(m.scope())
            );
        } else {
            let scope = m.scope().map(|s| format!(" [only {s}]")).unwrap_or_default();
            println!("{:<17}{:<10}{}{scope}", m.id(), kind, m.call());
        }
    }
}
