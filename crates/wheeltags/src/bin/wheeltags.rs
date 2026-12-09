//! `wheeltags`: does this wheel install here, and if not, why not.

use std::io::{self, BufRead, IsTerminal, Write};
use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

use wheeltags::check::Reason;
use wheeltags::env::{EnvError, implementation_code, parse_pip_python_version};
use wheeltags::{
    Checker, Environment, Host, Machine, PipTarget, Python, Target, Verdict, WheelName,
    parse_wheel_name, select,
};

const USAGE: &str = "\
usage: wheeltags <command> [options] [WHEEL...]

Answers what pip 26.3 does with Python wheels, without Python.

commands:
  check WHEEL...    does each wheel install in the environment; if not, why not
  select WHEEL...   which wheel pip installs (per project), and why the others lose
  tags              every tag the environment accepts, most preferred first
  parse WHEEL...    name, version, build tag and tags of each wheel file name

environment (check, select, tags):
  --python X.Y      the Python: 3.12; t = free-threaded (3.13t), d = debug (3.12d)
  --impl NAME       cp (default), pp (PyPy), graalpy, ...
  --platform TAG    the machine, written as the newest platform tag it accepts:
                      manylinux_2_28_x86_64     Linux x86_64 with glibc 2.28
                      manylinux2014_aarch64     Linux aarch64 with glibc 2.17
                      musllinux_1_2_x86_64      Linux with musl 1.2 (Alpine)
                      macosx_14_0_arm64         macOS 14, arm64 Python
                      win_amd64, win32, win_arm64
                      ios_17_0_arm64_iphoneos, android_24_arm64_v8a
                    (glibc version: `ldd --version`; Python architecture:
                    python3 -c 'import sysconfig; print(sysconfig.get_platform())')
  --abi ABI         use these ABIs instead of the interpreter's (repeatable)

  --pip             read --python, --impl, --abi and --platform (repeatable)
                    the way `pip download/install` reads --python-version,
                    --implementation, --abi and --platform: platforms are
                    taken literally, except that macosx_*, ios_*, android_*,
                    manylinux2014_* and manylinux2010_* are widened
  --host-python X.Y the Python that runs pip, which pip consults for what
                    the options leave out (--pip only; default 3.13)

output:
  --json            JSON Lines (CLI.md): one object per wheel (check, parse),
                    per project (select), one for tags; each starts with
                    input, ok and findings (rule wheeltags/<reason>)
  --pre             select: allow pre-releases although a final release installs
  --limit N         tags: the first N tags only

WHEEL is a file name or a path (only the last component counts). With no
WHEEL and standard input not a terminal, names are read from standard input,
one per line.

exit status: 0 every wheel installs (check), every project has a wheel
(select), every name is valid (parse); 1 otherwise; 2 usage error.
";

const EXIT_OK: u8 = 0;
const EXIT_FINDINGS: u8 = 1;
const EXIT_USAGE: u8 = 2;

enum Fail {
    Usage(String),
    Io(io::Error),
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Fail {
        Fail::Io(e)
    }
}

impl From<EnvError> for Fail {
    fn from(e: EnvError) -> Fail {
        Fail::Usage(e.0)
    }
}

#[derive(Default)]
struct Opts {
    command: Option<String>,
    wheels: Vec<String>,
    python: Option<String>,
    implementation: Option<String>,
    platforms: Vec<String>,
    abis: Vec<String>,
    pip: bool,
    host: Option<String>,
    json: bool,
    pre: bool,
    limit: Option<usize>,
    help: bool,
    version: bool,
}

fn parse_args(args: &[String]) -> Result<Opts, Fail> {
    let mut o = Opts::default();
    let mut it = args.iter();
    let mut literal = false;
    while let Some(arg) = it.next() {
        if literal {
            o.wheels.push(arg.clone());
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };
        let mut value = |flag: &str| -> Result<String, Fail> {
            match &inline {
                Some(v) => Ok(v.clone()),
                None => it
                    .next()
                    .cloned()
                    .ok_or_else(|| Fail::Usage(format!("{flag} needs a value"))),
            }
        };
        match name {
            "--" => literal = true,
            "-h" | "--help" => o.help = true,
            "-V" | "--version" => o.version = true,
            "--json" => o.json = true,
            "--pip" => o.pip = true,
            "--pre" => o.pre = true,
            "--python" | "--python-version" => o.python = Some(value(name)?),
            "--impl" | "--implementation" => o.implementation = Some(value(name)?),
            "--platform" => o.platforms.push(value(name)?),
            "--abi" => o.abis.push(value(name)?),
            "--host-python" => o.host = Some(value(name)?),
            "--limit" => {
                let v = value(name)?;
                o.limit = Some(
                    v.parse()
                        .map_err(|_| Fail::Usage(format!("--limit needs a number, not '{v}'")))?,
                );
            }
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(Fail::Usage(format!("unknown option '{other}'")));
            }
            _ => {
                if o.command.is_none() {
                    o.command = Some(arg.clone());
                } else {
                    o.wheels.push(arg.clone());
                }
            }
        }
    }
    Ok(o)
}

