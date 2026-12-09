//! cspguard: Content Security Policy decisions as Chromium makes them.
//!
//!     cspguard check --page URL [POLICIES] [OPTIONS] TYPE [TARGET...]
//!     cspguard parse [POLICIES]
//!     cspguard lint  [POLICIES]
//!     cspguard hash  [--alg ALG] [TEXT...]
//!
//! Exit status: 0 allowed / nothing found, 1 blocked / lint warnings,
//! 2 usage errors.
use std::io::Write;
use std::process::ExitCode;

#[rustfmt::skip] // shared copy of scripts/cli_std.rs (scripts/cli-sync.sh)
#[path = "../cli_std.rs"]
mod cli;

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
      the policies as the browser reads them: directives, sources, and what
      the browser drops
  cspguard lint [--fail-on LEVEL] [POLICIES]
      what is ignored, can never match, or does not do what it seems to;
      LEVEL low, medium (default), high or never
  cspguard hash [--alg sha256|sha384|sha512] [TEXT...]
      the hash source expression for inline TEXT (all of standard input if
      no TEXT)

POLICIES (repeatable; parse and lint read one header per line of standard
input when none is given, 'Content-Security-Policy[-Report-Only]:' prefixes
allowed):
  -p, --policy VALUE        a Content-Security-Policy header value
  -r, --report-only VALUE   a Content-Security-Policy-Report-Only header value
  -m, --meta VALUE          a <meta http-equiv=Content-Security-Policy> content

check OPTIONS:
  --page URL          the document's URL ('self' is its origin)
  --nonce N           the element's nonce attribute
  --integrity META    the script's integrity attribute
  --dynamic           inserted by a script, not by the HTML parser
  --redirected        TARGET was reached through a redirect (paths ignored)
  --document          object: the <object>/<embed> shows a document (HTML,
                      SVG, text), which is checked against object-src as
                      written, then frame-src as a nested frame

TYPE and TARGET:
  script style img font connect media object frame fencedframe worker
  manifest base form                 TARGET is a URL (relative to --page)
                                     connect is XMLHttpRequest, EventSource
                                     or WebSocket; use fetch or beacon for
                                     fetch() and sendBeacon(), which Chromium
                                     checks before and after
                                     upgrade-insecure-requests
  inline-script inline-style script-attr style-attr javascript-url
  speculationrules                   TARGET is the code (a javascript: URL
                                     for javascript-url)
  eval wasm trusted-eval             no TARGET
  framed                             TARGETs are the ancestors' URLs,
                                     parent first

  --json              JSON Lines (CLI.md): one object per TARGET (check), per
                      policy (parse, lint) or per TEXT (hash), with input, ok
                      and findings (rule cspguard/<code>)
  -h, --help          this help
  -V, --version       the version

exit status:
  0  check: every TARGET allowed; parse: nothing dropped; lint: no finding at
     the --fail-on level
  1  check: a TARGET blocked or not a URL; parse: the browser drops something
     (a note is printed); lint: findings at the --fail-on level
  2  usage error
";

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
    document: bool,
    json: bool,
    alg: Option<String>,
    fail_on: Option<String>,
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
            "--document" if cmd == "check" && inline.is_none() => o.document = true,
            "--alg" if cmd == "hash" => o.alg = Some(value(&name)?),
            "--fail-on" if cmd == "lint" => o.fail_on = Some(value(&name)?),
            "--json" if inline.is_none() => o.json = true,
            _ => return Err(usage_err(format!("unknown option '{name}' for '{cmd}'"))),
        }
    }
    Ok(o)
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command (check, parse, lint or hash)");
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
        Err(Usage(msg)) => cli::usage_error(msg),
    }
}

// ---------------------------------------------------------------------------
// Policies.

