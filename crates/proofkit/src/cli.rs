//! The command line. Everything here is a thin layer over the library
//! functions, so the MCP server and the tests exercise the same code.

use crate::json::{self, Json};
use crate::report::{wrap, Report, Severity, WIDTH};
use crate::{canon, check, codec, hash, mcp, rules, scan, shell, tools, walk};
use std::io::{self, Read, Write};

/// Every reader agrees.
pub const EXIT_OK: u8 = 0;
/// Readers disagree, or the input was rejected.
pub const EXIT_FINDINGS: u8 = 1;
/// The command line was wrong, or reading or writing failed.
pub const EXIT_USAGE: u8 = 2;

/// `scan` leaves out a larger file that it finds in a directory, and says
/// so. Configuration is small; a file this size is data. A file that is
/// named on the command line is read whatever its size.
pub const SCAN_MAX_BYTES: u64 = scan::MAX_BYTES;

/// What the process is attached to.
pub struct Terminal {
    /// Standard input is a terminal: a command that needs a value and has
    /// none reports a usage error instead of waiting for typing.
    pub stdin_tty: bool,
    /// Standard output is a terminal: decoded bytes get a final newline.
    pub tty: bool,
    /// Use ANSI colour.
    pub color: bool,
    /// The project directory, when the program that started this one
    /// names it (`CLAUDE_PROJECT_DIR` in the environment): the root of
    /// `proofkit mcp` unless `--root` is given.
    pub project_dir: Option<String>,
}

enum Failure {
    /// The command line is wrong: exit 2 and point at `--help`.
    Usage(String),
    /// The input (when it is text worth echoing) is not what the command
    /// accepts: exit 1.
    Input(Option<String>, String),
    Io(io::Error),
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Failure {
        Failure::Io(e)
    }
}

struct Flags {
    json: bool,
    lines: bool,
    raw: bool,
    help: bool,
    version: bool,
    /// Findings of this severity or worse make a check fail.
    fail_on: Severity,
    stdin_tty: bool,
    /// scan: read the named files as this kind.
    as_kind: Option<String>,
    /// scan: check only these kinds.
    only: Option<String>,
    /// scan: `text`, `json`, `github` or `sarif`.
    format: Option<String>,
    /// scan: also read files that git ignores.
    no_ignore: bool,
    /// scan: show low-severity notes.
    notes: bool,
    /// mcp call: print only the sentence a client shows the model.
    summary: bool,
    /// scan: let findings quote values from the files.
    show_values: bool,
    /// scan: `.gitignore`-style patterns of what a walk leaves out.
    exclude: Vec<String>,
    /// scan: rules whose findings are left out.
    disable: Vec<String>,
    /// The first option given that only `scan` takes.
    scan_option: Option<&'static str>,
    /// mcp: the directory `scan_files` reads below.
    root: Option<String>,
    /// `--` was given: what follows it is all there is, even when that is nothing.
    end_of_options: bool,
}

/// Run the command line. `args` excludes the program name. Returns the exit
/// status.
pub fn run(args: &[String], stdin: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write, terminal: &Terminal) -> u8 {
    // With --json an input failure is a result like any other: one object on
    // standard output, so a consumer sees every item.
    let json_mode = args.iter().take_while(|a| *a != "--").any(|a| a == "--json");
    match dispatch(args, stdin, out, err, terminal) {
        Ok(code) => code,
        Err(Failure::Usage(message)) => {
            let _ = writeln!(err, "proofkit: {message}\nTry 'proofkit --help'.");
            EXIT_USAGE
        }
        Err(Failure::Input(input, message)) => {
            if json_mode {
                let mut pairs = Vec::new();
                if let Some(input) = input {
                    pairs.push(("input", json::s(input)));
                }
                pairs.push(("ok", Json::Bool(false)));
                pairs.push(("error", json::s(message)));
                let _ = writeln!(out, "{}", json::to_string(&json::obj(pairs)));
            } else {
                let _ = writeln!(err, "proofkit: {message}");
            }
            EXIT_FINDINGS
        }
        // A closed pipe (`proofkit list | head -1`) is not an error.
        Err(Failure::Io(e)) if e.kind() == io::ErrorKind::BrokenPipe => EXIT_OK,
        Err(Failure::Io(e)) => {
            let _ = writeln!(err, "proofkit: {e}");
            EXIT_USAGE
        }
    }
}

fn dispatch(args: &[String], stdin: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write, terminal: &Terminal) -> Result<u8, Failure> {
    let mut flags = Flags {
        json: false,
        lines: false,
        raw: false,
        help: false,
        version: false,
        fail_on: Severity::Medium,
        stdin_tty: terminal.stdin_tty,
        as_kind: None,
        only: None,
        format: None,
        no_ignore: false,
        notes: false,
        summary: false,
        show_values: false,
        exclude: Vec::new(),
        disable: Vec::new(),
        scan_option: None,
        root: None,
        end_of_options: false,
    };
    let mut words: Vec<&str> = Vec::new();
    let mut literal = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if literal {
            words.push(arg);
            continue;
        }
        match arg.as_str() {
            "--" => (literal, flags.end_of_options) = (true, true),
            "--json" => flags.json = true,
            "--lines" => flags.lines = true,
            "--raw" => flags.raw = true,
            "--help" | "-h" => flags.help = true,
            "--version" | "-V" => flags.version = true,
            "--fail-on" => match args.next() {
                Some(level) => flags.fail_on = severity(level)?,
                None => return Err(Failure::Usage("--fail-on needs a level: low, medium or high".into())),
            },
            other if other.starts_with("--fail-on=") => flags.fail_on = severity(&other["--fail-on=".len()..])?,
            "--no-ignore" => (flags.no_ignore, flags.scan_option) = (true, flags.scan_option.or(Some("--no-ignore"))),
            "--notes" => (flags.notes, flags.scan_option) = (true, flags.scan_option.or(Some("--notes"))),
            "--show-values" => (flags.show_values, flags.scan_option) = (true, flags.scan_option.or(Some("--show-values"))),
            "--summary" => flags.summary = true,
            other if other.starts_with("--") => {
                // The scan options that take a value: `--as KIND` or `--as=KIND`.
                let (name, attached) = match other.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_string())),
                    None => (other, None),
                };
                let (option, wants) = match name {
                    "--as" => ("--as", "a file kind"),
                    "--only" => ("--only", "file kinds, separated by commas"),
                    "--format" => ("--format", "a format: text, json, github or sarif"),
                    "--exclude" => ("--exclude", "a pattern, as in .gitignore"),
                    "--disable" => ("--disable", "rule ids, separated by commas"),
                    "--root" => ("--root", "a directory"),
                    _ if words == ["sh", "quote"] => {
                        return Err(Failure::Usage(format!("sh quote: '{other}' is not an option of proofkit; to quote words that start with dashes, put -- before them: proofkit sh quote -- {other} ...")));
                    }
                    _ => return Err(Failure::Usage(format!("unknown option '{other}'"))),
                };
                let Some(value) = attached.or_else(|| args.next().cloned()) else {
                    return Err(Failure::Usage(format!("{option} needs {wants}")));
                };
                if option == "--root" {
                    flags.root = Some(value);
                    continue;
                }
                match option {
                    "--as" => flags.as_kind = Some(value),
                    "--format" => flags.format = Some(value),
                    // These add up when they are repeated.
                    "--only" => flags.only = Some(flags.only.take().map_or(value.clone(), |earlier| format!("{earlier},{value}"))),
                    "--exclude" => flags.exclude.push(value),
                    _ => flags.disable.extend(value.split(',').filter(|rule| !rule.is_empty()).map(str::to_string)),
                }
                flags.scan_option = flags.scan_option.or(Some(option));
            }
            // A single dash starts a value (`-5`, `-_8`), not an option.
            _ => {
                words.push(arg);
                // The words of `sh quote` are a command line of their own:
                // from the first of them on nothing is an option of
                // proofkit's, as after env, sudo or xargs. `rm -- -rf` keeps
                // its `--`, and `curl --json` its `--json`.
                literal = words.len() == 3 && words[0] == "sh" && words[1] == "quote";
            }
        }
    }
    if flags.version {
        writeln!(out, "proofkit {}", crate::VERSION)?;
        return Ok(EXIT_OK);
    }
    let Some((&command, rest)) = words.split_first() else {
        if flags.help {
            out.write_all(help().as_bytes())?;
            return Ok(EXIT_OK);
        }
        return Err(Failure::Usage("no command given".into()));
    };
    if flags.help || command == "help" {
        out.write_all(help_for(if command == "help" { rest.first().copied().unwrap_or("") } else { command }).as_bytes())?;
        return Ok(EXIT_OK);
    }
    if let (Some(option), true) = (flags.scan_option, command != "scan") {
        return Err(Failure::Usage(format!("{option} is an option of 'proofkit scan'")));
    }
    if flags.root.is_some() && command != "mcp" {
        return Err(Failure::Usage("--root is an option of 'proofkit mcp'".into()));
    }
    if flags.summary && (command != "mcp" || rest.first() != Some(&"call")) {
        return Err(Failure::Usage("--summary is an option of 'proofkit mcp call'".into()));
    }
    if flags.summary && flags.json {
        return Err(Failure::Usage("--summary and --json cannot be combined".into()));
    }
    match command {
        "mcp" => cmd_mcp(rest, &flags, stdin, out, terminal),
        "check" => cmd_check(rest, &flags, stdin, out, terminal),
        "scan" => cmd_scan(rest, &flags, stdin, out, err, terminal),
        "encode" | "decode" => cmd_codec(command, rest, &flags, stdin, out, terminal),
        "hash" => cmd_hash(rest, &flags, stdin, out),
        "canon" => cmd_canon(rest, &flags, stdin, out),
        "sh" => cmd_sh(rest, &flags, stdin, out, err),
        "explain" => cmd_explain(rest, &flags, out),
        "list" => cmd_list(rest, &flags, out),
        other if tools::find(other).is_some() => Err(Failure::Usage(format!("'{other}' takes its options after its name: proofkit {other} [OPTION...] (proofkit {other} --help)"))),
        other => Err(Failure::Usage(format!("unknown command '{other}'"))),
    }
}

