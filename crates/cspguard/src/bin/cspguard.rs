//! cspguard: Content Security Policy decisions as Chromium makes them.
//!
//!     cspguard check --page URL [POLICIES] [OPTIONS] TYPE [TARGET...]
//!     cspguard parse [POLICIES]
//!     cspguard lint  [POLICIES]
//!     cspguard hash  [--alg ALG] [TEXT...]
//!
//! Exit status: 0 allowed / nothing found, 1 blocked / lint warnings,
//! 2 usage errors.
use std::io::{BufRead, IsTerminal, Read, Write};
use std::process::ExitCode;

use cspguard::hash::{Algorithm, source_expression};
use cspguard::lint::{Severity, lint};
use cspguard::policy::{Delivery, Disposition, Policy, Value};
use cspguard::source::TokenKind;
use cspguard::{Destination, EvalKind, Inline, InlineKind, Page, Request, Url, Verdict};

const USAGE: &str = "\
cspguard: Content Security Policy (CSP Level 3) decisions as Chromium makes them

usage:
  cspguard check --page URL [POLICIES] [OPTIONS] TYPE [TARGET...]
      may the document at URL load TARGET (or run it)? one result per TARGET
  cspguard parse [POLICIES]
      the policies as the browser reads them: directives, sources, warnings
  cspguard lint [POLICIES]
      what is ignored, can never match, or does not do what it seems to
  cspguard hash [--alg sha256|sha384|sha512] [TEXT...]
      the hash source expression for inline TEXT (standard input if none)

POLICIES (repeatable; parse and lint read header lines from standard input
when none is given, 'Content-Security-Policy[-Report-Only]:' prefixes allowed):
  -p, --policy VALUE        a Content-Security-Policy header value
  -r, --report-only VALUE   a Content-Security-Policy-Report-Only header value
  -m, --meta VALUE          a <meta http-equiv=Content-Security-Policy> content

check OPTIONS:
  --page URL          the document's URL ('self' is its origin)
  --nonce N           the element's nonce attribute
  --integrity META    the script's integrity attribute
  --dynamic           inserted by a script, not by the HTML parser
  --redirected        TARGET was reached through a redirect (paths ignored)

TYPE and TARGET:
  script style img font connect media object frame fencedframe worker
  manifest base form                 TARGET is a URL (relative to --page)
  inline-script inline-style script-attr style-attr javascript-url
  speculationrules                   TARGET is the code (a javascript: URL
                                     for javascript-url)
  eval wasm trusted-eval             no TARGET
  framed                             TARGETs are the ancestors' URLs,
                                     parent first

  --json              one JSON object per line instead of text
  -h, --help          this help
  -V, --version       the version

exit status: 0 allowed (check) or no warnings (lint), 1 blocked or warnings,
2 usage error";

struct Usage(String);

fn usage_err(msg: impl Into<String>) -> Usage {
    Usage(msg.into())
}

#[derive(Default)]
struct Opts {
    policies: Vec<(Disposition, Delivery, String)>,
    page: Option<String>,
    nonce: String,
    integrity: String,
    dynamic: bool,
    redirected: bool,
    json: bool,
    alg: Option<String>,
    rest: Vec<String>,
}

