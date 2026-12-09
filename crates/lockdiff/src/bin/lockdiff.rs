//! lockdiff command line.

use std::io::{IsTerminal, Read, Write};
use std::process::{Command, ExitCode};

use lockdiff::{Format, Lockfile, Severity, SignalKind, render};

const USAGE: &str = "\
lockdiff - what a lockfile change adds, removes, upgrades, and what looks like tampering

usage:
  lockdiff [options] BEFORE AFTER          compare two lockfiles ('-' reads stdin)
  lockdiff [options] --git REV[..REV] PATH compare PATH at REV with the working tree
                                           (or with the second REV)
  lockdiff list [--json] FILE              every package as npm reads it
  lockdiff explain [SIGNAL]                what each security signal means
  lockdiff --help | --version

options:
  --json            one JSON object on one line instead of text
  --top N           list at most N changes, most significant first (default 20; 0 = all)
  --fail-on LEVEL   exit 1 when a signal at LEVEL or above is found:
                    high (default), medium, low, never
  --format NAME     read both files as NAME instead of detecting it (npm)
  --name FILE       file name to detect the format from when reading stdin

formats: npm package-lock.json, npm-shrinkwrap.json, node_modules/.package-lock.json
(lockfileVersion 1-4)

exit status: 0 no signal at the --fail-on level, 1 such a signal, 2 usage or input error";

struct Fail(String);

fn fail<T>(msg: impl Into<String>) -> Result<T, Fail> {
    Err(Fail(msg.into()))
}

struct Opts {
    json: bool,
    top: usize,
    fail_on: Option<Severity>,
    format: Option<Format>,
    name: Option<String>,
    git: Option<String>,
    files: Vec<String>,
}

fn parse_opts(args: &[String]) -> Result<Opts, Fail> {
    let mut o = Opts {
        json: false,
        top: 20,
        fail_on: Some(Severity::High),
        format: None,
        name: None,
        git: None,
        files: Vec::new(),
    };
    let mut i = 0;
    let mut only_files = false;
    while i < args.len() {
        let a = args[i].as_str();
        let mut value = |what: &str| -> Result<String, Fail> {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| Fail(format!("option {what} needs a value")))
        };
        match a {
            _ if only_files => o.files.push(a.to_string()),
            "--" => only_files = true,
            "--json" => o.json = true,
            "--top" => {
                let v = value("--top")?;
                o.top = v
                    .parse()
                    .map_err(|_| Fail(format!("--top: not a number: {v:?}")))?;
            }
            "--fail-on" => {
                let v = value("--fail-on")?;
                o.fail_on = match v.as_str() {
                    "never" | "none" => None,
                    s => Some(Severity::from_name(s).ok_or_else(|| {
                        Fail(format!(
                            "--fail-on: expected high, medium, low or never, got {v:?}"
                        ))
                    })?),
                };
            }
            "--format" => {
                let v = value("--format")?;
                o.format =
                    Some(Format::from_name(&v).ok_or_else(|| {
                        Fail(format!("--format: unknown format {v:?} (known: npm)"))
                    })?);
            }
            "--name" => o.name = Some(value("--name")?),
            "--git" => o.git = Some(value("--git")?),
            s if s.starts_with('-') && s != "-" => return fail(format!("unknown option {s:?}")),
            s => o.files.push(s.to_string()),
        }
        i += 1;
    }
    Ok(o)
}

fn read_input(path: &str) -> Result<Vec<u8>, Fail> {
    if path == "-" {
        let mut v = Vec::new();
        std::io::stdin()
            .read_to_end(&mut v)
            .map_err(|e| Fail(format!("standard input: {e}")))?;
        return Ok(v);
    }
    std::fs::read(path).map_err(|e| Fail(format!("{path}: {e}")))
}

fn load(
    label: &str,
    file_name: &str,
    bytes: &[u8],
    format: Option<Format>,
) -> Result<Lockfile, Fail> {
    let r = match format {
        Some(f) => lockdiff::parse(f, bytes),
        None => lockdiff::parse_named(file_name, bytes),
    };
    r.map_err(|e| Fail(format!("{label}: {e}")))
}