// ---- input -------------------------------------------------------------------

/// The value of a command: the argument, or all of standard input when the
/// argument is missing or `-`. Text commands drop the one line ending that
/// `echo` adds, unless `--raw` is given.
fn value(arg: Option<&str>, stdin: &mut dyn Read, strip_newline: bool, flags: &Flags) -> Result<Vec<u8>, Failure> {
    match arg {
        Some(v) if v != "-" => Ok(v.as_bytes().to_vec()),
        // An explicit "-" means "I will type it"; a missing value at a
        // terminal is far more often a forgotten argument.
        None if flags.stdin_tty => Err(Failure::Usage("no value given (pass it as an argument, pipe it in, or use '-' to type it)".into())),
        _ => {
            let mut data = Vec::new();
            stdin.read_to_end(&mut data)?;
            if strip_newline && data.last() == Some(&b'\n') {
                data.pop();
                if data.last() == Some(&b'\r') {
                    data.pop();
                }
            }
            Ok(data)
        }
    }
}

fn severity(level: &str) -> Result<Severity, Failure> {
    match level {
        "low" => Ok(Severity::Low),
        "medium" => Ok(Severity::Medium),
        "high" => Ok(Severity::High),
        other => Err(Failure::Usage(format!("--fail-on: unknown level '{other}' (low, medium, high)"))),
    }
}

fn text(data: Vec<u8>) -> Result<String, Failure> {
    String::from_utf8(data).map_err(|_| Failure::Input(None, "the input is not valid UTF-8 text".into()))
}

// ---- check -------------------------------------------------------------------

fn cmd_check(rest: &[&str], flags: &Flags, stdin: &mut dyn Read, out: &mut dyn Write, terminal: &Terminal) -> Result<u8, Failure> {
    let Some((&kind, values)) = rest.split_first() else {
        return Err(Failure::Usage(format!("check: which kind? ({})", names(check::KINDS.iter().map(|k| k.name)))));
    };
    if check::find(kind).is_none() {
        return Err(Failure::Usage(format!("check: unknown kind '{kind}' ({})", names(check::KINDS.iter().map(|k| k.name)))));
    }
    let mut inputs: Vec<Vec<u8>> = Vec::new();
    if values.is_empty() || values == ["-"] {
        let data = value(values.first().copied(), stdin, !flags.raw && !flags.lines, flags)?;
        if flags.lines {
            for line in data.split(|&b| b == b'\n') {
                let line = line.strip_suffix(b"\r").unwrap_or(line);
                if !line.is_empty() {
                    inputs.push(line.to_vec());
                }
            }
        } else {
            inputs.push(data);
        }
    } else {
        inputs.extend(values.iter().map(|v| v.as_bytes().to_vec()));
    }

    let mut code = EXIT_OK;
    for (i, input) in inputs.iter().enumerate() {
        let report = match check::check(kind, input) {
            Ok(report) => report,
            // One bad value (binary where text is needed) does not stop a batch.
            Err(message) if flags.json => {
                let object = json::obj(vec![("input", json::s(String::from_utf8_lossy(input))), ("ok", Json::Bool(false)), ("error", json::s(message))]);
                writeln!(out, "{}", json::to_string(&object))?;
                code = EXIT_FINDINGS;
                continue;
            }
            Err(message) => return Err(Failure::Input(None, message)),
        };
        let failed = report.fails(flags.fail_on);
        if failed {
            code = EXIT_FINDINGS;
        }
        if flags.json {
            let mut pairs = vec![("input".to_string(), json::s(report.input.as_str())), ("ok".to_string(), Json::Bool(!failed))];
            if let Json::Object(rest) = report.to_json() {
                pairs.extend(rest.into_iter().filter(|(key, _)| key != "input"));
            }
            writeln!(out, "{}", json::to_string(&Json::Object(pairs)))?;
        } else {
            if i > 0 {
                writeln!(out)?;
            }
            out.write_all(report.render(terminal.color).as_bytes())?;
        }
    }
    Ok(code)
}

// ---- scan --------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Text,
    Json,
    Github,
    Sarif,
}

