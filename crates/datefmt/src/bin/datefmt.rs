//! `datefmt`: date format patterns as fifteen libraries read them.

#[rustfmt::skip] // shared copy of scripts/cli_std.rs (scripts/cli-sync.sh)
#[path = "../cli_std.rs"]
mod cli;

use cli::{EXIT_FAIL, EXIT_OK, json_str};
use datefmt::{Dialect, Family, Instant, Locale, Severity, Token, TokenKind, Zone, lint_in, render, tokens_in, translate};
use std::process::exit;

const USAGE: &str = "\
datefmt: date format patterns as fifteen libraries read them

usage:
  datefmt tokens -d DIALECT [-l LOCALE] [--json] [PATTERN...]
  datefmt render -d DIALECT [-t INSTANT]... [-z ZONE] [-l LOCALE] [--json] [PATTERN...]
  datefmt translate --from DIALECT --to DIALECT [-l LOCALE] [--json] [PATTERN...]
  datefmt lint -d DIALECT [-l LOCALE] [--fail-on LEVEL] [--json] [PATTERN...]
  datefmt compare [-f FAMILY] [-t INSTANT]... [-z ZONE] [-l LOCALE] [--json] [PATTERN...]
  datefmt dialects

commands:
  tokens     split a pattern into tokens and explain each (alias: explain)
  render     format instants exactly as the library does
  translate  rewrite a pattern for another dialect; tokens without an
             equivalent are copied as quoted literals and reported, and the
             result is rendered in both dialects at 112 sample instants
  lint       report traps: week-based year (YYYY, %G, o, IYYY), day of year
             (DD, DDD), minutes as month (mm, %M in MySQL), 12-hour clock
             without AM/PM (HH in PostgreSQL), moment dd, Go layouts without
             reference fields, PHP letters in words, 'Z' literal, and more
  compare    render with every dialect of the pattern's family side by side
  dialects   list the dialects and the library versions they were recorded from

Patterns come from the operands, or one per line from standard input.

dialects (-d, --from, --to), by family:
  ldml      java (DateTimeFormatter), java-sdf (SimpleDateFormat),
            icu (ICU/TR35, Swift, Android), date-fns
  strftime  c (glibc), python, ruby, php (strftime)
  moment    moment, dayjs
  go        go (time.Time.Format layouts)
  php-date  php-date (date(), DateTime::format)
  postgres  postgres (to_char)
  mysql     mysql (DATE_FORMAT)
  dotnet    dotnet (DateTimeOffset.ToString)

options:
  -d, --dialect DIALECT  dialect of the pattern
  -l, --locale LOCALE    en (default), en-US or en-GB
  -t, --at INSTANT       RFC 3339 (2025-12-29T13:05:09.123Z), @SECONDS or
                         now; repeatable. Default: four trap instants
                         (2025-12-29T13:05:09.123456789Z in week 1 of 2026,
                         2027-01-01T00:00:00Z in ISO week 2026-W53,
                         2024-02-29T12:00:00Z, 2025-07-04T09:08:07.5Z)
  -z, --zone ZONE        IANA zone (system tz database, else built-in),
                         UTC or a fixed offset like +09:00. Default UTC
  -f, --family FAMILY    compare: ldml, strftime, moment, go, php-date,
                         postgres, mysql or dotnet (default: strftime when
                         the pattern contains %, else ldml)
  --fail-on LEVEL        lint: exit 1 at findings of LEVEL or worse:
                         low, medium (default), high, never
  --json                 one JSON object per pattern (JSON Lines)
  -h, --help             print this help
  -V, --version          print the version

exit status:
  0  every pattern is accepted (tokens, render), translates exactly
     (translate), has no finding at the --fail-on level (lint), or prints
     the same in every dialect (compare)
  1  otherwise
  2  usage error

examples:
  datefmt render -d java YYYY-MM-dd          # 2026-12-29 on 2025-12-29
  datefmt translate --from python --to java '%Y-%m-%dT%H:%M:%S%z'
  datefmt translate --from java --to go 'yyyy-MM-dd HH:mm:ss.SSS'
  datefmt lint -d java-sdf 'yyyy-MM-dd HH:mm:ss.SSSSSS'
  datefmt lint -d postgres 'YYYY-MM-DD HH:MI:SS'
  datefmt compare 'YYYY-ww'
  datefmt compare -f moment 'Do MMMM YYYY'
";