fn host(o: &Opts) -> Result<Host, Fail> {
    match &o.host {
        None => Ok(Host::default()),
        Some(spec) => {
            let p = Python::parse(spec, "cp")?;
            Ok(Host {
                version: p.version,
                free_threaded: p.free_threaded,
                debug: p.debug,
            })
        }
    }
}

fn machine_notes(tag: &str, machine: &Machine) -> Vec<String> {
    let mut notes = Vec::new();
    match machine {
        Machine::Other(t) => {
            for family in [
                "manylinux",
                "musllinux",
                "macosx",
                "ios_",
                "android_",
                "linux_",
            ] {
                if t.starts_with(family) {
                    notes.push(format!(
                        "--platform {tag} is not a machine form wheeltags knows (manylinux_X_Y_ARCH, manylinux2014_ARCH, musllinux_X_Y_ARCH, macosx_X_Y_ARCH, ios_X_Y_MULTIARCH, android_API_ABI); it is taken as a machine that accepts exactly that one platform tag"
                    ));
                    break;
                }
            }
        }
        Machine::MacOs { arch, .. } if !["arm64", "x86_64"].contains(&arch.as_str()) => {
            notes.push(format!(
                "--platform {tag}: a Python process on macOS runs as arm64 or x86_64; '{arch}' describes wheels (macosx_14_0_arm64 is an Apple silicon Python)"
            ));
        }
        Machine::Linux { arch, .. } if arch == "amd64" || arch == "arm64" => {
            notes.push(format!(
                "--platform {tag}: Linux tags spell the architecture x86_64 or aarch64, not {arch}"
            ));
        }
        _ => {}
    }
    notes
}

/// The environment from the options, with notes for standard error.
fn target(o: &Opts) -> Result<(Target, Vec<String>), Fail> {
    let mut notes = Vec::new();
    if o.platforms.is_empty() {
        return Err(Fail::Usage(String::from(
            "--platform is required: the machine's newest platform tag, e.g. manylinux_2_28_x86_64, macosx_14_0_arm64, win_amd64",
        )));
    }
    if o.pip {
        let python_version = match &o.python {
            Some(v) => Some(parse_pip_python_version(v)?),
            None => {
                notes.push(String::from(
                    "no --python: pip uses the version of the Python that runs it (--host-python)",
                ));
                None
            }
        };
        if let Some(i) = &o.implementation {
            let code = implementation_code(i);
            if &code != i {
                notes.push(format!(
                    "pip takes --implementation literally: '{i}' only matches wheels tagged '{i}…'; CPython is cp, PyPy is pp"
                ));
            }
        }
        let t = PipTarget {
            python_version,
            implementation: o.implementation.clone(),
            abis: if o.abis.is_empty() {
                None
            } else {
                Some(o.abis.clone())
            },
            platforms: o.platforms.clone(),
            host: host(o)?,
        };
        let tags = t.supported();
        if tags.host_platform_fallback {
            notes.push(format!(
                "--platform {} widens to no platform at all, so pip 26.3 falls back to the platforms of the machine running pip; platform-specific wheels are judged as not installable here",
                o.platforms.join(" ")
            ));
        }
        if let Some(abis) = &tags.abis_from_host {
            if t.implementation.as_deref().is_some_and(|i| i != "cp") {
                notes.push(format!(
                    "no --abi: for --implementation {} pip uses the ABI of the Python that runs pip ({}); pass --abi (e.g. pypy310_pp73) to match the target's",
                    t.implementation.as_deref().unwrap_or(""),
                    abis.join(", ")
                ));
            }
        }
        return Ok((Target::Pip(t), notes));
    }
    if o.host.is_some() {
        return Err(Fail::Usage(String::from(
            "--host-python only applies with --pip",
        )));
    }
    if o.platforms.len() > 1 {
        return Err(Fail::Usage(String::from(
            "give one --platform for a machine (several --platform values are only meaningful with --pip)",
        )));
    }
    let python = match &o.python {
        Some(p) => Python::parse(p, o.implementation.as_deref().unwrap_or("cp"))?,
        None => {
            return Err(Fail::Usage(String::from(
                "--python is required, e.g. --python 3.12 (3.13t for free-threaded)",
            )));
        }
    };
    let machine = Machine::from_tag(&o.platforms[0]);
    notes.extend(machine_notes(&o.platforms[0], &machine));
    if python.implementation != "cp" && python.implementation != "pp" && o.abis.is_empty() {
        notes.push(format!(
            "no --abi for {}: only ABI 'none' is assumed; pass its ABI (e.g. --abi graalpy242_311_native)",
            python.implementation
        ));
    }
    let env = Environment {
        python,
        abis: if o.abis.is_empty() {
            None
        } else {
            Some(o.abis.clone())
        },
        machine,
    };
    Ok((Target::Machine(env), notes))
}

