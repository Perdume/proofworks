//! corsguard command line: what Chromium does with a cross-origin fetch().

#[path = "../cli_std.rs"]
mod cli;

use std::io::{self, Read, Write};
use std::process::ExitCode;

use corsguard::json::{self, Json};
use corsguard::{Body, Credentials, Exchange, Fix, Hop, Outcome, PreflightReason, Scenario, Session, Verdict, requirements};

const HELP: &str = "corsguard - what Chromium does with a cross-origin fetch(), from the headers alone

Usage:
  corsguard --origin ORIGIN --url URL [request options] [response options]
  corsguard --scenario FILE [--session]
  corsguard --requirements --origin ORIGIN --url URL [request options]

Decides, step by step as Chromium 158 runs the Fetch standard, whether the
request needs a preflight, whether the preflight passes, whether JavaScript
gets the response and which response headers it can read. A blocked request
comes with Chromium's console message and the response headers that fix it.

Request (what the page does):
  --origin ORIGIN           the page's origin (https://app.example) or null
  --url URL                 the URL passed to fetch()
  -X, --method METHOD       default GET
  -H, --header 'N: V'       a request header the page sets (repeatable)
  --credentials MODE        omit, same-origin (default) or include
  --body KIND               none, text, urlencoded, formdata, arraybuffer, blob:TYPE
  --read NAME               a response header the page wants to read (repeatable)

Responses (what the server sends; redirect chains need --scenario):
  --preflight-status N      status of the OPTIONS response (default 204)
  -P, --preflight-header 'N: V'
                            a header of the OPTIONS response (repeatable)
  --status N                status of the response (default 200)
  -R, --response-header 'N: V'
                            a header of the response (repeatable)
  --page-space SPACE        the page's address space: public, local, loopback
  --target-space SPACE      the URL's address space (Local Network Access)
  --local-network P         Local Network Access permission: prompt (default),
                            granted, denied

Other:
  --scenario FILE           JSON scenario(s): one object, or one per line; - is
                            standard input (format: crates/corsguard/README.md)
  --session                 scenarios in one file share the preflight cache
  --requirements            print the headers the server must send, no verdict
  --json                    one JSON verdict per scenario, on one line
  -h, --help                this help
  -V, --version             version

Without any response option, corsguard shows the requests the browser sends
and what the server must answer (like --requirements).

Exit status: 0 the response is readable (and every --read header too), or
only requirements were asked, or a scenario stops at a response it does not
give (PENDING); 1 blocked, invalid request, network error, or a --read header
is hidden; 2 usage error.";

fn usage(msg: &str) -> ExitCode {
    eprintln!("{}: {msg}", cli::tool());
    eprintln!("Try '{} --help'.", cli::invocation());
    ExitCode::from(2)
}

fn header(arg: &str) -> Option<(String, String)> {
    let i = arg.find(':')?;
    Some((arg[..i].trim().to_string(), arg[i + 1..].trim_start_matches([' ', '\t']).to_string()))
}

fn status(v: Option<String>) -> Option<u16> {
    v?.parse::<u16>().ok().filter(|s| (100..=999).contains(s))
}