fn parse_args(cmd: &str, args: Vec<String>) -> Result<Opts, Usage> {
    let mut o = Opts::default();
    let mut it = args.into_iter();
    let mut only_positional = false;
    while let Some(a) = it.next() {
        if only_positional || !a.starts_with('-') || a == "-" {
            o.rest.push(a);
            continue;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        let mut value = |what: &str| -> Result<String, Usage> {
            match inline.clone() {
                Some(v) => Ok(v),
                None => it.next().ok_or_else(|| usage_err(format!("option '{what}' needs a value"))),
            }
        };
        let policy_cmd = matches!(cmd, "check" | "parse" | "lint");
        match name.as_str() {
            "--" => only_positional = true,
            "-p" | "--policy" if policy_cmd => o.policies.push((Disposition::Enforce, Delivery::Header, value(&name)?)),
            "-r" | "--report-only" if policy_cmd => {
                o.policies.push((Disposition::Report, Delivery::Header, value(&name)?))
            }
            "-m" | "--meta" if policy_cmd => o.policies.push((Disposition::Enforce, Delivery::Meta, value(&name)?)),
            "--page" if cmd == "check" => o.page = Some(value(&name)?),
            "--nonce" if cmd == "check" => o.nonce = value(&name)?,
            "--integrity" if cmd == "check" => o.integrity = value(&name)?,
            "--dynamic" if cmd == "check" && inline.is_none() => o.dynamic = true,
            "--redirected" if cmd == "check" && inline.is_none() => o.redirected = true,
            "--alg" if cmd == "hash" => o.alg = Some(value(&name)?),
            "--json" if inline.is_none() => o.json = true,
            _ => return Err(usage_err(format!("unknown option '{name}' for '{cmd}'"))),
        }
    }
    Ok(o)
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.first().is_some_and(|a| a == "-V" || a == "--version") {
        println!("cspguard {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args.is_empty() {
        eprintln!("cspguard: missing command (check, parse, lint or hash)");
        eprintln!("Try 'cspguard --help'.");
        return ExitCode::from(2);
    }
    let cmd = args.remove(0);
    let result = match cmd.as_str() {
        "check" | "parse" | "lint" | "hash" => match parse_args(&cmd, args) {
            Ok(o) => match cmd.as_str() {
                "check" => check(o),
                "parse" => parse(o),
                "lint" => run_lint(o),
                _ => hash(o),
            },
            Err(e) => Err(e),
        },
        _ => Err(usage_err(format!("unknown command '{cmd}'"))),
    };
    match result {
        Ok(code) => ExitCode::from(code),
        Err(Usage(msg)) => {
            eprintln!("cspguard: {msg}");
            eprintln!("Try 'cspguard --help'.");
            ExitCode::from(2)
        }
    }
}

// ---------------------------------------------------------------------------
// Policies.

/// Header lines from standard input: `Name: value` or a bare value.
fn policies_from_stdin() -> Result<Vec<(Disposition, Delivery, String)>, Usage> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(usage_err("no policy given (use -p, -r, -m, or pipe header lines in)"));
    }
    let mut out = Vec::new();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| usage_err(format!("standard input: {e}")))?;
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-security-policy-report-only:") {
            out.push((Disposition::Report, Delivery::Header, line[line.len() - v.len()..].trim().to_string()));
        } else if let Some(v) = lower.strip_prefix("content-security-policy:") {
            out.push((Disposition::Enforce, Delivery::Header, line[line.len() - v.len()..].trim().to_string()));
        } else {
            out.push((Disposition::Enforce, Delivery::Header, line.to_string()));
        }
    }
    if out.is_empty() {
        return Err(usage_err("no policy on standard input"));
    }
    Ok(out)
}

fn build(o: &Opts, page_url: Url) -> Page {
    let mut page = Page::new(page_url);
    for (disp, delivery, v) in &o.policies {
        page = match (disp, delivery) {
            (_, Delivery::Meta) => page.meta(v),
            (Disposition::Enforce, _) => page.header(v),
            (Disposition::Report, _) => page.report_only(v),
        };
    }
    page
}

fn policies_for(o: &mut Opts) -> Result<Vec<Policy>, Usage> {
    if o.policies.is_empty() {
        o.policies = policies_from_stdin()?;
    }
    let page = build(o, Url::parse("https://example.invalid/").expect("static URL"));
    Ok(page.policies)
}

fn disp(d: Disposition) -> &'static str {
    match d {
        Disposition::Enforce => "enforce",
        Disposition::Report => "report",
    }
}

fn delivery(d: Delivery) -> &'static str {
    match d {
        Delivery::Header => "header",
        Delivery::Meta => "meta",
    }
}

// ---------------------------------------------------------------------------
// check.

enum What {
    Request(Destination),
    Inline(InlineKind),
    Eval(EvalKind),
    Framed,
}