/// Parsed command line of one subcommand.
#[derive(Default)]
struct Opts {
    dialect: Option<Dialect>,
    from: Option<Dialect>,
    to: Option<Dialect>,
    locale: Option<Locale>,
    at: Vec<Instant>,
    zone: Option<Zone>,
    family: Option<Family>,
    fail_on: Option<Option<Severity>>,
    json: bool,
    patterns: Vec<String>,
}

fn dialect(v: &str) -> Dialect {
    Dialect::parse(v).unwrap_or_else(|| cli::usage_error(format_args!("unknown dialect '{v}' (see 'datefmt dialects')")))
}

fn instant(v: &str) -> Instant {
    if v == "now" {
        let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        return Instant::new(d.as_secs() as i64, d.subsec_nanos());
    }
    if let Some(n) = v.strip_prefix('@') {
        let (s, f) = n.split_once('.').unwrap_or((n, ""));
        let ok = !s.is_empty() && f.len() <= 9 && f.bytes().all(|b| b.is_ascii_digit());
        if let (true, Ok(secs)) = (ok, s.parse::<i64>()) {
            let mut nanos: u32 = 0;
            for (i, b) in f.bytes().enumerate() {
                nanos += (b - b'0') as u32 * 10u32.pow(8 - i as u32);
            }
            return Instant::new(secs, nanos);
        }
    }
    Instant::parse_rfc3339(v).unwrap_or_else(|| cli::usage_error(format_args!("bad instant '{v}' (want RFC 3339 like 2025-12-29T13:05:09Z, @SECONDS or now)")))
}

fn parse(args: Vec<String>, allowed: &[&str]) -> Opts {
    let mut o = Opts::default();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        if a == "--" {
            o.patterns.extend(it.by_ref());
            break;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        let long = match name.as_str() {
            "-d" | "--dialect" => "--dialect",
            "-l" | "--locale" => "--locale",
            "-t" | "--at" => "--at",
            "-z" | "--zone" => "--zone",
            "-f" | "--family" => "--family",
            "--from" | "--to" | "--fail-on" | "--json" => name.as_str(),
            _ if a.len() > 1 && a.starts_with('-') => cli::usage_error(format_args!("unknown option '{a}'")),
            _ => {
                o.patterns.push(a);
                continue;
            }
        };
        if !allowed.contains(&long) {
            cli::usage_error(format_args!("option '{name}' does not apply here"));
        }
        if long == "--json" {
            if inline.is_some() {
                cli::usage_error("--json takes no value");
            }
            o.json = true;
            continue;
        }
        let v = match inline.or_else(|| it.next()) {
            Some(v) => v,
            None => cli::usage_error(format_args!("option '{name}' needs a value")),
        };
        match long {
            "--dialect" => o.dialect = Some(dialect(&v)),
            "--from" => o.from = Some(dialect(&v)),
            "--to" => o.to = Some(dialect(&v)),
            "--locale" => o.locale = Some(Locale::parse(&v).unwrap_or_else(|| cli::usage_error(format_args!("unknown locale '{v}' (en, en-US or en-GB)")))),
            "--at" => o.at.push(instant(&v)),
            "--zone" => o.zone = Some(Zone::load(&v).unwrap_or_else(|e| cli::usage_error(format_args!("zone '{v}': {e}")))),
            "--family" => {
                o.family = Some(Family::parse(&v).unwrap_or_else(|| {
                    cli::usage_error(format_args!("unknown family '{v}' (ldml, strftime, moment, go, php-date, postgres, mysql or dotnet)"))
                }))
            }
            "--fail-on" => {
                o.fail_on = Some(match v.as_str() {
                    "never" => None,
                    _ => Some(Severity::parse(&v).unwrap_or_else(|| cli::usage_error(format_args!("unknown level '{v}' (low, medium, high, never)")))),
                })
            }
            _ => unreachable!(),
        }
    }
    o
}

/// Instants the commands use without `-t`: week-year edges both ways, a
/// leap day at noon, single-digit fields with half a second.
fn default_instants() -> Vec<Instant> {
    vec![
        Instant::new(1767013509, 123456789), // 2025-12-29T13:05:09.123456789Z
        Instant::new(1798761600, 0),         // 2027-01-01T00:00:00Z
        Instant::new(1709208000, 0),         // 2024-02-29T12:00:00Z
        Instant::new(1751620087, 500000000), // 2025-07-04T09:08:07.5Z
    ]
}