pub fn main() -> ExitCode {
    let mut sc = Scenario { method: "GET".into(), ..Scenario::default() };
    let (mut origin, mut url) = (None, None);
    let (mut pre_status, mut res_status) = (None, None);
    let mut pre_h: Vec<(String, String)> = Vec::new();
    let mut res_h: Vec<(String, String)> = Vec::new();
    let (mut scenario_file, mut session, mut json_out, mut req_only) = (None, false, false, false);
    let mut target_space = None;
    // --help / --version win wherever they appear (CLI.md).
    for a in cli::args().skip(1).take_while(|a| a != "--") {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{}", cli::usage_text(HELP));
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("{} {}", cli::invocation(), cli::VERSION);
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }
    let mut args = cli::args().skip(1);
    while let Some(a) = args.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        let mut val =
            |name: &str| -> Result<String, ExitCode> { inline.clone().or_else(|| args.next()).ok_or_else(|| usage(&format!("option '{name}' needs a value"))) };
        macro_rules! v {
            () => {
                match val(&flag) {
                    Ok(v) => v,
                    Err(e) => return e,
                }
            };
        }
        match flag.as_str() {
            "-h" | "--help" => {
                println!("{}", cli::usage_text(HELP));
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("{} {}", cli::invocation(), cli::VERSION);
                return ExitCode::SUCCESS;
            }
            "--origin" => origin = Some(v!()),
            "--url" => url = Some(v!()),
            "-X" | "--method" => sc.method = v!(),
            "-H" | "--header" => match header(&v!()) {
                Some(h) => sc.headers.push(h),
                None => return usage("--header takes 'Name: value'"),
            },
            "--credentials" => match Credentials::parse(&v!()) {
                Some(c) => sc.credentials = c,
                None => return usage("--credentials takes omit, same-origin or include"),
            },
            "--body" => match Body::parse(&v!()) {
                Some(b) => sc.body = b,
                None => return usage("--body takes none, text, urlencoded, formdata, arraybuffer or blob:TYPE"),
            },
            "--read" => sc.read.push(v!()),
            "--preflight-status" => match status(Some(v!())) {
                Some(s) => pre_status = Some(s),
                None => return usage("--preflight-status takes an HTTP status (100-999)"),
            },
            "-P" | "--preflight-header" => match header(&v!()) {
                Some(h) => pre_h.push(h),
                None => return usage("--preflight-header takes 'Name: value'"),
            },
            "--status" => match status(Some(v!())) {
                Some(s) => res_status = Some(s),
                None => return usage("--status takes an HTTP status (100-999)"),
            },
            "-R" | "--response-header" => match header(&v!()) {
                Some(h) => res_h.push(h),
                None => return usage("--response-header takes 'Name: value'"),
            },
            "--page-space" => match corsguard::AddressSpace::parse(&v!()) {
                Some(s) => sc.page_space = Some(s),
                None => return usage("--page-space takes public, local or loopback"),
            },
            "--target-space" => match corsguard::AddressSpace::parse(&v!()) {
                Some(s) => target_space = Some(s),
                None => return usage("--target-space takes public, local or loopback"),
            },
            "--local-network" => {
                sc.local_network = match v!().as_str() {
                    "prompt" => corsguard::Permission::Prompt,
                    "granted" => corsguard::Permission::Granted,
                    "denied" => corsguard::Permission::Denied,
                    _ => return usage("--local-network takes prompt, granted or denied"),
                }
            }
            "--scenario" => scenario_file = Some(v!()),
            "--session" => session = true,
            "--json" => json_out = true,
            "--requirements" => req_only = true,
            _ if a.starts_with('-') && a != "-" => return usage(&format!("unknown option '{a}'")),
            _ => return usage(&format!("unexpected argument '{a}'")),
        }
    }

    let mut scenarios = Vec::new();
    // The `input` of each --json line: the URL, or FILE#N for scenario N.
    let mut inputs: Vec<String> = Vec::new();
    if let Some(f) = scenario_file {
        let text = if f == "-" {
            let mut t = String::new();
            if let Err(e) = io::stdin().read_to_string(&mut t) {
                return usage(&format!("reading standard input: {e}"));
            }
            t
        } else {
            match std::fs::read_to_string(&f) {
                Ok(t) => t,
                Err(e) => return usage(&format!("{f}: {e}")),
            }
        };
        let docs: Vec<Result<Json, String>> = match json::parse(&text) {
            Ok(Json::Arr(a)) => a.into_iter().map(Ok).collect(),
            Ok(v) => vec![Ok(v)],
            Err(_) => text.lines().filter(|l| !l.trim().is_empty()).map(json::parse).collect(),
        };
        for (i, d) in docs.into_iter().enumerate() {
            match d.and_then(|d| Scenario::from_json(&d)) {
                Ok(s) => {
                    if let Err(e) = corsguard::Origin::parse(&s.origin) {
                        return usage(&format!("scenario {}: origin: {e}", i + 1));
                    }
                    scenarios.push(s);
                    inputs.push(format!("{f}#{}", i + 1));
                }
                Err(e) => return usage(&format!("scenario {}: {e}", i + 1)),
            }
        }
        if scenarios.is_empty() {
            return usage("no scenario in the file");
        }
    } else {
        let (Some(o), Some(u)) = (origin, url) else {
            return usage("give --origin and --url (or --scenario FILE)");
        };
        if let Err(e) = corsguard::Origin::parse(&o) {
            return usage(&format!("--origin '{o}': {e} (an origin like https://app.example, or null)"));
        }
        sc.origin = o;
        sc.url = u;
        let any_pre = pre_status.is_some() || !pre_h.is_empty();
        let any_res = res_status.is_some() || !res_h.is_empty();
        if any_pre || any_res {
            sc.hops.push(Hop {
                preflight: any_pre.then(|| Exchange { status: pre_status.unwrap_or(204), headers: pre_h.clone() }),
                response: any_res.then(|| Exchange { status: res_status.unwrap_or(200), headers: res_h.clone() }),
            });
        } else {
            req_only = true;
        }
        if let Some(t) = target_space {
            sc.spaces.push((sc.url.clone(), t));
        }
        inputs.push(sc.url.clone());
        scenarios.push(sc);
    }

    let out = io::stdout();
    let mut out = out.lock();
    let mut code = 0u8;
    let mut sess = Session::new();
    for (i, s) in scenarios.iter().enumerate() {
        if req_only {
            match requirements(s) {
                Ok((fixes, v)) => {
                    if json_out {
                        let mut j = v.to_json();
                        if let Json::Obj(o) = &mut j {
                            o.retain(|(k, _)| !matches!(k.as_str(), "needs" | "steps" | "preflight_cache"));
                            o[0].1 = json::s("requirements");
                            o.push(("requirements".into(), fixes_json(&fixes)));
                        }
                        let _ = writeln!(out, "{}", report(&inputs[i], true, Vec::new(), j).dump());
                    } else {
                        if i > 0 {
                            let _ = writeln!(out);
                        }
                        print_requirements(&mut out, s, &v, &fixes);
                    }
                }
                Err(e) => {
                    code = 1;
                    if json_out {
                        let f = finding("invalid-request", "high", format!("fetch() throws TypeError: {e}"));
                        let j = json::obj(vec![("verdict", json::s("invalid")), ("reason", json::s(e))]);
                        let _ = writeln!(out, "{}", report(&inputs[i], false, vec![f], j).dump());
                    } else {
                        let _ = writeln!(out, "INVALID  fetch() throws TypeError: {e}");
                    }
                }
            }
            continue;
        }
        let v = if session { sess.fetch(s) } else { corsguard::evaluate(s) };
        let failed = match &v.outcome {
            Outcome::Readable { unreadable, .. } => !unreadable.is_empty(),
            Outcome::Incomplete { .. } => false,
            _ => true,
        };
        if failed {
            code = 1;
        }
        if json_out {
            let _ = writeln!(out, "{}", report(&inputs[i], !failed, findings(&v), v.to_json()).dump());
        } else {
            if i > 0 {
                let _ = writeln!(out);
            }
            print_verdict(&mut out, s, &v);
        }
    }
    ExitCode::from(code)
}