fn cmd_scan(rest: &[&str], flags: &Flags, stdin: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write, terminal: &Terminal) -> Result<u8, Failure> {
    let kinds = || names(scan::FILE_KINDS.iter().map(|k| k.name));
    let kind_named = |option: &str, name: &str| scan::find(name).ok_or_else(|| Failure::Usage(format!("{option}: unknown file kind '{name}' ({})", kinds())));
    let forced = match &flags.as_kind {
        Some(name) => Some(kind_named("--as", name)?),
        None => None,
    };
    let mut only: Vec<&str> = Vec::new();
    for name in flags.only.iter().flat_map(|list| list.split(',')).filter(|name| !name.is_empty()) {
        only.push(kind_named("--only", name)?.name);
    }
    for pattern in &flags.disable {
        // A rule id, or the start of one and `*`; a typing mistake must not
        // pass for a rule that never fires.
        let of_a_kind = pattern.split_once('/').is_some_and(|(kind, _)| scan::find(kind).is_some());
        if !of_a_kind || !(pattern.ends_with('*') || scan::explain(pattern).is_some()) {
            return Err(Failure::Usage(format!("--disable: '{pattern}' is not a rule of scan ('proofkit list rules' prints them; 'csv/*' is every rule of a kind)")));
        }
    }
    let format = match (flags.json, flags.format.as_deref()) {
        (false, None | Some("text")) => Format::Text,
        (_, None | Some("json")) => Format::Json,
        (false, Some("github")) => Format::Github,
        (false, Some("sarif")) => Format::Sarif,
        (true, Some(other)) => return Err(Failure::Usage(format!("--json and --format {other} cannot be combined"))),
        (false, Some(other)) => return Err(Failure::Usage(format!("--format: unknown format '{other}' (text, json, github, sarif)"))),
    };
    // Notes are part of the result when they can fail the run.
    let least = if flags.notes || flags.fail_on == Severity::Low { Severity::Low } else { Severity::Medium };

    let roots: Vec<&str> = if rest.is_empty() { vec!["."] } else { rest.to_vec() };
    if roots.contains(&"-") && forced.is_none() {
        return Err(Failure::Usage(format!("scan: '-' reads standard input and needs --as KIND ({})", kinds())));
    }
    let paths: Vec<&str> = roots.iter().copied().filter(|root| *root != "-").collect();
    let found = walk::collect(&paths, walk::Options { honor_ignore: !flags.no_ignore, exclude: &flags.exclude, base: None });
    for warning in &found.warnings {
        let _ = writeln!(err, "proofkit: warning: {}", crate::report::visible(warning, 400));
    }

    let mut problems: Vec<(String, String)> = found.errors.iter().map(|(path, error)| (path.clone(), error.to_string())).collect();
    let mut reports: Vec<scan::FileReport> = Vec::new();
    let mut skipped: Vec<scan::Skipped> = Vec::new();
    let mut totals = scan::Totals::default();
    let (mut unknown, mut disabled, mut failed) = (0, 0, false);
    let mut emit = |mut report: scan::FileReport, out: &mut dyn Write| -> io::Result<()> {
        disabled += report.disable(&flags.disable);
        totals.add(&report, least);
        failed |= report.fails(flags.fail_on);
        match format {
            Format::Text => out.write_all(report.render(least, terminal.color).as_bytes()),
            Format::Json => writeln!(out, "{}", json::to_string(&report.to_json(flags.fail_on))),
            Format::Github => out.write_all(report.github(least).as_bytes()),
            Format::Sarif => {
                reports.push(report);
                Ok(())
            }
        }
    };
    // A file that a walk leaves alone is said so in every format.
    let mut skip = |file: scan::Skipped, out: &mut dyn Write| -> io::Result<()> {
        match format {
            Format::Json => writeln!(out, "{}", json::to_string(&file.to_json()))?,
            Format::Github => out.write_all(file.github().as_bytes())?,
            Format::Text | Format::Sarif => {}
        }
        skipped.push(file);
        Ok(())
    };
    if let (Some(kind), true) = (forced, roots.contains(&"-")) {
        let mut content = Vec::new();
        stdin.read_to_end(&mut content)?;
        emit(scan::FileReport::new("<stdin>", kind, &content, flags.show_values), out)?;
    }
    for file in &found.files {
        let kind = match forced.filter(|_| file.named).or_else(|| scan::detect(&file.shown)) {
            Some(kind) => kind,
            None => {
                unknown += usize::from(file.named);
                continue;
            }
        };
        if !only.is_empty() && !only.contains(&kind.name) {
            continue;
        }
        // A file that is named is read whatever its size.
        let limits = (!file.named).then_some("; name the file to check it");
        match scan::read(&file.path, &file.shown, file.size, kind, limits, flags.show_values) {
            Err(error) => problems.push((file.shown.clone(), error.to_string())),
            Ok(scan::Outcome::Skipped(file)) => skip(file, out)?,
            Ok(scan::Outcome::Checked(report)) => emit(report, out)?,
        }
    }

    if format == Format::Sarif {
        writeln!(out, "{}", json::to_string(&scan::sarif(&reports, &skipped, &problems, least)))?;
    }
    for (path, problem) in &problems {
        if format == Format::Json {
            let object = json::obj(vec![("path", json::s(path.as_str())), ("ok", Json::Bool(false)), ("error", json::s(problem.as_str()))]);
            writeln!(out, "{}", json::to_string(&object))?;
        } else {
            let _ = writeln!(err, "proofkit: {}: {problem}", crate::report::visible(path, 200));
        }
    }
    if matches!(format, Format::Text | Format::Github) {
        let shown: usize = totals.shown.iter().sum();
        let mut summary = if totals.checked == 0 {
            "No files to check: scan reads Dockerfile, .env, *.tf, *.toml, *.json, *.csv and git config files, and --as KIND reads a named file as one of them.".to_string()
        } else {
            totals.sentence()
        };
        let files = |count: usize| if count == 1 { "1 file".to_string() } else { format!("{count} files") };
        if disabled > 0 {
            summary.push_str(&format!(" {} of disabled rules left out.", if disabled == 1 { "1 finding".to_string() } else { format!("{disabled} findings") }));
        }
        if unknown > 0 {
            summary.push_str(&format!(" {} of no known kind skipped (--as KIND).", files(unknown)));
        }
        if !skipped.is_empty() {
            let mut listed: Vec<String> = skipped.iter().take(3).map(|file| format!("{}: {}", crate::report::visible(&file.path, 80), file.why)).collect();
            if skipped.len() > listed.len() {
                listed.push("...".to_string());
            }
            summary.push_str(&format!(" {} not read ({}); name a file to check it anyway.", files(skipped.len()), listed.join("; ")));
        }
        if shown > 0 {
            writeln!(out)?;
        }
        out.write_all(wrap(&summary, 0, WIDTH).as_bytes())?;
        if shown > 0 {
            writeln!(out, "What a rule means: proofkit explain <rule>")?;
        }
    }
    Ok(if !problems.is_empty() {
        EXIT_USAGE
    } else if failed {
        EXIT_FINDINGS
    } else {
        EXIT_OK
    })
}

// ---- encode / decode ---------------------------------------------------------

fn cmd_codec(command: &str, rest: &[&str], flags: &Flags, stdin: &mut dyn Read, out: &mut dyn Write, terminal: &Terminal) -> Result<u8, Failure> {
    let Some(&name) = rest.first() else {
        return Err(Failure::Usage(format!("{command}: which codec? ({})", names(codec::CODECS.iter().map(|c| c.name)))));
    };
    if codec::find(name).is_none() {
        return Err(Failure::Usage(format!("{command}: unknown codec '{name}' ({})", names(codec::CODECS.iter().map(|c| c.name)))));
    }
    if rest.len() > 2 {
        return Err(Failure::Usage(format!("{command}: one value at a time (quote it if it contains spaces)")));
    }
    let arg = rest.get(1).copied();
    if command == "encode" {
        let data = value(arg, stdin, false, flags)?;
        let encoded = codec::encode(name, &data).map_err(|e| Failure::Input(None, e))?;
        if flags.json {
            let object = json::obj(vec![("ok", Json::Bool(true)), ("codec", json::s(name)), ("text", json::s(String::from_utf8_lossy(&encoded)))]);
            writeln!(out, "{}", json::to_string(&object))?;
        } else {
            out.write_all(&encoded)?;
            if encoded.last() != Some(&b'\n') {
                out.write_all(b"\n")?;
            }
        }
    } else {
        let encoded = value(arg, stdin, !flags.raw, flags)?;
        let data = codec::decode(name, &encoded).map_err(|e| Failure::Input(Some(String::from_utf8_lossy(&encoded).into_owned()), e))?;
        if flags.json {
            let as_text = match core::str::from_utf8(&data) {
                Ok(t) => json::s(t),
                Err(_) => Json::Null,
            };
            let object = json::obj(vec![
                ("input", json::s(String::from_utf8_lossy(&encoded))),
                ("ok", Json::Bool(true)),
                ("codec", json::s(name)),
                ("bytes", json::n(data.len())),
                ("hex", json::s(codec::hex_lower(&data))),
                ("text", as_text),
            ]);
            writeln!(out, "{}", json::to_string(&object))?;
        } else {
            out.write_all(&data)?;
            if terminal.tty && data.last() != Some(&b'\n') {
                out.write_all(b"\n")?;
            }
        }
    }
    Ok(EXIT_OK)
}

// ---- hash, canon, sh ---------------------------------------------------------

fn cmd_hash(rest: &[&str], flags: &Flags, stdin: &mut dyn Read, out: &mut dyn Write) -> Result<u8, Failure> {
    let all = || names(hash::ALGOS.iter().map(|a| a.name));
    let Some(&name) = rest.first() else {
        return Err(Failure::Usage(format!("hash: which checksum? ({})", all())));
    };
    if !hash::ALGOS.iter().any(|a| a.name == name) {
        return Err(Failure::Usage(format!("hash: unknown checksum '{name}' ({})", all())));
    }
    if rest.len() > 2 {
        return Err(Failure::Usage("hash: one value at a time (quote it if it contains spaces)".into()));
    }
    let data = value(rest.get(1).copied(), stdin, false, flags)?;
    let hex = hash::hash(name, &data).map_err(|e| Failure::Input(None, e))?;
    if flags.json {
        let object = json::obj(vec![("ok", Json::Bool(true)), ("checksum", json::s(name)), ("bytes", json::n(data.len())), ("hex", json::s(hex))]);
        writeln!(out, "{}", json::to_string(&object))?;
    } else {
        writeln!(out, "{hex}")?;
    }
    Ok(EXIT_OK)
}

fn cmd_canon(rest: &[&str], flags: &Flags, stdin: &mut dyn Read, out: &mut dyn Write) -> Result<u8, Failure> {
    let all = || names(canon::FORMS.iter().map(|f| f.name));
    let Some(&name) = rest.first() else {
        return Err(Failure::Usage(format!("canon: which form? ({})", all())));
    };
    if !canon::FORMS.iter().any(|f| f.name == name) {
        return Err(Failure::Usage(format!("canon: unknown form '{name}' ({})", all())));
    }
    if rest.len() > 2 {
        return Err(Failure::Usage("canon: one value at a time (quote it if it contains spaces)".into()));
    }
    let input = text(value(rest.get(1).copied(), stdin, !flags.raw, flags)?)?;
    let canonical = canon::canonicalize(name, &input).map_err(|e| Failure::Input(Some(input.clone()), e))?;
    if flags.json {
        let object = json::obj(vec![
            ("input", json::s(input.as_str())),
            ("ok", Json::Bool(true)),
            ("form", json::s(name)),
            ("canonical", json::s(canonical.as_str())),
            ("changed", Json::Bool(canonical != input)),
        ]);
        writeln!(out, "{}", json::to_string(&object))?;
    } else {
        writeln!(out, "{canonical}")?;
    }
    Ok(EXIT_OK)
}