fn describe(t: &Target) -> String {
    match t {
        Target::Machine(e) => format!("{} on {}", e.python, e.machine),
        Target::Pip(p) => {
            let mut s = String::from("pip");
            if let Some(v) = &p.python_version {
                s.push_str(&format!(
                    " --python-version {}",
                    v.iter()
                        .map(|x| x.to_string())
                        .collect::<Vec<_>>()
                        .join(".")
                ));
            }
            if let Some(i) = &p.implementation {
                s.push_str(&format!(" --implementation {i}"));
            }
            for a in p.abis.iter().flatten() {
                s.push_str(&format!(" --abi {a}"));
            }
            for pl in &p.platforms {
                s.push_str(&format!(" --platform {pl}"));
            }
            s
        }
    }
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Valid in JSON, but line breaks to JavaScript and Python splitlines().
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_list(items: &[String]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|s| json_str(s))
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// The start of a `--json` line (CLI.md): `{"input","ok","findings"`, without
/// the closing brace, so the command's own fields follow.
fn json_head(input: &str, ok: bool, findings: &[String]) -> String {
    format!(
        "{{\"input\":{},\"ok\":{ok},\"findings\":[{}]",
        json_str(input),
        findings.join(",")
    )
}

/// One finding: rule `wheeltags/<kebab name>`, severity, message, extra fields
/// (`extra` is empty or starts with a comma).
fn finding(name: &str, severity: &str, message: &str, extra: &str) -> String {
    format!(
        "{{\"rule\":{},\"severity\":{},\"message\":{}{}}}",
        json_str(&format!("wheeltags/{}", name.replace('_', "-"))),
        json_str(severity),
        json_str(message),
        extra
    )
}

/// A wheel name that does not parse: one line with `ok: false`, `error` and a
/// `wheeltags/invalid-name` finding.
fn invalid_json(input: &str, name: &str, e: &wheeltags::FilenameError) -> String {
    let msg = e.to_string();
    let f = finding(
        "invalid_name",
        "high",
        &format!("invalid wheel file name: {msg}"),
        &format!(",\"kind\":{}", json_str(e.kind())),
    );
    format!(
        "{},\"file\":{},\"kind\":{},\"error\":{}}}",
        json_head(input, false, &[f]),
        json_str(name),
        json_str(e.kind()),
        json_str(&msg)
    )
}

fn reason_json(r: &Reason) -> String {
    let tags: Vec<String> = r.tags.iter().map(|t| t.to_string()).collect();
    format!(
        "{{\"code\":{},\"message\":{},\"tags\":{}}}",
        json_str(r.code),
        json_str(&r.message),
        json_list(&tags)
    )
}

/// The last path component (`/` and `\` both separate).
fn file_name(arg: &str) -> &str {
    arg.rsplit(['/', '\\']).next().unwrap_or(arg)
}

/// The wheels to look at: each input as given (argument or line) and its
/// file name.
fn wheels_from(o: &Opts, stdin_tty: bool) -> Result<Vec<(String, String)>, Fail> {
    if !o.wheels.is_empty() {
        return Ok(o
            .wheels
            .iter()
            .map(|w| (w.clone(), file_name(w).to_string()))
            .collect());
    }
    if stdin_tty {
        return Err(Fail::Usage(String::from(
            "no wheel file names given (as arguments or on standard input)",
        )));
    }
    let mut out = Vec::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let line = line.trim_end_matches(['\r', '\n']);
        if !line.trim().is_empty() {
            out.push((line.to_string(), file_name(line).to_string()));
        }
    }
    if out.is_empty() {
        return Err(Fail::Usage(String::from(
            "no wheel file names given (standard input was empty)",
        )));
    }
    Ok(out)
}