/// One `--json` line in the shape every proofworks tool uses (CLI.md):
/// `input`, `ok`, `findings`, then the verdict's own fields.
fn report(input: &str, ok: bool, findings: Vec<Json>, verdict: Json) -> Json {
    let mut o = vec![("input".to_string(), json::s(input)), ("ok".to_string(), Json::Bool(ok)), ("findings".to_string(), Json::Arr(findings))];
    if let Json::Obj(rest) = verdict {
        o.extend(rest);
    }
    Json::Obj(o)
}

fn finding(rule: &str, severity: &str, message: String) -> Json {
    json::obj(vec![("rule", json::s(format!("corsguard/{rule}"))), ("severity", json::s(severity)), ("message", json::s(message))])
}

/// `PreflightWildcardOriginNotAllowed` -> `preflight-wildcard-origin-not-allowed`.
fn kebab(name: &str) -> String {
    let mut s = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                s.push('-');
            }
            s.push(c.to_ascii_lowercase());
        } else {
            s.push(c);
        }
    }
    s
}

fn findings(v: &Verdict) -> Vec<Json> {
    match &v.outcome {
        Outcome::Blocked(b) => {
            let mut f = finding(&kebab(b.error.name()), "high", b.message.clone());
            if let Json::Obj(o) = &mut f {
                o.push(("hop".into(), Json::Num(b.hop as f64)));
                o.push(("stage".into(), json::s(b.stage)));
                o.push(("fix".into(), fixes_json(&b.fixes)));
            }
            vec![f]
        }
        Outcome::Readable { unreadable, .. } => unreadable
            .iter()
            .map(|h| {
                finding("header-not-exposed", "medium", format!("JavaScript cannot read the response header {h}: list it in Access-Control-Expose-Headers"))
            })
            .collect(),
        Outcome::InvalidRequest(e) => vec![finding("invalid-request", "high", format!("fetch() throws TypeError: {e}"))],
        Outcome::NetworkError(e) => vec![finding("network-error", "high", format!("fetch() fails without a CORS message: {e}"))],
        Outcome::Incomplete { .. } => Vec::new(),
    }
}

