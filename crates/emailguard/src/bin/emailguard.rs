//! `emailguard`: email address syntax, and what real parsers make of it.
use std::io::Write;
use std::process::ExitCode;

use emailguard::desync::{self, Verdict};
use emailguard::hazards::{self, Severity};
use emailguard::models::{Kind, Model, Reading};
use emailguard::{html, rfc5321, rfc5322};

#[path = "../cli_std.rs"]
mod cli;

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

With no ADDRESS, reads one per line from standard input (blank lines skipped,
CRLF allowed). -x reads \\xHH, \\t, \\r, \\n and \\\\ escapes in each address.
--json prints one JSON object per address (JSON Lines) with \"input\", \"ok\" and
\"findings\" (rule emailguard/<name>, severity low|medium|high, message).

exit status:
  0  every address is a valid RFC 5321 Mailbox without hazards (check), or
     every model reads the same mailbox and it parses back (desync)
  1  some address is not, or has a hazard, or models disagree, or the model
     of a parser does not cover the address (comments or groups nested
     deeper than 100)
  2  usage error (unknown command or option, bad -x escape, input not UTF-8)";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let (flags, mut words) = cli::flags_and_operands(&["--json", "-x", "--smtputf8"]);
    let has = |f: &str| flags.iter().any(|g| g == f);
    let (json, escapes, smtputf8) = (has("--json"), has("-x"), has("--smtputf8"));
    if words.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    }
    let cmd = words.remove(0);
    if cmd == "models" {
        if !words.is_empty() {
            cli::usage_error("models takes no arguments");
        }
        models(json);
        return ExitCode::SUCCESS;
    }
    if cmd != "check" && cmd != "desync" {
        cli::usage_error(format_args!("unknown command '{cmd}'"));
    }
    if smtputf8 && cmd != "check" {
        cli::usage_error("--smtputf8 applies to check only");
    }
    let mut inputs: Vec<String> = Vec::new();
    for w in cli::operands_or_lines(words, USAGE) {
        if !escapes {
            inputs.push(w);
            continue;
        }
        let Some(b) = unescape(w.as_bytes()) else {
            cli::usage_error(format_args!("bad escape in '{}'", show(&w)));
        };
        match String::from_utf8(b) {
            Ok(s) => inputs.push(s),
            Err(e) => cli::usage_error(format_args!("not UTF-8: {}", show(&String::from_utf8_lossy(e.as_bytes())))),
        }
    }
    let out = std::io::stdout();
    let mut out = out.lock();
    let mut found = false;
    for s in &inputs {
        let (line, f) = if cmd == "check" { check(s, smtputf8, json) } else { desync_one(s, json) };
        found |= f;
        if writeln!(out, "{line}").is_err() {
            return ExitCode::from(cli::EXIT_USAGE as u8);
        }
    }
    ExitCode::from(if found { cli::EXIT_FAIL } else { cli::EXIT_OK } as u8)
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

/// A finding object with its byte offset added.
fn with_at(finding: String, at: usize) -> String {
    format!("{},\"at\":{at}}}", &finding[..finding.len() - 1])
}