/// `git show REV:./PATH`; `Ok(None)` when PATH does not exist at REV.
fn git_show(rev: &str, path: &str) -> Result<Option<Vec<u8>>, Fail> {
    let spec = if path.starts_with('/') {
        format!("{rev}:{path}")
    } else {
        format!("{rev}:./{path}")
    };
    let exists = Command::new("git")
        .args(["cat-file", "-e", &spec])
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| Fail(format!("cannot run git: {e}")))?;
    if !exists.success() {
        let rev_ok = Command::new("git")
            .args([
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{rev}^{{commit}}"),
            ])
            .stdout(std::process::Stdio::null())
            .status()
            .map_err(|e| Fail(format!("cannot run git: {e}")))?;
        if !rev_ok.success() {
            return fail(format!("--git: {rev:?} is not a commit in this repository"));
        }
        return Ok(None);
    }
    let out = Command::new("git")
        .args(["show", &spec])
        .output()
        .map_err(|e| Fail(format!("cannot run git: {e}")))?;
    if !out.status.success() {
        return fail(format!(
            "git show {spec}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(Some(out.stdout))
}

fn empty_like(other: &Lockfile) -> Lockfile {
    Lockfile {
        format: other.format,
        schema: other.schema,
        packages: Vec::new(),
        declared: Vec::new(),
        records_direct: other.records_direct,
        records_install_scripts: other.records_install_scripts,
        hazards: Vec::new(),
        notes: Vec::new(),
    }
}

fn cmd_diff(args: &[String]) -> Result<bool, Fail> {
    let o = parse_opts(args)?;
    let (mut before, after, before_missing) = if let Some(git) = &o.git {
        if o.files.len() != 1 {
            return fail("--git takes exactly one PATH");
        }
        let path = &o.files[0];
        let (a, b) = match git.split_once("..") {
            Some((a, b)) => (
                if a.is_empty() { "HEAD" } else { a },
                Some(if b.is_empty() { "HEAD" } else { b }),
            ),
            None => (git.as_str(), None),
        };
        let old = git_show(a, path)?;
        let new = match b {
            Some(b) => {
                git_show(b, path)?.ok_or_else(|| Fail(format!("{path} does not exist at {b}")))?
            }
            None => read_input(path)?,
        };
        let after = load(&format!("{path} (after)"), path, &new, o.format)?;
        let missing = old.is_none();
        let before = match old {
            Some(bytes) => load(&format!("{path} at {a}"), path, &bytes, o.format)?,
            None => empty_like(&after),
        };
        (before, after, missing)
    } else {
        if o.files.len() != 2 {
            return fail(format!(
                "expected BEFORE and AFTER, got {} file argument(s)",
                o.files.len()
            ));
        }
        if o.files[0] == "-" && o.files[1] == "-" {
            return fail("only one of BEFORE and AFTER can be '-'");
        }
        let name_of = |p: &str| {
            if p == "-" {
                o.name.clone().unwrap_or_default()
            } else {
                p.to_string()
            }
        };
        let b = read_input(&o.files[0])?;
        let a = read_input(&o.files[1])?;
        let before = load(
            &format!("{} (before)", o.files[0]),
            &name_of(&o.files[0]),
            &b,
            o.format,
        )?;
        let after = load(
            &format!("{} (after)", o.files[1]),
            &name_of(&o.files[1]),
            &a,
            o.format,
        )?;
        (before, after, false)
    };
    if before_missing {
        before.format = after.format;
    }
    let mut report = lockdiff::diff(&before, &after);
    if before_missing {
        report.notes.insert(
            0,
            String::from("the file is new: every package counts as added"),
        );
    }
    let mut out = std::io::stdout().lock();
    let text = if o.json {
        render::json(&report, o.top) + "\n"
    } else {
        render::text(&report, o.top)
    };
    let _ = out.write_all(text.as_bytes());
    Ok(match (o.fail_on, report.max_severity()) {
        (Some(level), Some(max)) => max < level,
        _ => true,
    })
}

fn cmd_list(args: &[String]) -> Result<bool, Fail> {
    let o = parse_opts(args)?;
    if o.files.len() != 1 {
        return fail("list takes exactly one FILE");
    }
    let path = &o.files[0];
    let name = if path == "-" {
        o.name.clone().unwrap_or_default()
    } else {
        path.clone()
    };
    let lock = load(path, &name, &read_input(path)?, o.format)?;
    let mut out = std::io::stdout().lock();
    let flags = |p: &lockdiff::Package| -> Vec<&'static str> {
        [
            (p.dev, "dev"),
            (p.optional, "optional"),
            (p.dev_optional, "devOptional"),
            (p.peer, "peer"),
            (p.bundled, "bundled"),
            (p.install_script, "install-script"),
        ]
        .into_iter()
        .filter_map(|(on, f)| on.then_some(f))
        .collect()
    };
    let opt = |s: Option<&str>| s.map(render::js).unwrap_or_else(|| "null".into());
    if o.json {
        let packages: Vec<String> = lock
            .packages
            .iter()
            .map(|p| {
                format!(
                    "{{\"id\":{},\"name\":{},\"version\":{},\"source\":{},\"resolved\":{},\"integrity\":{},\"link\":{},\"flags\":[{}]}}",
                    render::js(&p.id),
                    render::js(&p.name),
                    render::js(&p.version),
                    render::js(p.source().name()),
                    opt(p.resolved.as_deref()),
                    opt(p.integrity.as_deref()),
                    opt(p.link.as_deref()),
                    flags(p).iter().map(|f| render::js(f)).collect::<Vec<_>>().join(",")
                )
            })
            .collect();
        let hazards: Vec<String> = lock
            .hazards
            .iter()
            .map(|h| {
                format!(
                    "{{\"kind\":{},\"path\":{},\"name\":{},\"version\":{},\"detail\":{}}}",
                    render::js(h.kind.name()),
                    render::js(&h.path),
                    render::js(&h.name),
                    render::js(&h.version),
                    render::js(&h.detail)
                )
            })
            .collect();
        let _ = writeln!(
            out,
            "{{\"format\":{},\"schema\":{},\"packages\":[{}],\"hazards\":[{}]}}",
            render::js(lock.format.name()),
            lock.schema,
            packages.join(","),
            hazards.join(",")
        );
        return Ok(true);
    }
    for p in &lock.packages {
        let v = if p.version.is_empty() {
            "-"
        } else {
            &p.version
        };
        let mut s = format!("{} {} {} {}", p.name, v, p.source().name(), p.id);
        let f = flags(p);
        if !f.is_empty() {
            s.push_str(&format!(" [{}]", f.join(",")));
        }
        let _ = writeln!(out, "{s}");
    }
    for h in &lock.hazards {
        let _ = writeln!(out, "hazard {} {}: {}", h.kind.name(), h.path, h.detail);
    }
    Ok(true)
}

fn cmd_explain(args: &[String]) -> Result<bool, Fail> {
    let mut out = std::io::stdout().lock();
    let pick: Vec<SignalKind> = match args.first() {
        None => SignalKind::ALL.to_vec(),
        Some(name) => match SignalKind::ALL.iter().find(|k| k.name() == name) {
            Some(k) => vec![*k],
            None => {
                return fail(format!(
                    "unknown signal {name:?}; `lockdiff explain` lists them"
                ));
            }
        },
    };
    for k in pick {
        let _ = writeln!(
            out,
            "{:<19} {:<6} {}",
            k.name(),
            k.severity().name(),
            k.explain()
        );
    }
    Ok(true)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        if std::io::stdin().is_terminal() {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        eprintln!("lockdiff: expected BEFORE and AFTER\nTry 'lockdiff --help'.");
        return ExitCode::from(2);
    }
    let r = match args[0].as_str() {
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(true)
        }
        "-V" | "--version" => {
            println!("lockdiff {}", env!("CARGO_PKG_VERSION"));
            Ok(true)
        }
        "list" => cmd_list(&args[1..]),
        "explain" => cmd_explain(&args[1..]),
        _ => cmd_diff(&args),
    };
    match r {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(Fail(msg)) => {
            eprintln!("lockdiff: {msg}\nTry 'lockdiff --help'.");
            ExitCode::from(2)
        }
    }
}