fn fixes_json(f: &[Fix]) -> Json {
    Json::Arr(
        f.iter()
            .map(|f| {
                json::obj(vec![
                    ("on", json::s(f.on)),
                    ("header", json::s(f.header.clone())),
                    ("value", json::s(f.value.clone())),
                    ("why", json::s(f.why.clone())),
                ])
            })
            .collect(),
    )
}

fn label(w: &mut impl Write, l: &str, text: &str) {
    let _ = writeln!(w, "  {l:<14} {text}");
}

fn print_request_part(w: &mut impl Write, s: &Scenario, v: &Verdict) {
    let mut desc = format!("{}, credentials {}", v.request.method, s.credentials.name());
    desc.push_str(if v.cross_origin { ", cross-origin" } else { ", same-origin (no CORS)" });
    label(w, "request", &desc);
    if let Some(ct) = &v.request.implied_content_type {
        label(w, "", &format!("Content-Type: {ct} (added by fetch() for the body)"));
    }
    for (n, why) in &v.request.dropped {
        label(w, "dropped", &format!("{n}: {why}"));
    }
    if v.cross_origin {
        if v.preflight_reasons.is_empty() {
            label(w, "preflight", "not needed (safelisted method and headers)");
        } else {
            let r: Vec<String> = v
                .preflight_reasons
                .iter()
                .map(|r| match r {
                    PreflightReason::Method(m) => format!("method {m} (not GET, HEAD or POST)"),
                    PreflightReason::Header(h) => format!("{} ({})", h.name, h.reason.describe()),
                })
                .collect();
            label(w, "preflight", &format!("needed: {}", r.join("; ")));
        }
    }
    for n in &v.network {
        let mut lines = vec![format!("{} {}", n.method, n.url)];
        if let Some(o) = &n.origin {
            lines.push(format!("  Origin: {o}"));
        }
        if let Some(m) = &n.request_method {
            lines.push(format!("  Access-Control-Request-Method: {m}"));
        }
        if let Some(h) = &n.request_headers {
            lines.push(format!("  Access-Control-Request-Headers: {h}"));
        }
        for (i, l) in lines.iter().enumerate() {
            label(w, if i == 0 { "sends" } else { "" }, l);
        }
    }
}