fn what(t: &str) -> Option<What> {
    if t == "framed" {
        return Some(What::Framed);
    }
    if let Some(d) = Destination::parse(t) {
        return Some(What::Request(d));
    }
    if let Some(k) = InlineKind::parse(t) {
        return Some(What::Inline(k));
    }
    Some(What::Eval(match t {
        "eval" => EvalKind::Eval,
        "wasm" => EvalKind::Wasm,
        "trusted-eval" => EvalKind::TrustedScript,
        _ => return None,
    }))
}

fn check(mut o: Opts) -> Result<u8, Usage> {
    let page_text = o.page.clone().ok_or_else(|| usage_err("check needs --page URL"))?;
    let page_url = Url::parse(&page_text).map_err(|e| usage_err(format!("--page '{page_text}': {e}")))?;
    if o.policies.is_empty() {
        return Err(usage_err("check needs at least one policy (-p, -r or -m)"));
    }
    if o.rest.is_empty() {
        return Err(usage_err("check needs a TYPE"));
    }
    let ty = o.rest.remove(0);
    let w = what(&ty).ok_or_else(|| usage_err(format!("unknown TYPE '{ty}'")))?;
    let page = build(&o, page_url.clone());
    let resolve = |t: &str| Url::join(&page_url, t).map_err(|e| usage_err(format!("TARGET '{t}': {e}")));
    let mut results: Vec<(String, Verdict)> = Vec::new();
    match w {
        What::Request(d) => {
            if o.rest.is_empty() {
                return Err(usage_err(format!("'{ty}' needs a TARGET URL")));
            }
            for t in &o.rest {
                let url = resolve(t)?;
                let req = Request {
                    destination: d,
                    url: &url,
                    nonce: &o.nonce,
                    integrity: &o.integrity,
                    parser_inserted: !o.dynamic,
                    redirected: o.redirected,
                };
                results.push((url.to_string(), page.check_request(&req)));
            }
        }
        What::Inline(k) => {
            if o.rest.is_empty() {
                return Err(usage_err(format!("'{ty}' needs the code as TARGET")));
            }
            for t in &o.rest {
                let inline = Inline { kind: k, content: t, nonce: &o.nonce, parser_inserted: !o.dynamic };
                results.push((t.clone(), page.check_inline(&inline)));
            }
        }
        What::Eval(k) => {
            if !o.rest.is_empty() {
                return Err(usage_err(format!("'{ty}' takes no TARGET")));
            }
            results.push((String::new(), page.check_eval(k)));
        }
        What::Framed => {
            if o.rest.is_empty() {
                return Err(usage_err("'framed' needs the parent's URL as TARGET"));
            }
            let ancestors = o.rest.iter().map(|t| resolve(t)).collect::<Result<Vec<_>, _>>()?;
            let shown = ancestors.iter().map(|u| u.to_string()).collect::<Vec<_>>().join(" ");
            results.push((shown, page.check_frame_ancestors(&ancestors)));
        }
    }
    let out = std::io::stdout();
    let mut out = out.lock();
    let mut blocked = false;
    for (target, v) in &results {
        blocked |= !v.allowed;
        if o.json {
            let _ = writeln!(out, "{}", verdict_json(&page, &ty, target, v));
        } else {
            let _ = write_verdict(&mut out, &page, &ty, target, v);
        }
    }
    Ok(u8::from(blocked))
}

fn write_verdict(out: &mut impl Write, page: &Page, ty: &str, target: &str, v: &Verdict) -> std::io::Result<()> {
    let head = if v.allowed { "allowed" } else { "BLOCKED" };
    if target.is_empty() {
        writeln!(out, "{head}: {ty}")?;
    } else {
        writeln!(out, "{head}: {ty} {target}")?;
    }
    if let Some(u) = &v.upgraded_url {
        writeln!(out, "  upgraded to {u} (upgrade-insecure-requests)")?;
    }
    for pv in &v.policies {
        let p = &page.policies[pv.policy];
        let verdict = match (pv.is_violation(), pv.disposition) {
            (false, _) => "allows",
            (true, Disposition::Enforce) => "blocks",
            (true, Disposition::Report) => "reports",
        };
        let dir = match pv.directive {
            Some(d) if d != pv.effective => format!("{} (for {})", d.as_str(), pv.effective.as_str()),
            Some(d) => d.as_str().to_string(),
            None => format!("no directive for {}", pv.effective.as_str()),
        };
        writeln!(
            out,
            "  policy {} ({} {}) {verdict}: {dir}: {}",
            pv.policy + 1,
            delivery(p.delivery),
            disp(p.disposition),
            pv.reason
        )?;
    }
    Ok(())
}