fn cmd_sh(rest: &[&str], flags: &Flags, stdin: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write) -> Result<u8, Failure> {
    match rest.split_first() {
        Some((&"split", args)) => {
            if args.len() > 1 {
                return Err(Failure::Usage("sh split: pass the command line as one quoted argument, or on standard input".into()));
            }
            let mut line = text(value(args.first().copied(), stdin, false, flags)?)?;
            // Only the line feed that `echo` adds is dropped here: a carriage
            // return before it is one more character of the last word to a shell.
            if matches!(args, [] | ["-"]) && !flags.raw && line.ends_with('\n') {
                line.pop();
            }
            let commands = shell::commands(&line).map_err(|e| Failure::Input(Some(line.clone()), format!("sh split: {e}")))?;
            if flags.json {
                let listed = |words: &[String]| json::arr(words.iter().map(|word| json::s(word.as_str())).collect());
                let mut pairs = vec![("input", json::s(line.as_str())), ("ok", Json::Bool(true)), ("words", listed(&commands.concat()))];
                if commands.len() > 1 {
                    pairs.push(("commands", json::arr(commands.iter().map(|words| listed(words)).collect())));
                }
                writeln!(out, "{}", json::to_string(&json::obj(pairs)))?;
            } else {
                for word in commands.iter().flatten() {
                    writeln!(out, "{word}")?;
                }
                if commands.len() > 1 {
                    let _ = writeln!(err, "proofkit: warning: sh split: a line break outside quotes ends a command: a shell reads {} commands here (--json shows them apart)", commands.len());
                }
            }
            Ok(EXIT_OK)
        }
        Some((&"quote", args)) => {
            // No words: one word on standard input. After `--` no words are
            // no words (`sh quote -- "$@"` in a script that was given none),
            // and the line is empty.
            let words: Vec<String> = if args.is_empty() && !flags.end_of_options { vec![text(value(None, stdin, !flags.raw, flags)?)?] } else { args.iter().map(|a| a.to_string()).collect() };
            let line = shell::join(&words).map_err(|e| Failure::Input(None, format!("sh quote: {e}")))?;
            if flags.json {
                let object = json::obj(vec![("ok", Json::Bool(true)), ("line", json::s(line))]);
                writeln!(out, "{}", json::to_string(&object))?;
            } else {
                writeln!(out, "{line}")?;
            }
            Ok(EXIT_OK)
        }
        _ => Err(Failure::Usage("sh: 'sh split [LINE]' or 'sh quote [WORD...]'".into())),
    }
}

// ---- mcp ---------------------------------------------------------------------

fn cmd_mcp(rest: &[&str], flags: &Flags, stdin: &mut dyn Read, out: &mut dyn Write, terminal: &Terminal) -> Result<u8, Failure> {
    let root = flags.root.as_deref().or(terminal.project_dir.as_deref()).unwrap_or(".");
    let mut server = mcp::server(std::path::Path::new(root)).map_err(|error| Failure::Usage(format!("mcp: the root {}: {error}", crate::report::visible(root, 200))))?;
    match rest {
        // Serve until the client closes standard input.
        [] => {
            if flags.stdin_tty {
                return Err(Failure::Usage("mcp: this is a server for an MCP client to start (it reads JSON-RPC on standard input); 'proofkit mcp --help' shows how to add it to one, 'proofkit mcp call TOOL JSON' runs one tool".into()));
            }
            server.serve(io::BufReader::new(stdin), out)?;
            Ok(EXIT_OK)
        }
        ["tools"] => {
            let definitions = server.tool_definitions();
            if flags.json {
                writeln!(out, "{}", json::to_string(&definitions))?;
            } else {
                let rows = server.tools().iter().map(|tool| (tool.name.clone(), tool.title.clone()));
                out.write_all(table(rows).as_bytes())?;
            }
            Ok(EXIT_OK)
        }
        ["call", tool, arguments @ ..] if arguments.len() <= 1 => {
            let arguments = String::from_utf8(value(arguments.first().copied(), stdin, true, flags)?).map_err(|_| Failure::Usage("mcp call: the arguments are not UTF-8 text".into()))?;
            let Some(arguments) = json::parse(&arguments).filter(|parsed| matches!(parsed, Json::Object(_))) else {
                return Err(Failure::Usage("mcp call: the arguments must be one JSON object, for example '{\"kind\":\"int\",\"value\":\"010\"}'".into()));
            };
            let Ok(result) = server.call(tool, &arguments) else {
                return Err(Failure::Usage(format!("mcp call: no tool '{}' ({})", crate::report::visible(tool, 100), names(server.tools().iter().map(|tool| tool.name.as_str())))));
            };
            // What a client hands to the model: the sentence, then the data.
            if flags.summary {
                writeln!(out, "{}", result.summary)?;
            } else if flags.json {
                let mut pairs = vec![("isError", Json::Bool(result.is_error)), ("summary", json::s(result.summary.as_str()))];
                if let Some(structured) = result.structured {
                    pairs.push(("structuredContent", structured));
                }
                writeln!(out, "{}", json::to_string(&json::obj(pairs)))?;
            } else {
                out.write_all(wrap(&result.summary, 0, WIDTH).as_bytes())?;
                if let Some(structured) = &result.structured {
                    writeln!(out, "{}", json::to_string_pretty(structured))?;
                }
            }
            Ok(if result.is_error { EXIT_FINDINGS } else { EXIT_OK })
        }
        _ => Err(Failure::Usage("mcp: 'proofkit mcp' serves, 'proofkit mcp tools' lists the tools, 'proofkit mcp call TOOL [JSON]' runs one".into())),
    }
}

// ---- explain, list -----------------------------------------------------------

fn cmd_explain(rest: &[&str], flags: &Flags, out: &mut dyn Write) -> Result<u8, Failure> {
    let Some(&id) = rest.first() else {
        return Err(Failure::Usage("explain: which rule? ('proofkit list rules' prints them)".into()));
    };
    let Some(rule) = scan::explain(id) else {
        let prefix = format!("{}/", id.split('/').next().unwrap_or(""));
        let nearby: Vec<String> = scan::all_rules().into_iter().filter(|r| r.id.starts_with(&prefix)).map(|r| r.id).collect();
        let hint = if nearby.is_empty() { "'proofkit list rules' prints every rule".to_string() } else { format!("rules for {}: {}", prefix.trim_end_matches('/'), nearby.join(", ")) };
        return Err(Failure::Usage(format!("explain: no rule '{id}' ({hint})")));
    };
    if flags.json {
        writeln!(out, "{}", json::to_string(&rule.to_json()))?;
    } else {
        // A file rule has the severity of the finding it is reported with.
        let severity = rule.severity.map(|s| s.as_str()).unwrap_or("severity depends on the finding");
        writeln!(out, "{}  ({severity})", rule.id)?;
        out.write_all(wrap(&rule.title, 0, WIDTH).as_bytes())?;
        writeln!(out)?;
        out.write_all(wrap(&rule.detail, 2, WIDTH).as_bytes())?;
    }
    Ok(EXIT_OK)
}

