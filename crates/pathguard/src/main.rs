//! `pathguard` command line: run the catalog of path-traversal checks on
//! inputs, show what each language's path API does with an input, and
//! search for the shortest inputs that get past a check.
// a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh): not reformatted here
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

use std::io::{BufRead, Write};
use std::process::ExitCode;

use cli::json_str as js;
use pathguard::api;
use pathguard::idiom::{self, Ctx, Idiom, Status, Verdict};
use pathguard::land::Os;
use pathguard::search;

const USAGE: &str = "pathguard: which path-traversal checks an input gets past, and what each language's path API does with it (zero dependencies)

usage:
  pathguard check [options] <input>...   run every check in the catalog on each input
  pathguard api [options] <input>...     what join / normalize / resolve return in Python, Node.js,
                                         Go, Java and Rust, and where the OS opens the result
  pathguard find [options] [<check>...]  shortest inputs that get past each check (bounded search)
  pathguard list [--json]                the checks, with the code each one models
  pathguard -h | --help                  this text
  pathguard -V | --version               version

  An <input> of - reads one input per line from standard input.

options:
  --base DIR          POSIX base directory (default /srv/app)
  --win-base DIR      Windows base directory (default C:\\srv\\app)
  --os posix|windows  only this OS (default: both)
  --depth N           find: longest token sequence (default 6 on POSIX, 5 on Windows)
  --json              one JSON object per line

exit status: 0 nothing escaped, 1 an input escaped a check (check, find), 2 usage or I/O error";

struct Opts {
    base: String,
    win_base: String,
    os: Option<Os>,
    depth: Option<usize>,
    json: bool,
    args: Vec<String>,
}

const CWD: &str = "/cwd";
const WIN_CWD: &str = "C:\\cwd";

fn fail(msg: &str) -> ExitCode {
    eprintln!("pathguard: {msg}");
    eprintln!("Try 'pathguard --help'.");
    ExitCode::from(2)
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        base: "/srv/app".into(),
        win_base: "C:\\srv\\app".into(),
        os: None,
        depth: None,
        json: false,
        args: Vec::new(),
    };
    let mut i = 0;
    let mut rest = false;
    while i < args.len() {
        let a = &args[i];
        let mut val = |name: &str| -> Result<String, String> {
            i += 1;
            args.get(i).cloned().ok_or_else(|| format!("option '{name}' needs a value"))
        };
        if rest || a == "-" || !a.starts_with('-') {
            o.args.push(a.clone());
        } else {
            match a.as_str() {
                "--" => rest = true,
                "--json" => o.json = true,
                "--base" => o.base = val("--base")?,
                "--win-base" => o.win_base = val("--win-base")?,
                "--os" => {
                    o.os = Some(match val("--os")?.as_str() {
                        "posix" => Os::Posix,
                        "windows" => Os::Windows,
                        other => return Err(format!("--os must be posix or windows, not '{other}'")),
                    })
                }
                "--depth" => {
                    let v = val("--depth")?;
                    let d: usize = v.parse().map_err(|_| format!("--depth needs a number, not '{v}'"))?;
                    if d > 8 {
                        return Err("--depth above 8 is too large to search".into());
                    }
                    o.depth = Some(d);
                }
                other => return Err(format!("unknown option '{other}'")),
            }
        }
        i += 1;
    }
    if !o.base.starts_with('/') {
        return Err(format!("--base must be an absolute POSIX path, not '{}'", o.base));
    }
    let wb = o.win_base.as_bytes();
    if !(wb.len() >= 3 && wb[0].is_ascii_alphabetic() && wb[1] == b':' && (wb[2] == b'\\' || wb[2] == b'/')) {
        return Err(format!("--win-base must be a drive path like C:\\srv\\app, not '{}'", o.win_base));
    }
    Ok(o)
}

impl Opts {
    fn ctx(&self, os: Os) -> Ctx<'_> {
        match os {
            Os::Posix => Ctx { base: &self.base, cwd: CWD },
            Os::Windows => Ctx { base: &self.win_base, cwd: WIN_CWD },
        }
    }

    fn wants(&self, os: Os) -> bool {
        self.os.is_none_or(|o| o == os)
    }

    fn inputs(&self) -> Result<Vec<String>, String> {
        let mut v = Vec::new();
        for a in &self.args {
            if a == "-" {
                for line in std::io::stdin().lock().lines() {
                    let line = line.map_err(|e| format!("reading standard input: {e}"))?;
                    v.push(line.strip_suffix('\r').unwrap_or(&line).to_string());
                }
            } else {
                v.push(a.clone());
            }
        }
        if v.is_empty() {
            return Err("no input given".into());
        }
        Ok(v)
    }
}