/// Header lines from standard input: `Name: value` or a bare value.
fn policies_from_stdin() -> Result<Vec<(Disposition, Delivery, String)>, Usage> {
    let text = cli::read_stdin_text(USAGE);
    let mut out = Vec::new();
    for line in text.lines() {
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
        return Err(usage_err("no policy given (use -p, -r, -m, or pipe header lines in)"));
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

/// One target of `check`: the input as given, then what was checked (the
/// resolved target and its verdict) or why it could not be.
type Checked = (String, Result<(String, Verdict), String>);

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
    let mut results: Vec<Checked> = Vec::new();
    match w {
        What::Request(d) => {
            if o.rest.is_empty() {
                return Err(usage_err(format!("'{ty}' needs a TARGET URL")));
            }
            if o.document && d != Destination::Object {
                return Err(usage_err("--document is for object (or embed)"));
            }
            let fetch = matches!(ty.as_str(), "fetch" | "beacon");
            for t in &o.rest {
                let r = match Url::join(&page_url, t) {
                    Err(e) => Err(format!("not a URL: {e}")),
                    Ok(url) => {
                        let req = Request {
                            destination: d,
                            url: &url,
                            nonce: &o.nonce,
                            integrity: &o.integrity,
                            parser_inserted: !o.dynamic,
                            redirected: o.redirected,
                        };
                        let v = if fetch {
                            page.check_fetch(&req)
                        } else if o.document {
                            page.check_object_document(&req)
                        } else {
                            page.check_request(&req)
                        };
                        Ok((url.to_string(), v))
                    }
                };
                results.push((t.clone(), r));
            }
        }
        What::Inline(k) => {
            if o.rest.is_empty() {
                return Err(usage_err(format!("'{ty}' needs the code as TARGET")));
            }
            for t in &o.rest {
                let inline = Inline { kind: k, content: t, nonce: &o.nonce, parser_inserted: !o.dynamic };
                results.push((t.clone(), Ok((t.clone(), page.check_inline(&inline)))));
            }
        }
        What::Eval(k) => {
            if !o.rest.is_empty() {
                return Err(usage_err(format!("'{ty}' takes no TARGET")));
            }
            results.push((ty.clone(), Ok((String::new(), page.check_eval(k)))));
        }
        What::Framed => {
            if o.rest.is_empty() {
                return Err(usage_err("'framed' needs the parent's URL as TARGET"));
            }
            let input = o.rest.join(" ");
            let r = match o.rest.iter().map(|t| Url::join(&page_url, t)).collect::<Result<Vec<_>, _>>() {
                Err(e) => Err(format!("not a URL: {e}")),
                Ok(ancestors) => {
                    let shown = ancestors.iter().map(|u| u.to_string()).collect::<Vec<_>>().join(" ");
                    Ok((shown, page.check_frame_ancestors(&ancestors)))
                }
            };
            results.push((input, r));
        }
    }
    let out = std::io::stdout();
    let mut out = out.lock();
    let mut failed = false;
    for (input, r) in &results {
        match r {
            Err(e) => {
                failed = true;
                if o.json {
                    let report = format!("{{\"type\":{},\"error\":{}}}", cli::json_str(&ty), cli::json_str(e));
                    let _ = writeln!(out, "{}", cli::json_line(input, false, &[], &report));
                } else {
                    let _ = writeln!(out, "INVALID: {ty} {input}: {e}");
                }
            }
            Ok((target, v)) => {
                failed |= !v.allowed;
                if o.json {
                    let _ = writeln!(out, "{}", verdict_json(&page, &ty, input, target, v));
                } else {
                    let _ = write_verdict(&mut out, &page, &ty, target, v);
                }
            }
        }
    }
    Ok(u8::from(failed))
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
        writeln!(
            out,
            "  policy {} ({} {}) {verdict}{}: {}: {}",
            pv.policy + 1,
            delivery(p.delivery),
            disp(p.disposition),
            which_url(v, pv),
            directive_text(pv),
            pv.reason
        )?;
    }
    Ok(())
}