fn meaning(t: &Token) -> (&'static str, String) {
    match &t.kind {
        TokenKind::Literal(s) => ("literal", format!("literal {s:?}")),
        TokenKind::Field(s) => ("field", s.describe()),
        TokenKind::Composite(parts) => {
            // Adjacent literals merged and quoted: `month name + " " + day`.
            let mut list: Vec<String> = Vec::new();
            let mut lit = String::new();
            for p in parts {
                match p {
                    datefmt::Spec::Literal(s) => lit.push_str(s),
                    p => {
                        if !lit.is_empty() {
                            list.push(format!("{:?}", std::mem::take(&mut lit)));
                        }
                        list.push(p.describe());
                    }
                }
            }
            if !lit.is_empty() {
                list.push(format!("{lit:?}"));
            }
            ("composite", list.join(" + "))
        }
        TokenKind::Quirk { text, note } => ("quirk", format!("prints {text:?}: {note}")),
        TokenKind::PadNext(n) => ("pad", format!("pads the next field with spaces to {n} characters")),
        TokenKind::Optional => ("optional", String::from("optional section bracket (always printed when formatting)")),
    }
}

fn json_line(fields: &[(&str, String)]) -> String {
    let mut s = String::from("{");
    for (i, (k, v)) in fields.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&json_str(k));
        s.push(':');
        s.push_str(v);
    }
    s.push('}');
    s
}

fn json_array(items: impl IntoIterator<Item = String>) -> String {
    let v: Vec<String> = items.into_iter().collect();
    format!("[{}]", v.join(","))
}

fn bool_json(b: bool) -> String {
    String::from(if b { "true" } else { "false" })
}

fn need<T>(v: Option<T>, what: &str) -> T {
    v.unwrap_or_else(|| cli::usage_error(format_args!("missing {what}")))
}

fn cmd_tokens(o: Opts) -> bool {
    let d = need(o.dialect, "-d DIALECT");
    let locale = o.locale.unwrap_or(Locale::En);
    let mut all = true;
    for p in &o.patterns {
        match tokens_in(d, p, locale) {
            Ok(toks) => {
                if o.json {
                    let items = toks.iter().map(|t| {
                        let (kind, m) = meaning(t);
                        json_line(&[
                            ("start", t.start.to_string()),
                            ("end", t.end.to_string()),
                            ("text", json_str(&t.text)),
                            ("kind", json_str(kind)),
                            ("meaning", json_str(&m)),
                        ])
                    });
                    println!(
                        "{}",
                        json_line(&[("input", json_str(p)), ("ok", bool_json(true)), ("dialect", json_str(d.name())), ("tokens", json_array(items))])
                    );
                } else {
                    if o.patterns.len() > 1 {
                        println!("{p}");
                    }
                    let w = toks.iter().map(|t| t.text.chars().count()).max().unwrap_or(0).max(4);
                    for t in &toks {
                        let (_, m) = meaning(t);
                        println!("  {:>3}  {:<w$}  {m}", t.start, t.text);
                    }
                }
            }
            Err(e) => {
                all = false;
                if o.json {
                    println!(
                        "{}",
                        json_line(&[("input", json_str(p)), ("ok", bool_json(false)), ("dialect", json_str(d.name())), ("error", json_str(&e.to_string()))])
                    );
                } else {
                    println!("{p}: {e}");
                }
            }
        }
    }
    all
}

fn cmd_render(o: Opts) -> bool {
    let d = need(o.dialect, "-d DIALECT");
    let locale = o.locale.unwrap_or(Locale::En);
    let zone = o.zone.unwrap_or_else(Zone::utc);
    let explicit = !o.at.is_empty();
    let at = if explicit { o.at } else { default_instants() };
    let mut all = true;
    for p in &o.patterns {
        let outs: Vec<(Instant, Result<String, String>)> = at.iter().map(|t| (*t, render(d, p, *t, &zone, locale).map_err(|e| e.to_string()))).collect();
        let ok = outs.iter().all(|(_, r)| r.is_ok());
        all &= ok;
        if o.json {
            let items = outs.iter().map(|(t, r)| match r {
                Ok(s) => json_line(&[("at", json_str(&t.to_rfc3339())), ("output", json_str(s))]),
                Err(e) => json_line(&[("at", json_str(&t.to_rfc3339())), ("error", json_str(e))]),
            });
            let mut f = vec![
                ("input", json_str(p)),
                ("ok", bool_json(ok)),
                ("dialect", json_str(d.name())),
                ("zone", json_str(zone.id())),
                ("locale", json_str(locale.tag())),
            ];
            if let Some((_, Err(e))) = outs.iter().find(|(_, r)| r.is_err()) {
                f.push(("error", json_str(e)));
            }
            f.push(("renders", json_array(items)));
            println!("{}", json_line(&f));
            continue;
        }
        if outs.len() == 1 && explicit {
            match &outs[0].1 {
                Ok(s) => println!("{s}"),
                Err(e) => println!("{p}: {e}"),
            }
            continue;
        }
        if o.patterns.len() > 1 {
            println!("{p}");
        }
        let w = outs.iter().map(|(t, _)| t.to_rfc3339().len()).max().unwrap_or(0);
        for (t, r) in &outs {
            match r {
                Ok(s) => println!("  {:<w$}  {s}", t.to_rfc3339()),
                Err(e) => println!("  {:<w$}  error: {e}", t.to_rfc3339()),
            }
        }
    }
    all
}