fn cmd_list(rest: &[&str], flags: &Flags, out: &mut dyn Write) -> Result<u8, Failure> {
    let section = rest.first().copied().unwrap_or("");
    if !matches!(section, "" | "kinds" | "files" | "codecs" | "checksums" | "forms" | "rules" | "tools") {
        return Err(Failure::Usage(format!("list: unknown section '{section}' (kinds, files, forms, codecs, checksums, rules, tools)")));
    }
    let wanted = |name: &str| section.is_empty() && name != "rules" || section == name;
    if flags.json {
        let mut pairs: Vec<(&str, Json)> = Vec::new();
        let named = |name: &str, about: &str| json::obj(vec![("name", json::s(name)), ("about", json::s(about))]);
        if wanted("kinds") {
            let kinds = check::KINDS.iter().map(|k| json::obj(vec![("name", json::s(k.name)), ("about", json::s(k.about)), ("readers", json::s(k.readers)), ("example", json::s(k.example))])).collect();
            pairs.push(("kinds", json::arr(kinds)));
        }
        if wanted("files") {
            let files = scan::FILE_KINDS.iter().map(|k| json::obj(vec![("name", json::s(k.name)), ("files", json::s(k.files)), ("about", json::s(k.about)), ("readers", json::s(k.readers))])).collect();
            pairs.push(("files", json::arr(files)));
        }
        if wanted("codecs") {
            pairs.push(("codecs", json::arr(codec::CODECS.iter().map(|c| named(c.name, c.about)).collect())));
        }
        if wanted("checksums") {
            pairs.push(("checksums", json::arr(hash::ALGOS.iter().map(|a| named(a.name, a.about)).collect())));
        }
        if wanted("forms") {
            pairs.push(("forms", json::arr(canon::FORMS.iter().map(|f| named(f.name, f.about)).collect())));
        }
        if wanted("rules") {
            pairs.push(("rules", json::arr(scan::all_rules().iter().map(scan::Explanation::to_json).collect())));
        }
        if wanted("tools") {
            let listed = tools::TOOLS.iter().map(|t| json::obj(vec![("name", json::s(t.name)), ("group", json::s(t.group)), ("about", json::s(t.about)), ("crate", json::s(t.krate))])).collect();
            pairs.push(("tools", json::arr(listed)));
        }
        writeln!(out, "{}", json::to_string(&json::obj(pairs)))?;
        return Ok(EXIT_OK);
    }
    let mut text = String::new();
    if wanted("kinds") {
        text.push_str("KINDS  proofkit check <kind> [VALUE]\n");
        text.push_str(&table(check::KINDS.iter().map(|k| (k.name.to_string(), k.about.to_string()))));
    }
    if wanted("files") {
        text.push_str("\nFILES  proofkit scan [PATH...]\n");
        text.push_str(&table(scan::FILE_KINDS.iter().map(|k| (k.name.to_string(), format!("{}: {}", k.files, k.about)))));
    }
    if wanted("forms") {
        text.push_str("\nFORMS  proofkit canon <form> [TEXT]\n");
        text.push_str(&table(canon::FORMS.iter().map(|f| (f.name.to_string(), f.about.to_string()))));
    }
    if wanted("codecs") {
        text.push_str("\nCODECS  proofkit encode|decode <codec> [VALUE]\n");
        text.push_str(&table(codec::CODECS.iter().map(|c| (c.name.to_string(), c.about.to_string()))));
    }
    if wanted("checksums") {
        text.push_str("\nCHECKSUMS  proofkit hash <checksum> [DATA]\n");
        text.push_str(&table(hash::ALGOS.iter().map(|a| (a.name.to_string(), a.about.to_string()))));
    }
    if wanted("rules") {
        text.push_str("\nRULES  proofkit explain <rule>\n");
        text.push_str(&table(rules::RULES.iter().map(|r| (r.id.to_string(), format!("[{}] {}", r.severity.as_str(), r.title)))));
        text.push_str("\nFILE RULES  reported by proofkit scan; the severity depends on the finding\n");
        text.push_str(&table(scan::rule_texts().into_iter()));
    }
    if wanted("tools") {
        text.push_str("\nTOOLS  proofkit <tool> [ARGS...]\n");
        text.push_str(&tool_table());
    }
    out.write_all(text.trim_start_matches('\n').as_bytes())?;
    Ok(EXIT_OK)
}

// ---- help --------------------------------------------------------------------

fn names<'a>(items: impl Iterator<Item = &'a str>) -> String {
    items.collect::<Vec<_>>().join(", ")
}

/// Two columns, the first padded to its widest entry.
/// [`table`] with the second column wrapped, so that no line is longer than
/// `width` columns.
fn table_within(rows: impl Iterator<Item = (String, String)>, width: usize) -> String {
    let rows: Vec<(String, String)> = rows.collect();
    let name_width = rows.iter().map(|(name, _)| name.chars().count()).max().unwrap_or(0);
    let indent = 2 + name_width + 2;
    let mut out = String::new();
    for (name, about) in rows {
        out.push_str(&format!("  {name}{}  ", " ".repeat(name_width - name.chars().count())));
        out.push_str(&wrap(&about, indent, width)[indent..]);
    }
    out
}

fn table(rows: impl Iterator<Item = (String, String)>) -> String {
    let rows: Vec<(String, String)> = rows.collect();
    let width = rows.iter().map(|(name, _)| name.chars().count()).max().unwrap_or(0);
    let mut out = String::new();
    for (name, about) in rows {
        out.push_str(&format!("  {name}{}  {about}\n", " ".repeat(width - name.chars().count())));
    }
    out
}

/// The top-level help.
pub fn help() -> String {
    let mut text = format!(
        "proofkit {} - find input that different programs read differently

A URL the browser sends to one host while the server-side check reads another.
A base64 token two services decode to different bytes. A USER line that the
Dockerfile scanner counts and docker build never runs. proofkit shows who
reads what, explains why it matters, and gives the one spelling every reader
agrees on.

USAGE
  proofkit scan [PATH...]            the files of a repository: who reads them how
  proofkit check <kind> [VALUE...]   who reads this value how
  proofkit canon <form> [TEXT]       the one canonical spelling
  proofkit encode <codec> [DATA]     strict, reference-exact codecs
  proofkit decode <codec> [TEXT]
  proofkit hash <checksum> [DATA]    CRC-32, CRC-32C, Adler-32, CRC-64, FNV
  proofkit sh split [LINE]           shell words, as a POSIX shell reads them
  proofkit sh quote [WORD...]
  proofkit explain <rule>            what a finding means and why it matters
  proofkit list [SECTION]            kinds, files, forms, codecs, checksums, rules,
                                     tools
  proofkit mcp                       the checks and the devfacts tools as one MCP
                                     server, for a coding assistant to call
  proofkit <tool> [ARGS...]          a developer tool of the workspace (below):
                                     proofkit globdiff, proofkit lockdiff, ...

  The value comes from the argument, or from standard input when the argument
  is missing or \"-\". Put \"--\" before a value that starts with two dashes.

KINDS
",
        crate::VERSION
    );
    text.push_str(&table(check::KINDS.iter().map(|k| (k.name.to_string(), k.about.to_string()))));
    text.push_str("\nFILE KINDS (proofkit scan)\n");
    text.push_str(&table(scan::FILE_KINDS.iter().map(|k| (k.name.to_string(), k.about.to_string()))));
    text.push_str("\nTOOLS  proofkit <tool> --help shows the options of each\n");
    text.push_str(&tool_table());
    text.push_str(
        "
OPTIONS
  --json            machine-readable output, one JSON object per line
  --fail-on LEVEL   check, scan: exit 1 for findings of this severity or worse:
                    low, medium (default) or high
  --lines           check: every line of standard input is a separate value
  --raw             keep the final newline of standard input in the value
  -h, --help        this text; after a command, help for that command
  -V, --version     the version

  scan and mcp have options of their own: proofkit scan --help, proofkit mcp --help.
  A tool takes its own options, after its name: proofkit globdiff --help.

EXIT STATUS
  0  every reader agrees
  1  readers disagree, or the input is rejected
  2  usage or I/O error
  A tool exits as its own binary does (CLI.md).

EXAMPLES
  proofkit scan
  proofkit check url 'http://127.0.0.1:80\\@example.com/'
  proofkit check base64 'aGk=aGk='
  echo '{\"id\": 9007199254740993}' | proofkit check json
  proofkit check int --lines < numbers.txt
  proofkit canon json '{\"b\": 1, \"a\": 2}'
  proofkit sh quote rm -rf 'my file; reboot'
  proofkit globdiff '*.js' src/app.js
  proofkit lockdiff --git origin/main package-lock.json
",
    );
    text
}

/// The tools, by group, as the help lists them.
fn tool_table() -> String {
    let mut text = String::new();
    let mut group = "";
    let width = tools::TOOLS.iter().map(|tool| tool.name.len()).max().unwrap_or(0);
    for tool in tools::TOOLS {
        if tool.group != group {
            group = tool.group;
            text.push_str(&format!("  {group}\n"));
        }
        text.push_str(&format!("    {}{}  {}\n", tool.name, " ".repeat(width - tool.name.len()), tool.about));
    }
    text
}