/// Which URL a decision is about, when upgrade-insecure-requests made two.
fn which_url(v: &Verdict, pv: &cspguard::PolicyVerdict) -> &'static str {
    match (&v.upgraded_url, pv.upgraded) {
        (None, _) => "",
        (Some(_), true) => " the upgraded URL",
        (Some(_), false) => " the URL as written",
    }
}

fn directive_text(pv: &cspguard::PolicyVerdict) -> String {
    match pv.directive {
        Some(d) if d != pv.effective => format!("{} (for {})", d.as_str(), pv.effective.as_str()),
        Some(d) => d.as_str().to_string(),
        None => format!("no directive for {}", pv.effective.as_str()),
    }
}

fn verdict_json(page: &Page, ty: &str, input: &str, target: &str, v: &Verdict) -> String {
    let mut findings = Vec::new();
    for pv in v.violations() {
        let p = &page.policies[pv.policy];
        let (sev, verb) = match pv.disposition {
            Disposition::Enforce => ("high", "blocks"),
            Disposition::Report => ("low", "reports"),
        };
        let msg = format!(
            "policy {} ({} {}) {verb}{}: {}: {}",
            pv.policy + 1,
            delivery(p.delivery),
            disp(p.disposition),
            which_url(v, pv),
            directive_text(pv),
            pv.reason
        );
        findings.push(cli::finding_with(
            &format!("cspguard/{}", pv.reason.code()),
            sev,
            &msg,
            &format!("\"policy\":{}", pv.policy + 1),
        ));
    }
    let mut s = String::new();
    s.push_str(&format!(
        "{{\"type\":{},\"target\":{},\"allowed\":{}",
        cli::json_str(ty),
        cli::json_str(target),
        v.allowed
    ));
    match &v.upgraded_url {
        Some(u) => s.push_str(&format!(",\"upgraded\":{}", cli::json_str(&u.to_string()))),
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
            | cspguard::Reason::StrictDynamicIgnoresHosts(x) => cli::json_str(x),
            _ => "null".to_string(),
        };
        s.push_str(&format!(
            "{{\"policy\":{},\"text\":{},\"disposition\":\"{}\",\"delivery\":\"{}\",\"effective\":\"{}\",\"directive\":{},\"upgraded\":{},\"violation\":{},\"reason\":\"{}\",\"detail\":{},\"message\":{}}}",
            pv.policy + 1,
            cli::json_str(&p.text),
            disp(p.disposition),
            delivery(p.delivery),
            pv.effective.as_str(),
            pv.directive.map(|d| format!("\"{}\"", d.as_str())).unwrap_or_else(|| "null".into()),
            pv.upgraded,
            pv.is_violation(),
            pv.reason.code(),
            detail,
            cli::json_str(&pv.reason.to_string())
        ));
    }
    s.push_str("]}");
    cli::json_line(input, v.allowed, &findings, &s)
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

fn policy_json(p: &Policy) -> String {
    let mut s = format!(
        "{{\"disposition\":\"{}\",\"delivery\":\"{}\",\"directives\":[",
        disp(p.disposition),
        delivery(p.delivery)
    );
    for (j, d) in p.directives.iter().enumerate() {
        if j > 0 {
            s.push(',');
        }
        s.push_str(&format!("{{\"name\":\"{}\",\"value\":{}", d.name.as_str(), cli::json_str(&d.raw_value)));
        match &d.value {
            Value::Sources(l) => {
                s.push_str(",\"sources\":[");
                for (k, t) in l.tokens.iter().enumerate() {
                    if k > 0 {
                        s.push(',');
                    }
                    s.push_str(&format!(
                        "{{\"text\":{},\"kind\":{}}}",
                        cli::json_str(&t.text),
                        cli::json_str(&token_kind(t.kind))
                    ));
                }
                s.push(']');
            }
            Value::Tokens(t) => {
                s.push_str(",\"tokens\":[");
                s.push_str(&t.iter().map(|x| cli::json_str(x)).collect::<Vec<_>>().join(","));
                s.push(']');
            }
        }
        s.push('}');
    }
    s.push_str("]}");
    s
}