/// An input as the user would type it in single quotes; control characters
/// and `'` are escaped so the line stays readable.
fn quote(s: &str) -> String {
    let mut o = String::from("'");
    for c in s.chars() {
        match c {
            '\'' => o.push_str("\\'"),
            c if c.is_control() => o.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('\'');
    o
}

fn opt_js(s: Option<String>) -> String {
    s.map_or_else(|| "null".to_string(), |s| js(&s))
}

fn opens(v: &Verdict) -> Option<String> {
    match &v.outcome {
        idiom::Outcome::Opens(p) => Some(p.clone()),
        _ => None,
    }
}

fn label(s: Status) -> &'static str {
    match s {
        Status::Escapes => "ESCAPES",
        Status::Inside => "inside",
        Status::Device => "DEVICE",
        Status::Unopenable => "invalid",
        Status::Blocked => "blocked",
        Status::Error => "error",
    }
}

fn describe(v: &Verdict) -> String {
    match (&v.outcome, &v.landing) {
        (idiom::Outcome::Opens(p), Some(l)) => {
            let shown = l.to_string();
            let mut s = format!("opens {p}");
            if shown != *p {
                s.push_str(&format!("  (lands {shown})"));
            }
            if let Some(k) = v.kind {
                s.push_str(&format!("  [{}]", k.name()));
            }
            s
        }
        (idiom::Outcome::Error(e), _) => format!("throws {e}"),
        _ => String::new(),
    }
}

/// One escape as a `--json` finding (CLI.md): the rule is the kind of escape.
fn finding(check: &str, v: &Verdict, how: &str) -> String {
    let kind = v.kind.map_or("escape", |k| k.name());
    cli::finding_with(&format!("pathguard/{kind}"), "high", how, &format!("\"check\":{}", js(check)))
}

fn selected(o: &Opts) -> Vec<&'static Idiom> {
    idiom::catalog().iter().filter(|i| o.wants(i.os)).collect()
}

fn cmd_check(o: &Opts, out: &mut impl Write) -> Result<bool, String> {
    let mut any = false;
    for input in o.inputs()? {
        let results: Vec<(&Idiom, Verdict)> =
            selected(o).into_iter().map(|i| (i, i.verdict(o.ctx(i.os), &input))).collect();
        let escaped: Vec<&str> =
            results.iter().filter(|(_, v)| v.status == Status::Escapes).map(|(i, _)| i.id).collect();
        any |= !escaped.is_empty();
        if o.json {
            let items: Vec<String> = results
                .iter()
                .map(|(i, v)| {
                    format!(
                        "{{\"check\":{},\"lang\":{},\"os\":{},\"status\":{},\"opens\":{},\"lands\":{},\"kind\":{}}}",
                        js(i.id),
                        js(i.lang),
                        js(i.os.name()),
                        js(v.status.name()),
                        opt_js(opens(v)),
                        opt_js(v.landing.as_ref().map(|l| l.to_string())),
                        opt_js(v.kind.map(|k| k.name().to_string())),
                    )
                })
                .collect();
            let findings: Vec<String> = results
                .iter()
                .filter(|(_, v)| v.status == Status::Escapes)
                .map(|(i, v)| finding(i.id, v, &format!("{} {}", i.id, describe(v))))
                .collect();
            let report = format!("{{\"escapes\":{},\"results\":[{}]}}", escaped.len(), items.join(","));
            writeln!(out, "{}", cli::json_line(&input, escaped.is_empty(), &findings, &report))
                .map_err(|e| e.to_string())?;
            continue;
        }
        writeln!(out, "input {}", quote(&input)).map_err(|e| e.to_string())?;
        for (i, v) in &results {
            let line = format!("  {:<8} {:<36} {}", label(v.status), i.id, describe(v));
            writeln!(out, "{}", line.trim_end()).map_err(|e| e.to_string())?;
        }
        let msg = if escaped.is_empty() {
            format!("no check lets it out ({} checks)", results.len())
        } else {
            format!("{} of {} checks let it out", escaped.len(), results.len())
        };
        writeln!(out, "  {msg}\n").map_err(|e| e.to_string())?;
    }
    Ok(any)
}