fn cmd_parse(o: &Opts, names: &[(String, String)], out: &mut dyn Write) -> Result<u8, Fail> {
    let mut code = EXIT_OK;
    for (input, n) in names {
        match parse_wheel_name(n) {
            Ok(w) => {
                let tags: Vec<String> = w.tags.iter().map(|t| t.to_string()).collect();
                let mut notes = Vec::new();
                let mut findings = Vec::new();
                if !wheeltags::tag::is_sorted(&w.tag_text) {
                    let m =
                        "compressed tag set is not in sorted order (PEP 425); pip does not mind";
                    findings.push(finding("unsorted_tags", "low", m, ""));
                    notes.push(String::from(m));
                }
                let raw_version = n.trim_end_matches(".whl").split('-').nth(1).unwrap_or("");
                if raw_version != w.version.to_string() {
                    let m = format!(
                        "version '{raw_version}' is not in normal form '{}'",
                        w.version
                    );
                    findings.push(finding("version_not_normalized", "low", &m, ""));
                    notes.push(m);
                }
                let build = w.build.as_ref().map(|b| format!("{}{}", b.number, b.rest));
                if o.json {
                    writeln!(
                        out,
                        "{},\"file\":{},\"name\":{},\"version\":{},\"build\":{},\"tags\":{},\"notes\":{}}}",
                        json_head(input, true, &findings),
                        json_str(n),
                        json_str(&w.name),
                        json_str(&w.version.to_string()),
                        build
                            .as_deref()
                            .map(json_str)
                            .unwrap_or_else(|| String::from("null")),
                        json_list(&tags),
                        json_list(&notes)
                    )?;
                } else {
                    writeln!(out, "{n}")?;
                    write!(out, "  name {}, version {}", w.name, w.version)?;
                    if let Some(b) = &build {
                        write!(out, ", build {b}")?;
                    }
                    writeln!(out)?;
                    writeln!(out, "  tags {}", tags.join(" "))?;
                    for note in &notes {
                        writeln!(out, "  note: {note}")?;
                    }
                }
            }
            Err(e) => {
                code = EXIT_FINDINGS;
                if o.json {
                    writeln!(out, "{}", invalid_json(input, n, &e))?;
                } else {
                    writeln!(out, "{n}: invalid wheel file name: {e}")?;
                }
            }
        }
    }
    Ok(code)
}

fn cmd_check(
    o: &Opts,
    checker: &Checker,
    names: &[(String, String)],
    out: &mut dyn Write,
) -> Result<u8, Fail> {
    let mut code = EXIT_OK;
    for (input, n) in names {
        let wheel = match parse_wheel_name(n) {
            Ok(w) => w,
            Err(e) => {
                code = EXIT_FINDINGS;
                if o.json {
                    writeln!(out, "{}", invalid_json(input, n, &e))?;
                } else {
                    writeln!(out, "{n}: invalid wheel file name: {e}")?;
                }
                continue;
            }
        };
        match checker.check(&wheel) {
            Verdict::Installable { tag, priority, of } => {
                if o.json {
                    writeln!(
                        out,
                        "{},\"file\":{},\"installable\":true,\"tag\":{},\"rank\":{},\"of\":{}}}",
                        json_head(input, true, &[]),
                        json_str(n),
                        json_str(&tag.to_string()),
                        priority + 1,
                        of
                    )?;
                } else {
                    writeln!(
                        out,
                        "{n}: yes, as {tag} (#{} of {of} accepted tags)",
                        priority + 1
                    )?;
                }
            }
            Verdict::NotInstallable { reasons } => {
                code = EXIT_FINDINGS;
                if o.json {
                    let rs: Vec<String> = reasons.iter().map(reason_json).collect();
                    let fs: Vec<String> = reasons
                        .iter()
                        .map(|r| {
                            let tags: Vec<String> = r.tags.iter().map(|t| t.to_string()).collect();
                            let extra = format!(",\"tags\":{}", json_list(&tags));
                            finding(r.code, "high", &r.message, &extra)
                        })
                        .collect();
                    writeln!(
                        out,
                        "{},\"file\":{},\"installable\":false,\"reasons\":[{}]}}",
                        json_head(input, false, &fs),
                        json_str(n),
                        rs.join(",")
                    )?;
                } else {
                    writeln!(out, "{n}: no")?;
                    for r in &reasons {
                        writeln!(out, "  {}: {}", r.code, r.message)?;
                    }
                }
            }
        }
    }
    Ok(code)
}