fn verdict_json(page: &Page, ty: &str, target: &str, v: &Verdict) -> String {
    let mut s = String::new();
    s.push_str(&format!("{{\"type\":{},\"target\":{},\"allowed\":{}", js(ty), js(target), v.allowed));
    match &v.upgraded_url {
        Some(u) => s.push_str(&format!(",\"upgraded\":{}", js(&u.to_string()))),
        None => s.push_str(",\"upgraded\":null"),
    }
    s.push_str(",\"policies\":[");
    for (i, pv) in v.policies.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let p = &page.policies[pv.policy];
        let detail = match &pv.reason {
            cspguard::Reason::Source(x)
            | cspguard::Reason::Hash(x)
            | cspguard::Reason::StrictDynamicIgnoresHosts(x) => js(x),
            _ => "null".to_string(),
        };
        s.push_str(&format!(
            "{{\"policy\":{},\"text\":{},\"disposition\":\"{}\",\"delivery\":\"{}\",\"effective\":\"{}\",\"directive\":{},\"violation\":{},\"reason\":\"{}\",\"detail\":{},\"message\":{}}}",
            pv.policy,
            js(&p.text),
            disp(p.disposition),
            delivery(p.delivery),
            pv.effective.as_str(),
            pv.directive.map(|d| format!("\"{}\"", d.as_str())).unwrap_or_else(|| "null".into()),
            pv.is_violation(),
            pv.reason.code(),
            detail,
            js(&pv.reason.to_string())
        ));
    }
    s.push_str("]}");
    s
}

// ---------------------------------------------------------------------------
// parse.

fn token_kind(k: TokenKind) -> String {
    match k {
        TokenKind::None => "none".into(),
        TokenKind::SelfKeyword => "self".into(),
        TokenKind::Star => "star".into(),
        TokenKind::Source => "source".into(),
        TokenKind::Keyword(kw) => format!("keyword {}", kw.as_str()),
        TokenKind::Nonce => "nonce".into(),
        TokenKind::Hash => "hash".into(),
        TokenKind::ExperimentalHash => "ignored (experimental hash)".into(),
        TokenKind::NotHere => "ignored (not for this directive)".into(),
        TokenKind::Invalid => "ignored (invalid)".into(),
    }
}