fn cmd_translate(o: Opts) -> bool {
    let from = need(o.from, "--from DIALECT");
    let to = need(o.to, "--to DIALECT");
    let locale = o.locale.unwrap_or(Locale::En);
    let mut all = true;
    for p in &o.patterns {
        match translate(from, to, p, locale) {
            Ok(t) => {
                let ok = t.verified;
                all &= ok;
                let mut findings: Vec<String> = t
                    .untranslatable
                    .iter()
                    .map(|u| cli::finding_json("datefmt/untranslatable", "medium", &format!("{} (byte {}): {}", u.text, u.start, u.reason)))
                    .collect();
                let mismatch = if t.untranslatable.is_empty() && !t.verified { datefmt::check_translation(from, p, to, &t.pattern, locale) } else { None };
                if let Some(m) = &mismatch {
                    findings.push(cli::finding_json("datefmt/unverified", "high", &format!("the translation prints differently at {m}")));
                }
                if o.json {
                    let un = t.untranslatable.iter().map(|u| {
                        json_line(&[("start", u.start.to_string()), ("end", u.end.to_string()), ("text", json_str(&u.text)), ("reason", json_str(&u.reason))])
                    });
                    println!(
                        "{}",
                        json_line(&[
                            ("input", json_str(p)),
                            ("ok", bool_json(ok)),
                            ("from", json_str(from.name())),
                            ("to", json_str(to.name())),
                            ("locale", json_str(locale.tag())),
                            ("output", json_str(&t.pattern)),
                            ("verified", bool_json(t.verified)),
                            ("untranslatable", json_array(un)),
                            ("findings", json_array(findings)),
                        ])
                    );
                } else {
                    println!("{}", t.pattern);
                    for u in &t.untranslatable {
                        eprintln!("datefmt: {p:?}: cannot translate {} (byte {}): {}", u.text, u.start, u.reason);
                    }
                    if let Some(m) = mismatch {
                        eprintln!("datefmt: {p:?}: the translation prints differently at {m}");
                    }
                }
            }
            Err(e) => {
                all = false;
                if o.json {
                    println!(
                        "{}",
                        json_line(&[
                            ("input", json_str(p)),
                            ("ok", bool_json(false)),
                            ("from", json_str(from.name())),
                            ("to", json_str(to.name())),
                            ("error", json_str(&e.to_string()))
                        ])
                    );
                } else {
                    println!("{p}: {e}");
                }
            }
        }
    }
    all
}

fn cmd_lint(o: Opts) -> bool {
    let d = need(o.dialect, "-d DIALECT");
    let locale = o.locale.unwrap_or(Locale::En);
    let fail_on = o.fail_on.unwrap_or(Some(Severity::Medium));
    let mut all = true;
    for p in &o.patterns {
        let found = lint_in(d, p, locale);
        let ok = !found.iter().any(|f| fail_on.is_some_and(|l| f.severity >= l));
        all &= ok;
        if o.json {
            let items = found.iter().map(|f| {
                json_line(&[
                    ("rule", json_str(&format!("datefmt/{}", f.rule))),
                    ("severity", json_str(f.severity.name())),
                    ("message", json_str(&f.message)),
                    ("start", f.start.to_string()),
                    ("end", f.end.to_string()),
                    ("text", json_str(p.get(f.start..f.end).unwrap_or(""))),
                ])
            });
            println!("{}", json_line(&[("input", json_str(p)), ("ok", bool_json(ok)), ("dialect", json_str(d.name())), ("findings", json_array(items))]));
        } else if found.is_empty() {
            println!("{p}: no findings");
        } else {
            for f in &found {
                println!("{p}:{}: {}: {} [datefmt/{}]", p[..f.start].chars().count() + 1, f.severity.name(), f.message, f.rule);
            }
        }
    }
    all
}