fn cmd_api(o: &Opts, out: &mut impl Write) -> Result<(), String> {
    for input in o.inputs()? {
        let mut rows = Vec::new();
        if o.wants(Os::Posix) {
            rows.extend(api::posix(&o.base, CWD, &input));
        }
        if o.wants(Os::Windows) {
            rows.extend(api::windows(&o.win_base, WIN_CWD, &input));
        }
        if o.json {
            let items: Vec<String> = rows
                .iter()
                .map(|r| {
                    format!(
                        "{{\"os\":{},\"lang\":{},\"call\":{},\"result\":{},\"lands\":{},\"inside\":{}}}",
                        js(r.os.name()),
                        js(r.lang),
                        js(r.call),
                        js(&r.result),
                        opt_js(r.landing.as_ref().map(|l| l.to_string())),
                        r.inside.map_or("null", |b| if b { "true" } else { "false" })
                    )
                })
                .collect();
            let report = format!("{{\"rows\":[{}]}}", items.join(","));
            writeln!(out, "{}", cli::json_line(&input, true, &[], &report)).map_err(|e| e.to_string())?;
            continue;
        }
        writeln!(out, "input {}", quote(&input)).map_err(|e| e.to_string())?;
        let mut last = None;
        for r in &rows {
            if last != Some(r.os) {
                let base = if r.os == Os::Posix { &o.base } else { &o.win_base };
                writeln!(out, "  {} (base {base})", r.os.name()).map_err(|e| e.to_string())?;
                last = Some(r.os);
            }
            let tail = match (&r.landing, r.inside) {
                (Some(l), Some(inside)) => {
                    let shown = l.to_string();
                    let lands = if shown != r.result { format!("  lands {shown}") } else { String::new() };
                    format!("{lands}  {}", if inside { "inside" } else { "OUTSIDE" })
                }
                _ => String::new(),
            };
            let line = format!("    {:<8} {:<42} {}{}", r.lang, r.call, r.result, tail);
            writeln!(out, "{}", line.trim_end()).map_err(|e| e.to_string())?;
        }
        writeln!(out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn cmd_find(o: &Opts, out: &mut impl Write) -> Result<bool, String> {
    let list: Vec<&'static Idiom> = if o.args.is_empty() {
        selected(o)
    } else {
        o.args
            .iter()
            .map(|a| idiom::find(a).ok_or_else(|| format!("no check named '{a}' (see 'pathguard list')")))
            .collect::<Result<_, _>>()?
    };
    let mut any = false;
    for i in list {
        let ctx = o.ctx(i.os);
        let depth = o.depth.unwrap_or(if i.os == Os::Posix { 6 } else { 5 });
        let alphabet = search::alphabet(i.os, ctx.base);
        let r = search::search(i, ctx, &alphabet, depth);
        any |= r.escapes();
        if o.json {
            let ws: Vec<String> = r
                .witnesses
                .iter()
                .map(|w| {
                    format!(
                        "{{\"input\":{},\"tokens\":{},\"opens\":{},\"lands\":{},\"kind\":{}}}",
                        js(&w.input),
                        w.tokens,
                        opt_js(opens(&w.verdict)),
                        opt_js(w.verdict.landing.as_ref().map(|l| l.to_string())),
                        opt_js(w.verdict.kind.map(|k| k.name().to_string()))
                    )
                })
                .collect();
            let findings: Vec<String> = r
                .witnesses
                .iter()
                .map(|w| finding(i.id, &w.verdict, &format!("{} {}", quote(&w.input), describe(&w.verdict))))
                .collect();
            let report = format!(
                "{{\"check\":{},\"os\":{},\"escapes\":{},\"max_tokens\":{},\"evaluated\":{},\"alphabet\":[{}],\"witnesses\":[{}]}}",
                js(i.id),
                js(i.os.name()),
                r.escapes(),
                depth,
                r.evaluated,
                alphabet.iter().map(|a| js(a)).collect::<Vec<_>>().join(","),
                ws.join(",")
            );
            writeln!(out, "{}", cli::json_line(i.id, !r.escapes(), &findings, &report)).map_err(|e| e.to_string())?;
            continue;
        }
        if r.escapes() {
            writeln!(out, "FAILS  {}", i.id).map_err(|e| e.to_string())?;
            for w in &r.witnesses {
                writeln!(out, "       {:<14} {}", quote(&w.input), describe(&w.verdict)).map_err(|e| e.to_string())?;
            }
        } else {
            writeln!(out, "HOLDS  {}  ({} inputs of up to {} tokens, none escapes)", i.id, r.evaluated, depth)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(any)
}

fn cmd_list(o: &Opts, out: &mut impl Write) -> Result<(), String> {
    for i in selected(o) {
        let expect = match i.expect {
            idiom::Expect::Holds => "holds",
            idiom::Expect::Fails => "fails",
        };
        if o.json {
            writeln!(
                out,
                "{{\"check\":{},\"lang\":{},\"os\":{},\"expect\":{},\"note\":{},\"code\":{}}}",
                js(i.id),
                js(i.lang),
                js(i.os.name()),
                js(expect),
                js(i.note),
                js(i.code)
            )
            .map_err(|e| e.to_string())?;
        } else {
            writeln!(out, "{}  ({}, {}, {})\n  {}", i.id, i.lang, i.os.name(), expect, i.note)
                .map_err(|e| e.to_string())?;
            for line in i.code.lines() {
                writeln!(out, "    {line}").map_err(|e| e.to_string())?;
            }
            writeln!(out).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if cmd == "help" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let o = match parse(&args[1..]) {
        Ok(o) => o,
        Err(e) => return fail(&e),
    };
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let r = match cmd.as_str() {
        "check" => cmd_check(&o, &mut out),
        "api" => cmd_api(&o, &mut out).map(|_| false),
        "find" => cmd_find(&o, &mut out),
        "list" => {
            if !o.args.is_empty() {
                return fail("list takes no arguments");
            }
            cmd_list(&o, &mut out).map(|_| false)
        }
        other => return fail(&format!("unknown command '{other}'")),
    };
    let flushed = out.flush();
    match r {
        Err(e) if e == "no input given" => fail(&e),
        Err(e) => {
            eprintln!("pathguard: {e}");
            ExitCode::from(2)
        }
        Ok(_) if flushed.is_err() => ExitCode::from(2),
        Ok(true) => ExitCode::from(1),
        Ok(false) => ExitCode::SUCCESS,
    }
}