fn cmd_select(
    o: &Opts,
    checker: &Checker,
    names: &[(String, String)],
    out: &mut dyn Write,
) -> Result<u8, Fail> {
    let mut code = EXIT_OK;
    // Per project: its wheels and the inputs they came from.
    let mut projects: Vec<(String, Vec<WheelName>, Vec<String>)> = Vec::new();
    for (input, n) in names {
        match parse_wheel_name(n) {
            Ok(w) => match projects.iter_mut().find(|(p, _, _)| *p == w.name) {
                Some((_, ws, ins)) => {
                    ws.push(w);
                    ins.push(input.clone());
                }
                None => projects.push((w.name.clone(), vec![w], vec![input.clone()])),
            },
            Err(e) => {
                code = EXIT_FINDINGS;
                if o.json {
                    writeln!(out, "{}", invalid_json(input, n, &e))?;
                } else {
                    writeln!(out, "{n}: invalid wheel file name: {e}")?;
                }
            }
        }
    }
    for (project, wheels, inputs) in &projects {
        let sel = select(wheels, checker, o.pre);
        let chosen = sel.chosen.map(|i| &wheels[i]);
        if chosen.is_none() {
            code = EXIT_FINDINGS;
        }
        let mut lines: Vec<(String, String)> = Vec::new();
        for (i, w) in wheels.iter().enumerate() {
            if Some(i) == sel.chosen {
                continue;
            }
            let why = match checker.check(w) {
                Verdict::NotInstallable { reasons } => {
                    format!(
                        "not installable: {}",
                        reasons
                            .first()
                            .map(|r| r.message.clone())
                            .unwrap_or_default()
                    )
                }
                Verdict::Installable { priority, .. } => {
                    if sel.prerelease_skipped.contains(&i) {
                        format!(
                            "pre-release {} skipped because a final release installs (--pre allows it)",
                            w.version
                        )
                    } else if let Some(c) = chosen {
                        let (_, best) = checker.best(&c.tags).unwrap_or((0, &c.tags[0]));
                        let cp = checker.priority(best).unwrap_or(0);
                        if w.version < c.version {
                            format!("lower version ({} < {})", w.version, c.version)
                        } else if priority > cp {
                            format!(
                                "same version, less preferred tag (#{} vs #{})",
                                priority + 1,
                                cp + 1
                            )
                        } else if w.build < c.build {
                            String::from("same version and tag priority, lower build tag")
                        } else {
                            String::from("equal in every respect; pip keeps the first one listed")
                        }
                    } else {
                        String::from("not chosen")
                    }
                }
            };
            lines.push((w.filename.clone(), why));
        }
        if o.json {
            let others: Vec<String> = lines
                .iter()
                .map(|(f, why)| format!("{{\"file\":{},\"why\":{}}}", json_str(f), json_str(why)))
                .collect();
            let findings: Vec<String> = if chosen.is_none() {
                vec![finding(
                    "no_installable_wheel",
                    "high",
                    &format!("no wheel of {project} installs in this environment"),
                    "",
                )]
            } else {
                Vec::new()
            };
            writeln!(
                out,
                "{{\"input\":{},\"ok\":{},\"findings\":[{}],\"project\":{},\"chosen\":{},\"others\":[{}]}}",
                json_list(inputs),
                chosen.is_some(),
                findings.join(","),
                json_str(project),
                chosen
                    .map(|c| json_str(&c.filename))
                    .unwrap_or_else(|| String::from("null")),
                others.join(",")
            )?;
        } else {
            match chosen {
                Some(c) => {
                    let (p, t) = checker
                        .best(&c.tags)
                        .map(|(p, t)| (p, t.to_string()))
                        .unwrap_or((0, String::new()));
                    writeln!(
                        out,
                        "{project}: {} (as {t}, #{} of {})",
                        c.filename,
                        p + 1,
                        checker.tags().len()
                    )?;
                }
                None => writeln!(out, "{project}: no installable wheel")?,
            }
            for (f, why) in &lines {
                writeln!(out, "  {f}: {why}")?;
            }
        }
    }
    Ok(code)
}