fn parse(mut o: Opts) -> Result<u8, Usage> {
    if !o.rest.is_empty() {
        return Err(usage_err(format!("unexpected argument '{}'", o.rest[0])));
    }
    let policies = policies_for(&mut o)?;
    let out = std::io::stdout();
    let mut out = out.lock();
    if o.json {
        let mut s = String::from("{\"policies\":[");
        for (i, p) in policies.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"text\":{},\"disposition\":\"{}\",\"delivery\":\"{}\",\"directives\":[",
                js(&p.text),
                disp(p.disposition),
                delivery(p.delivery)
            ));
            for (j, d) in p.directives.iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                s.push_str(&format!("{{\"name\":\"{}\",\"value\":{}", d.name.as_str(), js(&d.raw_value)));
                match &d.value {
                    Value::Sources(l) => {
                        s.push_str(",\"sources\":[");
                        for (k, t) in l.tokens.iter().enumerate() {
                            if k > 0 {
                                s.push(',');
                            }
                            s.push_str(&format!("{{\"text\":{},\"kind\":{}}}", js(&t.text), js(&token_kind(t.kind))));
                        }
                        s.push(']');
                    }
                    Value::Tokens(t) => {
                        s.push_str(",\"tokens\":[");
                        s.push_str(&t.iter().map(|x| js(x)).collect::<Vec<_>>().join(","));
                        s.push(']');
                    }
                }
                s.push('}');
            }
            s.push_str("],\"diagnostics\":[");
            for (j, d) in p.diagnostics.iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                s.push_str(&format!(
                    "{{\"code\":\"{}\",\"directive\":{},\"text\":{},\"message\":{}}}",
                    d.kind.code(),
                    d.directive.as_deref().map(js).unwrap_or_else(|| "null".into()),
                    js(&d.text),
                    js(&d.to_string())
                ));
            }
            s.push_str("]}");
        }
        s.push_str("]}");
        let _ = writeln!(out, "{s}");
        return Ok(0);
    }
    for (i, p) in policies.iter().enumerate() {
        let _ = writeln!(out, "policy {} ({} {}): {}", i + 1, delivery(p.delivery), disp(p.disposition), p.text);
        for d in &p.directives {
            let _ = writeln!(out, "  {}", d.name.as_str());
            match &d.value {
                Value::Sources(l) if l.tokens.is_empty() => {
                    let _ = writeln!(out, "    (empty: allows nothing)");
                }
                Value::Sources(l) => {
                    for t in &l.tokens {
                        let _ = writeln!(out, "    {:<32} {}", t.text, token_kind(t.kind));
                    }
                }
                Value::Tokens(t) => {
                    for x in t {
                        let _ = writeln!(out, "    {x}");
                    }
                }
            }
        }
        for d in &p.diagnostics {
            let _ = writeln!(out, "  note: {d}");
        }
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// lint.

fn run_lint(mut o: Opts) -> Result<u8, Usage> {
    if !o.rest.is_empty() {
        return Err(usage_err(format!("unexpected argument '{}'", o.rest[0])));
    }
    let policies = policies_for(&mut o)?;
    let findings = lint(&policies);
    let out = std::io::stdout();
    let mut out = out.lock();
    if o.json {
        let items: Vec<String> = findings
            .iter()
            .map(|f| {
                format!(
                    "{{\"severity\":\"{}\",\"code\":\"{}\",\"policy\":{},\"directive\":{},\"message\":{}}}",
                    if f.severity == Severity::Warning { "warning" } else { "info" },
                    f.code,
                    f.policy,
                    f.directive.as_deref().map(js).unwrap_or_else(|| "null".into()),
                    js(&f.message)
                )
            })
            .collect();
        let _ = writeln!(out, "{{\"findings\":[{}]}}", items.join(","));
    } else {
        for f in &findings {
            let _ = writeln!(out, "policy {}: {f}", f.policy + 1);
        }
        if findings.is_empty() {
            let _ = writeln!(out, "no findings");
        }
    }
    Ok(u8::from(findings.iter().any(|f| f.severity == Severity::Warning)))
}

// ---------------------------------------------------------------------------
// hash.

fn hash(o: Opts) -> Result<u8, Usage> {
    let alg = match o.alg.as_deref().unwrap_or("sha256") {
        "sha256" | "sha-256" => Algorithm::Sha256,
        "sha384" | "sha-384" => Algorithm::Sha384,
        "sha512" | "sha-512" => Algorithm::Sha512,
        other => return Err(usage_err(format!("unknown --alg '{other}' (sha256, sha384, sha512)"))),
    };
    let texts: Vec<String> = if o.rest.is_empty() {
        let mut stdin = std::io::stdin();
        if stdin.is_terminal() {
            return Err(usage_err("no TEXT given (pass it as an argument or on standard input)"));
        }
        let mut s = String::new();
        stdin.read_to_string(&mut s).map_err(|e| usage_err(format!("standard input: {e}")))?;
        vec![s]
    } else {
        o.rest.clone()
    };
    let out = std::io::stdout();
    let mut out = out.lock();
    for t in &texts {
        let e = source_expression(alg, t).expect("sha2 digest");
        if o.json {
            let _ = writeln!(out, "{{\"text\":{},\"source\":{}}}", js(t), js(&e));
        } else {
            let _ = writeln!(out, "{e}");
        }
    }
    Ok(0)
}

/// A JSON string literal.
fn js(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