fn cmd_compare(o: Opts) -> bool {
    let locale = o.locale.unwrap_or(Locale::En);
    let zone = o.zone.unwrap_or_else(Zone::utc);
    let at = if o.at.is_empty() { default_instants() } else { o.at };
    let mut all = true;
    for p in &o.patterns {
        let fam = o.family.unwrap_or(if p.contains('%') { Family::Strftime } else { Family::Ldml });
        let mut ds: Vec<Dialect> = Vec::new();
        let mut rejected: Vec<(Dialect, String)> = Vec::new();
        for d in fam.dialects() {
            match tokens_in(d, p, locale) {
                Ok(_) => ds.push(d),
                Err(e) => rejected.push((d, e.to_string())),
            }
        }
        let mut same = rejected.is_empty();
        let mut rows = Vec::new();
        for t in &at {
            // Group dialects by output, in dialect order.
            let mut groups: Vec<(String, bool, Vec<Dialect>)> = Vec::new();
            for d in &ds {
                let (text, ok) = match render(*d, p, *t, &zone, locale) {
                    Ok(s) => (s, true),
                    Err(e) => (e.to_string(), false),
                };
                match groups.iter_mut().find(|g| g.0 == text && g.1 == ok) {
                    Some(g) => g.2.push(*d),
                    None => groups.push((text, ok, vec![*d])),
                }
            }
            same &= groups.len() <= 1;
            rows.push((*t, groups));
        }
        all &= same;
        if o.json {
            let items = rows.iter().map(|(t, groups)| {
                let gs = groups.iter().map(|(text, ok, ds)| {
                    json_line(&[("dialects", json_array(ds.iter().map(|d| json_str(d.name())))), (if *ok { "output" } else { "error" }, json_str(text))])
                });
                json_line(&[("at", json_str(&t.to_rfc3339())), ("groups", json_array(gs))])
            });
            let mut f = vec![
                ("input", json_str(p)),
                ("ok", bool_json(same)),
                ("family", json_str(fam.name())),
                ("zone", json_str(zone.id())),
                ("locale", json_str(locale.tag())),
            ];
            let rej = rejected.iter().map(|(d, e)| json_line(&[("dialect", json_str(d.name())), ("error", json_str(e))]));
            f.push(("rejected", json_array(rej)));
            if !same {
                f.push((
                    "findings",
                    json_array([cli::finding_json("datefmt/dialects-differ", "medium", "the dialects print different text for this pattern")]),
                ));
            }
            f.push(("renders", json_array(items)));
            println!("{}", json_line(&f));
            continue;
        }
        println!("{p}");
        for (d, e) in &rejected {
            println!("  {d}: {e}");
        }
        for (t, groups) in rows.iter().filter(|(_, g)| !g.is_empty()) {
            println!("  {}", t.to_rfc3339());
            let w = groups.iter().map(|g| if g.1 { g.0.chars().count() + 2 } else { 0 }).max().unwrap_or(0);
            for (text, ok, ds) in groups {
                let names: Vec<&str> = ds.iter().map(|d| d.name()).collect();
                if *ok {
                    println!("    {:<w$}  {}", format!("{text:?}"), names.join(" "));
                } else {
                    println!("    {}: {text}", names.join(" "));
                }
            }
        }
    }
    all
}

fn main() {
    cli::std_flags(USAGE);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    }
    let cmd = args.remove(0);
    let allowed: &[&str] = match cmd.as_str() {
        "tokens" | "explain" => &["--dialect", "--locale", "--json"],
        "render" => &["--dialect", "--locale", "--at", "--zone", "--json"],
        "translate" => &["--from", "--to", "--locale", "--json"],
        "lint" => &["--dialect", "--locale", "--fail-on", "--json"],
        "compare" => &["--family", "--locale", "--at", "--zone", "--json"],
        "dialects" => &[],
        _ if cmd.starts_with('-') => cli::usage_error(format_args!("unknown option '{cmd}'")),
        _ => cli::usage_error(format_args!("unknown command '{cmd}'")),
    };
    let mut o = parse(args, allowed);
    if cmd == "dialects" {
        if !o.patterns.is_empty() {
            cli::usage_error("dialects takes no operands");
        }
        for d in Dialect::ALL {
            println!("{:<9} {:<9} {}", d.name(), d.family().name(), d.reference());
        }
        exit(EXIT_OK);
    }
    o.patterns = cli::operands_or_lines(std::mem::take(&mut o.patterns), USAGE);
    let ok = match cmd.as_str() {
        "tokens" | "explain" => cmd_tokens(o),
        "render" => cmd_render(o),
        "translate" => cmd_translate(o),
        "lint" => cmd_lint(o),
        _ => cmd_compare(o),
    };
    exit(if ok { EXIT_OK } else { EXIT_FAIL });
}