fn parse(mut o: Opts) -> Result<u8, Usage> {
    if !o.rest.is_empty() {
        return Err(usage_err(format!("unexpected argument '{}'", o.rest[0])));
    }
    let policies = policies_for(&mut o)?;
    let out = std::io::stdout();
    let mut out = out.lock();
    let dropped = policies.iter().any(|p| !p.diagnostics.is_empty());
    if o.json {
        for p in &policies {
            let findings: Vec<String> = p
                .diagnostics
                .iter()
                .map(|d| {
                    let extra = match &d.directive {
                        Some(x) => format!("\"directive\":{}", cli::json_str(x)),
                        None => String::new(),
                    };
                    cli::finding_with(&format!("cspguard/{}", d.kind.code()), "medium", &d.to_string(), &extra)
                })
                .collect();
            let _ = writeln!(out, "{}", cli::json_line(&p.text, p.diagnostics.is_empty(), &findings, &policy_json(p)));
        }
        return Ok(u8::from(dropped));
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
    Ok(u8::from(dropped))
}

// ---------------------------------------------------------------------------
// lint.

fn level(s: Severity) -> u8 {
    match s {
        Severity::Info => 1,
        Severity::Warning => 2,
    }
}

fn run_lint(mut o: Opts) -> Result<u8, Usage> {
    if !o.rest.is_empty() {
        return Err(usage_err(format!("unexpected argument '{}'", o.rest[0])));
    }
    // low = info and up, medium = warnings, high = nothing this linter
    // reports (only error-level findings would count), never = report only.
    let fail_at: u8 = match o.fail_on.as_deref().unwrap_or("medium") {
        "low" => 1,
        "medium" => 2,
        "high" | "never" => u8::MAX,
        other => return Err(usage_err(format!("--fail-on '{other}': use low, medium, high or never"))),
    };
    let policies = policies_for(&mut o)?;
    let findings = lint(&policies);
    let failing = |f: &cspguard::lint::Finding| level(f.severity) >= fail_at;
    let out = std::io::stdout();
    let mut out = out.lock();
    if o.json {
        for (i, p) in policies.iter().enumerate() {
            let mine: Vec<_> = findings.iter().filter(|f| f.policy == i).collect();
            let items: Vec<String> = mine
                .iter()
                .map(|f| {
                    let sev = if f.severity == Severity::Warning { "medium" } else { "low" };
                    let extra = match &f.directive {
                        Some(x) => format!("\"code\":\"{}\",\"directive\":{}", f.code, cli::json_str(x)),
                        None => format!("\"code\":\"{}\"", f.code),
                    };
                    cli::finding_with(&format!("cspguard/{}", f.code), sev, &f.message, &extra)
                })
                .collect();
            let ok = !mine.iter().any(|f| failing(f));
            let report =
                format!("{{\"disposition\":\"{}\",\"delivery\":\"{}\"}}", disp(p.disposition), delivery(p.delivery));
            let _ = writeln!(out, "{}", cli::json_line(&p.text, ok, &items, &report));
        }
    } else {
        for f in &findings {
            let _ = writeln!(out, "policy {}: {f}", f.policy + 1);
        }
        if findings.is_empty() {
            let _ = writeln!(out, "no findings");
        }
    }
    Ok(u8::from(findings.iter().any(failing)))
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
    let texts: Vec<String> = if o.rest.is_empty() { vec![cli::read_stdin_text(USAGE)] } else { o.rest.clone() };
    let out = std::io::stdout();
    let mut out = out.lock();
    for t in &texts {
        let e = source_expression(alg, t).expect("sha2 digest");
        if o.json {
            let report = format!("{{\"source\":{}}}", cli::json_str(&e));
            let _ = writeln!(out, "{}", cli::json_line(t, true, &[], &report));
        } else {
            let _ = writeln!(out, "{e}");
        }
    }
    Ok(0)
}