fn print_fixes(w: &mut impl Write, fixes: &[Fix]) {
    let mut last = "";
    for f in fixes {
        if f.on != last {
            let _ = writeln!(
                w,
                "  fix ({})",
                if f.on == "page" {
                    "page"
                } else if f.on == "preflight" {
                    "preflight response"
                } else {
                    "response"
                }
            );
            last = f.on;
        }
        let line = if f.header.starts_with('(') {
            format!("{} {}", f.header, f.value)
        } else if f.value.is_empty() {
            format!("{} (remove)", f.header)
        } else {
            format!("{}: {}", f.header, f.value)
        };
        let _ = writeln!(w, "    {line:<48} {}", f.why);
    }
}

fn print_verdict(w: &mut impl Write, s: &Scenario, v: &Verdict) {
    let head = |k: &str| format!("{k:<9} {} {}  from {}", v.request.method, s.url, v.origin);
    match &v.outcome {
        Outcome::InvalidRequest(e) => {
            let _ = writeln!(w, "INVALID   fetch() throws TypeError before sending anything");
            label(w, "error", e);
            return;
        }
        Outcome::Blocked(b) => {
            let _ = writeln!(w, "{}", head("BLOCKED"));
            label(w, "failed at", &format!("{} (hop {}): {}", b.stage, b.hop, b.error.name()));
            label(w, "chromium says", &b.message);
            if b.disallowed_headers.len() > 1 {
                label(w, "", &format!("(Chromium names one of: {})", b.disallowed_headers.join(", ")));
            }
        }
        Outcome::Readable { hop, status, cors, exposed, hidden, unreadable, .. } => {
            let _ = writeln!(w, "{}", head("READABLE"));
            label(w, "response", &format!("{status} at hop {hop}{}", if *cors { ", CORS" } else { ", same-origin" }));
            label(w, "JS can read", &if exposed.is_empty() { "(no headers)".to_string() } else { exposed.join(", ") });
            if !hidden.is_empty() {
                label(w, "hidden", &hidden.join(", "));
            }
            if !unreadable.is_empty() {
                label(w, "not readable", &format!("{} (asked with --read)", unreadable.join(", ")));
            }
        }
        Outcome::NetworkError(e) => {
            let _ = writeln!(w, "{}", head("FAILED"));
            label(w, "network", &format!("{e} (TypeError: Failed to fetch, no CORS message)"));
        }
        Outcome::Incomplete { hop, needs } => {
            let _ = writeln!(w, "{}", head("PENDING"));
            label(w, "needs", &format!("the {needs} at hop {hop} (give it to see the verdict)"));
        }
    }
    let _ = writeln!(w);
    print_request_part(w, s, v);
    if !v.steps.is_empty() {
        let _ = writeln!(w, "  steps");
        for st in &v.steps {
            let _ = writeln!(w, "    {:<4} {:<40} {}", if st.passed { "ok" } else { "FAIL" }, format!("[{}] {}", st.hop, st.name), st.detail);
        }
    }
    for c in &v.cache {
        label(w, "cache", &format!("preflight result kept {} s (Access-Control-Max-Age, {:?})", c.max_age.seconds, c.max_age.source));
    }
    match &v.outcome {
        Outcome::Blocked(b) => print_fixes(w, &b.fixes),
        Outcome::Readable { fixes, .. } => print_fixes(w, fixes),
        _ => {}
    }
    if !v.notes.is_empty() {
        let _ = writeln!(w, "  notes");
        for n in &v.notes {
            let _ = writeln!(w, "    - {}", n.text);
        }
    }
}

fn print_requirements(w: &mut impl Write, s: &Scenario, v: &Verdict, fixes: &[Fix]) {
    let _ = writeln!(w, "{:<9} {} {}  from {}", "REQUIRES", v.request.method, s.url, v.origin);
    let _ = writeln!(w);
    print_request_part(w, s, v);
    if !v.cross_origin {
        label(w, "server", "nothing: same-origin requests need no CORS headers");
        return;
    }
    print_fixes(w, fixes);
    for n in &v.notes {
        let _ = writeln!(w, "  note           {}", n.text);
    }
}