/// Help for one command; the top-level help when there is none.
fn help_for(command: &str) -> String {
    let example = |kind: &check::Kind| format!("proofkit check {} {}", kind.name, shell::quote(kind.example).unwrap_or_default());
    match command {
        "check" => {
            let mut text = String::from(
                "proofkit check <kind> [VALUE...]

Reads each value the way real parsers do and reports whether they agree.

  OK           every reader accepts it and reads the same thing
  DIVERGENT    readers disagree: different values, or some accept what others reject
  REJECTED     not valid input of this kind; nothing to disagree about
  NOT CHECKED  readers may accept it and it is beyond what proofkit reads (JSON
               that is not UTF-8, an email address over 1,024 bytes): nothing
               was compared

Low-severity findings on an OK verdict are notes: they do not change the exit
status unless --fail-on low is given. --fail-on high lets medium findings pass.
REJECTED and NOT CHECKED fail at every level.

KINDS (and the readers behind each)
",
            );
            for kind in check::KINDS {
                text.push_str(&format!("  {}\n      {}\n", kind.name, kind.about));
                text.push_str(&wrap(&format!("readers: {}", kind.readers), 6, WIDTH));
                text.push_str(&format!("      try: {}\n", example(kind)));
            }
            text.push_str("\nOPTIONS\n  --json  --lines  --fail-on LEVEL  --raw   (see 'proofkit --help')\n");
            text
        }
        "encode" | "decode" => format!(
            "proofkit encode <codec> [DATA]\nproofkit decode <codec> [TEXT]\n\nEncoding matches the reference implementation byte for byte. Decoding is\nstrict: only the canonical spelling is accepted, so two different texts never\ndecode to the same bytes. With --json, decode reports the bytes as hex and,\nwhen they are UTF-8, as text.\n\nCODECS\n{}",
            table(codec::CODECS.iter().map(|c| (c.name.to_string(), c.about.to_string())))
        ),
        "hash" => format!(
            "proofkit hash <checksum> [DATA]\n\nNon-cryptographic checksums, bit-exact against zlib and Go. They detect\naccidental corruption; they do not resist deliberate collisions.\n\nCHECKSUMS\n{}",
            table(hash::ALGOS.iter().map(|a| (a.name.to_string(), a.about.to_string())))
        ),
        "canon" => format!(
            "proofkit canon <form> [TEXT]\n\nPrints the one canonical spelling of a value, so text can be compared,\nsigned, cached or de-duplicated safely. Exit 1 when the input is not a valid\nvalue of that form.\n\nFORMS\n{}",
            table(canon::FORMS.iter().map(|f| (f.name.to_string(), f.about.to_string())))
        ),
        "sh" => "proofkit sh split [LINE]
proofkit sh quote [--] [WORD...]

split prints the words a POSIX shell would pass to a program, one per line
(a JSON array with --json). It reads quotes, backslashes, blanks and line
breaks as sh does, and nothing else: variables, $(...), ~, globs, operators
such as ; and |, # comments and $'...' stay as they are written.
A line break outside quotes ends a command. The words of a line with more
than one come with a warning, and --json adds `commands`, the words of each.

quote turns words into one command line that sh, bash, zsh, ksh and mksh
split back into exactly those words: the first as the name of the command,
the others as its arguments. From the first word on, everything is a word:
`--`, `--json` and `--help` too. Options of proofkit go before the first
word, and `--` goes before a first word that starts with two dashes; write
it whenever the words come from somewhere else.

Quoting is Python's shlex.quote, and single quotes around the words that
shlex.quote leaves bare and a shell does not read as themselves: a word that
starts with `=` (zsh puts the path of a command there), and a first word
that is an assignment (A=b), a reserved word (if, time) or a job (%1), or
that starts with - or + (sh -c takes it for an option of its own).
Two things quotes cannot do. bash takes a first word that starts with % for
a job in quotes too: put env in front of it. And the name of an alias is left
to the shell that has the alias. A word that holds a NUL character is
refused: no argument can hold one.

  proofkit sh quote rm -rf 'my file; reboot'
  proofkit sh quote -- \"$program\" \"$@\"
  proofkit sh split \"git commit -m 'fix: it'\\\"'\\\"'s done'\"
"
            .to_string(),
        "scan" => {
            let mut text = String::from(
                "proofkit scan [PATH...]

Checks files the way 'check' checks a value. A Dockerfile, a .env file or a
Terraform file is input too: the build tool, the loader and the security
scanner each read it with a parser of their own. Without a path, scan checks
the current directory.

  high    readers accept the file and read different things from it
  medium  some readers accept what others reject, or the file could not be
          compared (rules named not-checked)
  low     a note: nothing here reads the file two ways (shown with --notes)

A directory is walked the way git sees it: every committed file, and every
other file that .gitignore does not leave out. .git is not entered and
symbolic links are not followed. A file that is named is always checked.
Values are not printed: a finding names the key, the row and the lengths.

FILE KINDS (and the readers behind each)
",
            );
            for kind in scan::FILE_KINDS {
                text.push_str(&format!("  {}\n      {}\n      in: {}\n", kind.name, kind.about, kind.files));
                text.push_str(&wrap(&format!("readers: {}", kind.readers), 6, WIDTH));
            }
            text.push_str(
                "
OPTIONS
  --as KIND          read the named files, or '-' (standard input), as KIND
  --only KINDS       check only these kinds (separated by commas)
  --exclude PATTERN  leave out what this pattern matches under a directory;
                     the syntax of .gitignore; may be repeated
  --disable RULES    leave out the findings of these rules (separated by
                     commas; 'csv/*' is every rule of a kind)
  --no-ignore        also check the files that .gitignore leaves out
  --notes            show low-severity notes
  --show-values      let findings quote values from the files; without it a
                     .env value or a CSV cell never reaches the report
  --fail-on LEVEL    exit 1 for findings of this severity or worse:
                     low, medium (default) or high
  --format FORMAT    text (default); json, one object per file; github,
                     annotations for a GitHub Actions log; sarif, one
                     SARIF 2.1.0 log for code scanning
  --json             the same as --format json

EXIT STATUS
  0  no finding at or above the --fail-on level
  1  at least one
  2  usage error, or a path that could not be read

EXAMPLES
  proofkit scan
  proofkit scan --fail-on high infra/ Dockerfile
  proofkit scan --exclude 'tests/fixtures/' --disable 'csv/*'
  proofkit scan --format github .
  proofkit scan --format sarif . > proofkit.sarif
  git show HEAD:Dockerfile | proofkit scan --as dockerfile -
",
            );
            text
        }
        "mcp" => {
            let mut text = String::from(
                "proofkit mcp [--root DIR]
proofkit mcp tools
proofkit mcp call [--json | --summary] TOOL [JSON]

Serves the checks to a coding assistant over the Model Context Protocol, on
standard input and output, so that it asks how parsers read something
instead of guessing. The same server carries the devfacts tools, which
answer what git, GitHub, EditorConfig, robots.txt readers, cron schedulers,
npm, pip, Kubernetes, browsers and date libraries do and how long a text is
in each unit, so one server covers both. Two more tools find the credentials
in a text, tell a real one from a documentation example by its checksum, and
return the text without them.

TOOLS
",
            );
            if let Ok(server) = mcp::server(std::path::Path::new(".")) {
                text.push_str(&table_within(server.tools().iter().map(|tool| (tool.name.clone(), tool.title.clone())), 80));
            }
            text.push_str(
                "
WHAT THE SERVER CAN TOUCH
  scan_files checks files below one directory, the root, and refuses a path
  that leads out of it; the devfacts tools that read the project (gitignore,
  CODEOWNERS, EditorConfig, robots.txt, lockfiles) do the same, and a call
  may name another root. No tool writes a file or opens a connection; the one
  program a tool runs is git, read-only, when lockfile_diff reads a lockfile
  at a revision. Values from .env, CSV and JSON files on disk are never part
  of a scan_files result. find_secrets and mask_secrets read the text of the
  call and nothing else, and no result of theirs carries a secret they found.
  devfacts tools that write files (patch_apply) are not part of this server;
  `devfacts mcp` serves them.

  The root is --root DIR; without it, the project directory that the client
  names (Claude Code sets CLAUDE_PROJECT_DIR); without that, the directory
  the server is started in.

ADD IT TO A CLIENT
  Claude Code
      claude mcp add proofkit -- proofkit mcp
  a project's .mcp.json (Claude Code and others)
      {\"mcpServers\": {\"proofkit\": {\"command\": \"proofkit\", \"args\": [\"mcp\"]}}}
  VS Code, .vscode/mcp.json
      {\"servers\": {\"proofkit\": {\"type\": \"stdio\", \"command\": \"proofkit\",
       \"args\": [\"mcp\"]}}}

WITHOUT A CLIENT
  proofkit mcp tools            the tools; with --json their definitions, as
                                the server sends them
  proofkit mcp call TOOL JSON   one call, and what the assistant would get: a
                                sentence, then the data (--json: on one line;
                                --summary: the sentence alone, unwrapped).
                                Exit status 1 when the tool reports an error.

EXAMPLES
  proofkit mcp call check_value '{\"kind\":\"int\",\"value\":\"010\"}'
  proofkit mcp call scan_files '{\"only\":[\"env\",\"dockerfile\"]}'
  proofkit mcp call explain_rule '{\"rule\":\"env/*\"}'
  proofkit mcp call find_secrets '{\"text\":\"postgres://app:s3cr3t-Pa55word@db\"}'
  proofkit mcp call gitignore_check '{\"paths\":[\"build/keep.txt\"]}'
  proofkit mcp call cron_schedule '{\"expression\":\"0 0 1 * MON\"}'

The server speaks MCP 2026-07-28 and, for older clients, the initialize
handshake of 2024-11-05 to 2025-11-25.
",
            );
            text
        }
        "explain" => "proofkit explain <rule>\n\nDescribes one rule: what was found, who reads it how, and why it matters.\n'proofkit list rules' prints every rule id.\n".to_string(),
        "list" => "proofkit list [kinds|files|forms|codecs|checksums|rules|tools]\n\nPrints what proofkit knows. Without a section: everything except the rules.\n".to_string(),
        name => match tools::find(name) {
            Some(tool) => format!("proofkit {name}: {}\n\nThe options are {name}'s own: proofkit {name} --help lists them.\n", tool.about),
            None => help(),
        },
    }
}

/// Worst severity among a report's findings, for callers that gate on it.
pub fn worst(report: &Report) -> Option<Severity> {
    report.worst()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str], stdin: &str) -> (u8, String, String) {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, &mut stdin.as_bytes(), &mut out, &mut err, &Terminal { stdin_tty: false, tty: false, color: false, project_dir: None });
        (code, String::from_utf8_lossy(&out).into_owned(), String::from_utf8(err).unwrap())
    }

    #[test]
    fn exit_status_follows_the_verdict() {
        assert_eq!(cli(&["check", "hex", "deadbeef"], "").0, EXIT_OK);
        assert_eq!(cli(&["check", "hex", "dead beef"], "").0, EXIT_FINDINGS);
        assert_eq!(cli(&["check", "hex", "zz"], "").0, EXIT_FINDINGS);
        assert_eq!(cli(&["check", "nope", "x"], "").0, EXIT_USAGE);
        assert_eq!(cli(&["frobnicate"], "").0, EXIT_USAGE);
        assert_eq!(cli(&["check", "hex", "--frob"], "").0, EXIT_USAGE);
        assert_eq!(cli(&[], "").0, EXIT_USAGE);
    }

    #[test]
    fn fail_on_moves_the_threshold() {
        // Notes only: low findings on a consistent verdict.
        assert_eq!(cli(&["check", "image", "nginx"], "").0, EXIT_OK);
        assert_eq!(cli(&["check", "image", "nginx", "--fail-on", "low"], "").0, EXIT_FINDINGS);
        // A medium disagreement.
        assert_eq!(cli(&["check", "image", "repo:tag@sha256:0000000000000000000000000000000000000000000000000000000000000000"], "").0, EXIT_FINDINGS);
        assert_eq!(cli(&["check", "image", "--fail-on=high", "repo:tag@sha256:0000000000000000000000000000000000000000000000000000000000000000"], "").0, EXIT_OK);
        // A high one fails at every level; so does rejected input.
        assert_eq!(cli(&["check", "hex", "dead beef", "--fail-on", "high"], "").0, EXIT_FINDINGS);
        assert_eq!(cli(&["check", "hex", "zz", "--fail-on", "high"], "").0, EXIT_FINDINGS);
        // And input that was not checked: its finding is medium, and what
        // was not compared still does not pass.
        let long = format!("{}@example.org", "a".repeat(1_100));
        let (code, out, _) = cli(&["check", "email", "--json", "--fail-on", "high"], &long);
        assert_eq!(code, EXIT_FINDINGS);
        assert!(out.contains("\"ok\":false,\"kind\":\"email\",\"verdict\":\"not-checked\"") && out.contains("\"rule\":\"email/not-checked\",\"severity\":\"medium\""), "{out}");
        let (code, out, _) = cli(&["check", "email"], &long);
        assert_eq!(code, EXIT_FINDINGS);
        assert!(out.starts_with("NOT CHECKED  email  aaaa") && out.contains("\n    medium  email/not-checked\n            not checked: longer than 1024 bytes\n"), "{out}");
        // JSON of any depth is compared. Past the depth that Go, Python and
        // JavaScript all read, some of them refuse it: a medium finding.
        let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
        assert_eq!(cli(&["check", "json", "--fail-on", "high"], &deep).0, EXIT_OK);
        let (code, out, _) = cli(&["check", "json"], &deep);
        assert_eq!(code, EXIT_FINDINGS);
        assert!(out.starts_with("DIVERGENT  json  [[[[") && out.contains("\n    medium  json/deep-nesting\n            nested 10,000 levels deep, past the 9,998 that"), "{out}");
        let shallower = format!("{}{}", "[".repeat(200), "]".repeat(200));
        assert_eq!(cli(&["check", "json", "--fail-on", "low"], &shallower).0, EXIT_OK);
        assert_eq!(cli(&["check", "hex", "aa", "--fail-on", "never"], "").0, EXIT_USAGE);
        assert_eq!(cli(&["check", "hex", "aa", "--fail-on"], "").0, EXIT_USAGE);
    }

    #[test]
    fn a_missing_value_at_a_terminal_is_a_usage_error() {
        let args = ["check".to_string(), "hex".to_string()];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let terminal = Terminal { stdin_tty: true, tty: true, color: false, project_dir: None };
        assert_eq!(run(&args, &mut "ignored".as_bytes(), &mut out, &mut err, &terminal), EXIT_USAGE);
        assert!(String::from_utf8(err).unwrap().contains("no value given"));
        // "-" asks for standard input explicitly.
        let args = ["check".to_string(), "hex".to_string(), "-".to_string()];
        assert_eq!(run(&args, &mut "aa\n".as_bytes(), &mut Vec::new(), &mut Vec::new(), &terminal), EXIT_OK);
    }

    #[test]
    fn json_mode_reports_input_failures_as_objects() {
        let (code, out, err) = cli(&["decode", "base64", "aGk", "--json"], "");
        assert_eq!(code, EXIT_FINDINGS);
        assert!(err.is_empty());
        let value = json::parse(out.trim_end()).unwrap();
        assert_eq!(json::as_str(json::get(&value, "input").unwrap()), Some("aGk"));
        assert_eq!(json::as_bool(json::get(&value, "ok").unwrap()), Some(false));
        assert!(json::as_str(json::get(&value, "error").unwrap()).unwrap().contains("base64"));
        // Usage errors stay on standard error.
        let (code, out, err) = cli(&["decode", "rot13", "x", "--json"], "");
        assert_eq!((code, out.as_str()), (EXIT_USAGE, ""));
        assert!(err.contains("Try 'proofkit --help'."));
    }

    #[test]
    fn standard_input_loses_the_newline_echo_adds() {
        assert_eq!(cli(&["check", "hex"], "deadbeef\n").0, EXIT_OK);
        assert_eq!(cli(&["check", "hex", "-"], "deadbeef\r\n").0, EXIT_OK);
        assert_eq!(cli(&["check", "hex", "--raw"], "deadbeef\n").0, EXIT_FINDINGS);
    }

    #[test]
    fn lines_checks_each_line() {
        let (code, out, _) = cli(&["check", "int", "--lines", "--json"], "1\n010\n\n3\n");
        assert_eq!(code, EXIT_FINDINGS);
        let verdicts: Vec<String> = out.lines().map(|l| json::as_str(json::get(&json::parse(l).unwrap(), "verdict").unwrap()).unwrap().to_string()).collect();
        assert_eq!(verdicts, ["consistent", "divergent", "consistent"]);
    }

    #[test]
    fn several_values_on_the_command_line() {
        let (code, out, _) = cli(&["check", "version", "1.2.3", "1.2.3-1"], "");
        assert_eq!(code, EXIT_FINDINGS);
        assert!(out.starts_with("OK  version  1.2.3\n"), "{out}");
        assert!(out.contains("\n\nDIVERGENT  version  1.2.3-1\n"), "{out}");
    }

    #[test]
    fn a_value_may_start_with_a_dash() {
        assert_eq!(cli(&["check", "int", "-5"], "").0, EXIT_OK);
        assert_eq!(cli(&["decode", "base64url", "-_-_"], "").0, EXIT_OK);
        assert_eq!(cli(&["decode", "base64url", "-_8", "--json"], "").1, "{\"input\":\"-_8\",\"ok\":true,\"codec\":\"base64url\",\"bytes\":2,\"hex\":\"fbff\",\"text\":null}\n");
        assert_eq!(cli(&["sh", "quote", "--", "--force", "a b"], "").1, "'--force' 'a b'\n");
        // From the first word on, nothing is an option of proofkit's.
        assert_eq!(cli(&["sh", "quote", "rm", "--", "-rf"], "").1, "rm -- -rf\n");
        assert_eq!(cli(&["sh", "quote", "curl", "--json", "{}", "--help", "--fail-on", "x", "--nonsense"], "").1, "curl --json '{}' --help --fail-on x --nonsense\n");
        assert_eq!(cli(&["sh", "quote", "--", "--", "--json"], "").1, "'--' --json\n");
        assert_eq!(cli(&["sh", "quote", "-x", "--json"], "").1, "'-x' --json\n");
        // Its own options stand before the first word.
        assert_eq!(cli(&["sh", "quote", "--json", "ls", "--json"], "").1, "{\"ok\":true,\"line\":\"ls --json\"}\n");
        assert_eq!(cli(&["--json", "sh", "quote", "--", "--json"], "").1, "{\"ok\":true,\"line\":\"'--json'\"}\n");
        assert_eq!(cli(&["sh", "quote", "--help"], "").0, EXIT_OK);
        let (code, _, err) = cli(&["sh", "quote", "--force", "x"], "");
        assert_eq!(code, EXIT_USAGE);
        assert!(err.contains("put -- before them: proofkit sh quote -- --force"), "{err}");
        // Elsewhere options are still read wherever they stand.
        assert_eq!(cli(&["sh", "split", "a b", "--json"], "").1, "{\"input\":\"a b\",\"ok\":true,\"words\":[\"a\",\"b\"]}\n");
        // No words is standard input; no words after `--` is an empty line.
        assert_eq!(cli(&["sh", "quote"], "a b\n").1, "'a b'\n");
        assert_eq!(cli(&["sh", "quote", "--"], "a b\n").1, "\n");
        // Words a shell would not read as themselves although no character needs quoting.
        assert_eq!(cli(&["sh", "quote", "--", "printf", "%s", "=ls"], "").1, "printf %s '=ls'\n");
        assert_eq!(cli(&["sh", "quote", "PATH=/tmp", "ls", "PATH=/tmp"], "").1, "'PATH=/tmp' ls PATH=/tmp\n");
        assert_eq!(cli(&["sh", "quote", "until", "x"], "").1, "'until' x\n");
    }

    #[test]
    fn codecs_round_trip_through_the_command_line() {
        assert_eq!(cli(&["encode", "base64", "hi"], "").1, "aGk=\n");
        assert_eq!(cli(&["encode", "base64"], "hi\n").1, "aGkK\n");
        assert_eq!(cli(&["decode", "base64"], "aGk=\n").1, "hi");
        assert_eq!(cli(&["decode", "base64", "aGk"], ""), (EXIT_FINDINGS, String::new(), cli(&["decode", "base64", "aGk"], "").2));
        assert!(cli(&["decode", "base64", "aGk"], "").2.contains("proofkit check base64"));
        assert_eq!(cli(&["decode", "rot13", "x"], "").0, EXIT_USAGE);
    }

    #[test]
    fn hash_canon_and_shell() {
        assert_eq!(cli(&["hash", "crc32", "123456789"], "").1, "cbf43926\n");
        assert_eq!(cli(&["hash", "crc32", "--json"], "123456789").1, "{\"ok\":true,\"checksum\":\"crc32\",\"bytes\":9,\"hex\":\"cbf43926\"}\n");
        assert_eq!(cli(&["canon", "json", "{\"b\":1,\"a\":2}"], "").1, "{\"a\":2,\"b\":1}\n");
        assert_eq!(cli(&["canon", "ip", "not-an-ip"], "").0, EXIT_FINDINGS);
        assert_eq!(cli(&["sh", "split", "a 'b c' d"], "").1, "a\nb c\nd\n");
        assert_eq!(cli(&["sh", "split", "--json"], "a 'b c'\n").1, "{\"input\":\"a 'b c'\",\"ok\":true,\"words\":[\"a\",\"b c\"]}\n");
        assert_eq!(cli(&["sh", "split", "'open"], "").0, EXIT_FINDINGS);
        // A line from a file with CR LF line ends: the shell takes the CR for
        // a part of the word. The LF that `echo` adds is not part of the line.
        assert_eq!(cli(&["sh", "split", "--json"], "ls a\r\n").1, "{\"input\":\"ls a\\r\",\"ok\":true,\"words\":[\"ls\",\"a\\r\"]}\n");
        assert_eq!(cli(&["sh", "split", "--json", "ls a\n"], "").1, "{\"input\":\"ls a\\n\",\"ok\":true,\"words\":[\"ls\",\"a\"]}\n");
    }

    #[test]
    fn a_line_break_outside_quotes_ends_a_command_and_the_answer_says_so() {
        // The words alone are those of `rm -rf a b`.
        let (code, out, err) = cli(&["sh", "split", "--json", "rm -rf a\nb"], "");
        assert_eq!((code, err.as_str()), (EXIT_OK, ""));
        assert_eq!(out, "{\"input\":\"rm -rf a\\nb\",\"ok\":true,\"words\":[\"rm\",\"-rf\",\"a\",\"b\"],\"commands\":[[\"rm\",\"-rf\",\"a\"],[\"b\"]]}\n");
        let (code, out, err) = cli(&["sh", "split", "rm -rf a\nb"], "");
        assert_eq!((code, out.as_str()), (EXIT_OK, "rm\n-rf\na\nb\n"));
        assert_eq!(err, "proofkit: warning: sh split: a line break outside quotes ends a command: a shell reads 2 commands here (--json shows them apart)\n");
        // In quotes, after a backslash and around the line it does not.
        for line in ["rm -rf 'a\nb'", "rm -rf a \\\nb", "\n\nrm -rf a\n\n"] {
            let (code, out, err) = cli(&["sh", "split", "--json", line], "");
            assert_eq!((code, err.as_str()), (EXIT_OK, ""));
            assert!(!out.contains("\"commands\""), "{out}");
            assert_eq!(cli(&["sh", "split", line], "").2, "", "{line:?}");
        }
    }

    #[test]
    fn sh_refuses_nul() {
        // No argument can hold it, and dash and bash drop it from a script.
        for command in ["quote", "split"] {
            let (code, out, err) = cli(&["sh", command], "a\0b\n");
            assert_eq!((code, out.as_str()), (EXIT_FINDINGS, ""), "{command}");
            assert!(err.starts_with(&format!("proofkit: sh {command}: ")) && err.contains("NUL"), "{err:?}");
            let (code, out, _) = cli(&["sh", command, "--json"], "a\0b\n");
            assert!(code == EXIT_FINDINGS && out.contains("\"ok\":false") && out.contains("NUL"), "{out:?}");
        }
    }

    #[test]
    fn explain_knows_every_rule_and_suggests_neighbours() {
        for rule in rules::RULES {
            let (code, out, _) = cli(&["explain", rule.id], "");
            assert_eq!(code, EXIT_OK);
            assert!(out.starts_with(rule.id) && out.contains(rule.title));
        }
        let (code, _, err) = cli(&["explain", "hex/nope"], "");
        assert_eq!(code, EXIT_USAGE);
        assert!(err.contains("hex/odd-length"), "{err}");
    }

    #[test]
    fn help_and_list_mention_everything() {
        let (code, out, _) = cli(&["--help"], "");
        assert_eq!(code, EXIT_OK);
        for kind in check::KINDS {
            assert!(out.contains(kind.name));
        }
        let (_, list, _) = cli(&["list"], "");
        for name in codec::CODECS.iter().map(|c| c.name).chain(hash::ALGOS.iter().map(|a| a.name)).chain(canon::FORMS.iter().map(|f| f.name)) {
            assert!(list.contains(name), "{name}");
        }
        let (_, listed, _) = cli(&["list", "--json"], "");
        assert!(json::parse(listed.trim()).is_some());
        assert!(cli(&["check", "--help"], "").1.contains("readers:"));
        assert_eq!(cli(&["--version"], "").1, format!("proofkit {}\n", crate::VERSION));
        for line in help().lines().chain(help_for("check").lines()).chain(help_for("scan").lines()) {
            assert!(line.chars().count() <= WIDTH, "help line too long: {line}");
        }
    }

    #[test]
    fn json_output_is_one_valid_object_per_value() {
        for kind in check::KINDS {
            let (_, out, _) = cli(&["check", kind.name, "--json", kind.example], "");
            let value = json::parse(out.trim_end()).unwrap_or_else(|| panic!("{}: {out}", kind.name));
            assert_eq!(json::as_str(json::get(&value, "kind").unwrap()), Some(kind.name));
            assert_eq!(json::as_str(json::get(&value, "input").unwrap()), Some(kind.example));
            assert_eq!(json::as_bool(json::get(&value, "ok").unwrap()), Some(false));
            assert_eq!(out.matches('\n').count(), 1);
        }
    }
}