fn opt_js(s: Option<&str>) -> String {
    s.map_or("null".into(), cli::json_str)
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
                cli::json_str(&m.local),
                cli::json_str(&m.domain.to_string()),
                cli::json_str(&m.canonical())
            ),
            Err(e) => format!("{{\"valid\":false,\"error\":{},\"at\":{}}}", cli::json_str(&e.to_string()), e.at),
        };
        let r = match &r5322 {
            Ok(()) => format!("{{\"valid\":true,\"form\":{}}}", cli::json_str(form)),
            Err(e) => format!("{{\"valid\":false,\"error\":{},\"at\":{}}}", cli::json_str(&e.to_string()), e.at),
        };
        let h: Vec<String> =
            hz.iter().map(|h| format!("{{\"kind\":{},\"at\":{}}}", cli::json_str(h.kind.name()), h.at)).collect();
        let mut findings: Vec<String> = Vec::new();
        if let Err(e) = &m5321 {
            let what = if smtputf8 { "RFC 5321 Mailbox (SMTPUTF8)" } else { "RFC 5321 Mailbox" };
            findings.push(with_at(
                cli::finding_json("emailguard/invalid-mailbox", Severity::High.name(), &format!("not an {what}: {e}")),
                e.at,
            ));
        }
        for h in &hz {
            let rule = format!("emailguard/{}", h.kind.name());
            findings.push(with_at(cli::finding_json(&rule, h.kind.severity().name(), h.kind.describe()), h.at));
        }
        let line = format!(
            "{{\"input\":{},\"ok\":{},\"findings\":[{}],\"rfc5321\":{mb},\"rfc5322\":{r},\"html\":{html_ok},\"hazards\":[{}]}}",
            cli::json_str(s),
            !found,
            findings.join(","),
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
    // A parser that was not run is not a parser that agrees: an address its
    // model does not cover never passes.
    let left_out: Vec<Model> = a.unmodeled().into_iter().filter(|m| m.kind() == Kind::Parser).collect();
    let found = matches!(v, Verdict::LocalSplit | Verdict::DomainSplit) || !unstable.is_empty() || !left_out.is_empty();
    if json {
        let views: Vec<String> = a
            .views
            .iter()
            .map(|w| {
                let (state, addr) = match &w.reading {
                    Reading::Accept(x) => ("accept", cli::json_str(x)),
                    Reading::Reject => ("reject", "null".into()),
                    Reading::Unmodeled => ("unmodeled", "null".into()),
                };
                let stable = w.stable.map_or("null".into(), |b| b.to_string());
                format!(
                    "{{\"model\":{},\"reading\":{},\"address\":{addr},\"local\":{},\"domain\":{},\"stable\":{stable}}}",
                    cli::json_str(w.model.id()),
                    cli::json_str(state),
                    opt_js(w.local.as_deref()),
                    opt_js(w.domain.as_deref())
                )
            })
            .collect();
        let mut findings: Vec<String> = Vec::new();
        if matches!(v, Verdict::LocalSplit | Verdict::DomainSplit) {
            let readings: Vec<String> = a
                .mailboxes()
                .iter()
                .map(|((local, domain), ms)| {
                    let ids: Vec<&str> = ms.iter().map(|m| m.id()).collect();
                    match domain {
                        Some(d) => format!("local \"{local}\" domain \"{d}\" ({})", ids.join(" ")),
                        None => format!("local \"{local}\" no domain ({})", ids.join(" ")),
                    }
                })
                .collect();
            let (rule, part) =
                if v == Verdict::DomainSplit { ("domain-split", "domains") } else { ("local-split", "local parts") };
            let msg = format!("models read different {part}: {}", readings.join("; "));
            findings.push(cli::finding_json(&format!("emailguard/{rule}"), Severity::High.name(), &msg));
        }
        if !unstable.is_empty() {
            let ids: Vec<&str> = unstable.iter().map(|m| m.id()).collect();
            let msg = format!("the address returned by {} reads differently when parsed again", ids.join(" "));
            findings.push(cli::finding_json("emailguard/unstable-reparse", Severity::Medium.name(), &msg));
        }
        if let Some(first) = left_out.first() {
            let ids: Vec<&str> = left_out.iter().map(|m| m.id()).collect();
            let msg = format!(
                "not read by {}: the model covers only {}",
                ids.join(" "),
                first.scope().unwrap_or("other input")
            );
            findings.push(cli::finding_json("emailguard/parser-not-modeled", Severity::Medium.name(), &msg));
        }
        let line = format!(
            "{{\"input\":{},\"ok\":{},\"findings\":[{}],\"verdict\":{},\"models\":[{}]}}",
            cli::json_str(s),
            !found,
            findings.join(","),
            cli::json_str(v.name()),
            views.join(",")
        );
        return (line, found);
    }
    let mut o = format!("{}: {}", show(s), v.name());
    if v == Verdict::Rejected && left_out.is_empty() {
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
                cli::json_str(m.id()),
                cli::json_str(kind),
                cli::json_str(m.call()),
                opt_js(m.scope())
            );
        } else {
            let scope = m.scope().map(|s| format!(" [only {s}]")).unwrap_or_default();
            println!("{:<17}{:<10}{}{scope}", m.id(), kind, m.call());
        }
    }
}