fn cmd_tags(o: &Opts, checker: &Checker, out: &mut dyn Write) -> Result<u8, Fail> {
    let tags: Vec<String> = checker.tags().iter().map(|t| t.to_string()).collect();
    let shown = &tags[..o.limit.unwrap_or(tags.len()).min(tags.len())];
    if o.json {
        let env = describe(checker.target());
        writeln!(
            out,
            "{},\"environment\":{},\"count\":{},\"tags\":{}}}",
            json_head(&env, true, &[]),
            json_str(&env),
            tags.len(),
            json_list(shown)
        )?;
    } else {
        for t in shown {
            writeln!(out, "{t}")?;
        }
    }
    Ok(EXIT_OK)
}

fn run(
    args: &[String],
    out: &mut dyn Write,
    err: &mut dyn Write,
    stdin_tty: bool,
) -> Result<u8, Fail> {
    let o = parse_args(args)?;
    if o.version {
        writeln!(out, "{} {}", cli::invocation(), cli::VERSION)?;
        return Ok(EXIT_OK);
    }
    if o.help {
        write!(out, "{}", cli::usage_text(USAGE))?;
        return Ok(EXIT_OK);
    }
    let Some(command) = o.command.clone() else {
        if stdin_tty && args.is_empty() {
            // Typed with nothing else on a terminal: the usage, as an error.
            write!(err, "{}", cli::usage_text(USAGE))?;
            return Ok(EXIT_USAGE);
        }
        return Err(Fail::Usage(String::from(
            "no command (check, select, tags or parse)",
        )));
    };
    match command.as_str() {
        "parse" => {
            let names = wheels_from(&o, stdin_tty)?;
            cmd_parse(&o, &names, out)
        }
        "check" | "select" | "tags" => {
            if command == "tags" && !o.wheels.is_empty() {
                return Err(Fail::Usage(String::from("tags takes no wheel names")));
            }
            if command != "select" && o.pre {
                return Err(Fail::Usage(String::from("--pre only applies to select")));
            }
            if command != "tags" && o.limit.is_some() {
                return Err(Fail::Usage(String::from("--limit only applies to tags")));
            }
            let (t, notes) = target(&o)?;
            let names = if command == "tags" {
                Vec::new()
            } else {
                wheels_from(&o, stdin_tty)?
            };
            for n in &notes {
                writeln!(err, "wheeltags: note: {n}")?;
            }
            let checker = Checker::new(t);
            match command.as_str() {
                "check" => cmd_check(&o, &checker, &names, out),
                "select" => cmd_select(&o, &checker, &names, out),
                _ => cmd_tags(&o, &checker, out),
            }
        }
        other => Err(Fail::Usage(format!(
            "unknown command '{other}' (check, select, tags or parse)"
        ))),
    }
}

pub fn main() -> ExitCode {
    let args: Vec<String> = cli::args().skip(1).collect();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut err = io::stderr();
    let stdin_tty = io::stdin().is_terminal();
    let code = match run(&args, &mut out, &mut err, stdin_tty) {
        Ok(c) => c,
        Err(Fail::Usage(m)) => {
            let _ = out.flush();
            let _ = writeln!(err, "wheeltags: {m}\nTry '{} --help'.", cli::invocation());
            EXIT_USAGE
        }
        Err(Fail::Io(e)) if e.kind() == io::ErrorKind::BrokenPipe => EXIT_OK,
        Err(Fail::Io(e)) => {
            let _ = out.flush();
            let _ = writeln!(err, "wheeltags: {e}");
            EXIT_USAGE
        }
    };
    if let Err(e) = out.flush() {
        if e.kind() != io::ErrorKind::BrokenPipe {
            let _ = writeln!(err, "wheeltags: {e}");
            return ExitCode::from(EXIT_USAGE);
        }
    }
    ExitCode::from(code)
}
