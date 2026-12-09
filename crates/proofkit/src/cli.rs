//! The command line. Everything here is a thin layer over the library
//! functions, so the MCP server and the tests exercise the same code.

use crate::json::{self, Json};
use crate::report::{wrap, Report, Severity, Verdict, WIDTH};
use crate::{canon, check, codec, hash, rules, shell};
use std::io::{self, Read, Write};

/// Every reader agrees.
pub const EXIT_OK: u8 = 0;
/// Readers disagree, or the input was rejected.
pub const EXIT_FINDINGS: u8 = 1;
/// The command line was wrong, or reading or writing failed.
pub const EXIT_USAGE: u8 = 2;

/// What the process is attached to.
pub struct Terminal {
    /// Standard input is a terminal: a command that needs a value and has
    /// none reports a usage error instead of waiting for typing.
    pub stdin_tty: bool,
    /// Standard output is a terminal: decoded bytes get a final newline.
    pub tty: bool,
    /// Use ANSI colour.
    pub color: bool,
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
}

/// Run the command line. `args` excludes the program name. Returns the exit
/// status.
pub fn run(args: &[String], stdin: &mut dyn Read, out: &mut dyn Write, err: &mut dyn Write, terminal: &Terminal) -> u8 {
    // With --json an input failure is a result like any other: one object on
    // standard output, so a consumer sees every item.
    let json_mode = args.iter().take_while(|a| *a != "--").any(|a| a == "--json");
    match dispatch(args, stdin, out, terminal) {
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

fn dispatch(args: &[String], stdin: &mut dyn Read, out: &mut dyn Write, terminal: &Terminal) -> Result<u8, Failure> {
    let mut flags = Flags { json: false, lines: false, raw: false, help: false, version: false, fail_on: Severity::Medium, stdin_tty: terminal.stdin_tty };
    let mut words: Vec<&str> = Vec::new();
    let mut literal = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if literal {
            words.push(arg);
            continue;
        }
        match arg.as_str() {
            "--" => literal = true,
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
            other if other.starts_with("--") => return Err(Failure::Usage(format!("unknown option '{other}'"))),
            // A single dash starts a value (`-5`, `-_8`), not an option.
            _ => words.push(arg),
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
    match command {
        "check" => cmd_check(rest, &flags, stdin, out, terminal),
        "encode" | "decode" => cmd_codec(command, rest, &flags, stdin, out, terminal),
        "hash" => cmd_hash(rest, &flags, stdin, out),
        "canon" => cmd_canon(rest, &flags, stdin, out),
        "sh" => cmd_sh(rest, &flags, stdin, out),
        "explain" => cmd_explain(rest, &flags, out),
        "list" => cmd_list(rest, &flags, out),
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

/// Whether a report fails the run: a rejected input always does; otherwise
/// a finding at or above the `--fail-on` level does.
fn fails(report: &Report, fail_on: Severity) -> bool {
    report.verdict == Verdict::Rejected || worst(report).is_some_and(|w| w >= fail_on) || (report.verdict == Verdict::Divergent && fail_on <= Severity::Medium)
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
        let failed = fails(&report, flags.fail_on);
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

fn cmd_sh(rest: &[&str], flags: &Flags, stdin: &mut dyn Read, out: &mut dyn Write) -> Result<u8, Failure> {
    match rest.split_first() {
        Some((&"split", args)) => {
            if args.len() > 1 {
                return Err(Failure::Usage("sh split: pass the command line as one quoted argument, or on standard input".into()));
            }
            let line = text(value(args.first().copied(), stdin, !flags.raw, flags)?)?;
            let words = shell::split(&line).map_err(|e| Failure::Input(Some(line.clone()), format!("sh split: {e}")))?;
            if flags.json {
                let object = json::obj(vec![("input", json::s(line.as_str())), ("ok", Json::Bool(true)), ("words", json::arr(words.into_iter().map(json::s).collect()))]);
                writeln!(out, "{}", json::to_string(&object))?;
            } else {
                for word in words {
                    writeln!(out, "{word}")?;
                }
            }
            Ok(EXIT_OK)
        }
        Some((&"quote", args)) => {
            let words: Vec<String> = if args.is_empty() { vec![text(value(None, stdin, !flags.raw, flags)?)?] } else { args.iter().map(|a| a.to_string()).collect() };
            let line = shell::join(&words);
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

// ---- explain, list -----------------------------------------------------------

fn cmd_explain(rest: &[&str], flags: &Flags, out: &mut dyn Write) -> Result<u8, Failure> {
    let Some(&id) = rest.first() else {
        return Err(Failure::Usage("explain: which rule? ('proofkit list rules' prints them)".into()));
    };
    let Some(rule) = rules::find(id) else {
        let kind = id.split('/').next().unwrap_or("");
        let nearby: Vec<&str> = rules::RULES.iter().filter(|r| r.id.starts_with(&format!("{kind}/"))).map(|r| r.id).collect();
        let hint = if nearby.is_empty() { "'proofkit list rules' prints every rule".to_string() } else { format!("rules for {kind}: {}", nearby.join(", ")) };
        return Err(Failure::Usage(format!("explain: no rule '{id}' ({hint})")));
    };
    if flags.json {
        writeln!(out, "{}", json::to_string(&rule_json(rule)))?;
    } else {
        writeln!(out, "{}  ({})\n{}\n", rule.id, rule.severity.as_str(), rule.title)?;
        out.write_all(wrap(rule.detail, 2, WIDTH).as_bytes())?;
    }
    Ok(EXIT_OK)
}

fn rule_json(rule: &rules::Rule) -> Json {
    json::obj(vec![("rule", json::s(rule.id)), ("severity", json::s(rule.severity.as_str())), ("title", json::s(rule.title)), ("detail", json::s(rule.detail))])
}

fn cmd_list(rest: &[&str], flags: &Flags, out: &mut dyn Write) -> Result<u8, Failure> {
    let section = rest.first().copied().unwrap_or("");
    if !matches!(section, "" | "kinds" | "codecs" | "checksums" | "forms" | "rules") {
        return Err(Failure::Usage(format!("list: unknown section '{section}' (kinds, codecs, checksums, forms, rules)")));
    }
    let wanted = |name: &str| section.is_empty() && name != "rules" || section == name;
    if flags.json {
        let mut pairs: Vec<(&str, Json)> = Vec::new();
        let named = |name: &str, about: &str| json::obj(vec![("name", json::s(name)), ("about", json::s(about))]);
        if wanted("kinds") {
            let kinds = check::KINDS.iter().map(|k| json::obj(vec![("name", json::s(k.name)), ("about", json::s(k.about)), ("readers", json::s(k.readers)), ("example", json::s(k.example))])).collect();
            pairs.push(("kinds", json::arr(kinds)));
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
            pairs.push(("rules", json::arr(rules::RULES.iter().map(rule_json).collect())));
        }
        writeln!(out, "{}", json::to_string(&json::obj(pairs)))?;
        return Ok(EXIT_OK);
    }
    let mut text = String::new();
    if wanted("kinds") {
        text.push_str("KINDS  proofkit check <kind> [VALUE]\n");
        text.push_str(&table(check::KINDS.iter().map(|k| (k.name.to_string(), k.about.to_string()))));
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
    }
    out.write_all(text.trim_start_matches('\n').as_bytes())?;
    Ok(EXIT_OK)
}

// ---- help --------------------------------------------------------------------

fn names<'a>(items: impl Iterator<Item = &'a str>) -> String {
    items.collect::<Vec<_>>().join(", ")
}

/// Two columns, the first padded to its widest entry.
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
A base64 token two services decode to different bytes. \"010\", which is ten in
one layer and eight in the next. proofkit shows who reads what, explains why
it matters, and gives the one spelling every reader agrees on.

USAGE
  proofkit check <kind> [VALUE...]   who reads this value how
  proofkit canon <form> [TEXT]       the one canonical spelling
  proofkit encode <codec> [DATA]     strict, reference-exact codecs
  proofkit decode <codec> [TEXT]
  proofkit hash <checksum> [DATA]    CRC-32, CRC-32C, Adler-32, CRC-64, FNV
  proofkit sh split [LINE]           shell words, as a POSIX shell reads them
  proofkit sh quote [WORD...]
  proofkit explain <rule>            what a finding means and why it matters
  proofkit list [SECTION]            kinds, forms, codecs, checksums, rules

  The value comes from the argument, or from standard input when the argument
  is missing or \"-\". Put \"--\" before a value that starts with two dashes.

KINDS
",
        crate::VERSION
    );
    text.push_str(&table(check::KINDS.iter().map(|k| (k.name.to_string(), k.about.to_string()))));
    text.push_str(
        "
OPTIONS
  --json            machine-readable output, one JSON object per line
  --lines           check: every line of standard input is a separate value
  --fail-on LEVEL   check: exit 1 for findings of this severity or worse:
                    low, medium (default) or high
  --raw             keep the final newline of standard input in the value
  -h, --help        this text; after a command, help for that command
  -V, --version     the version

EXIT STATUS
  0  every reader agrees
  1  readers disagree, or the input is rejected
  2  usage or I/O error

EXAMPLES
  proofkit check url 'http://127.0.0.1:80\\@example.com/'
  proofkit check base64 'aGk=aGk='
  echo '{\"id\": 9007199254740993}' | proofkit check json
  proofkit check int --lines < numbers.txt
  proofkit canon json '{\"b\": 1, \"a\": 2}'
  proofkit sh quote rm -rf 'my file; reboot'
",
    );
    text
}

/// Help for one command; the top-level help when there is none.
fn help_for(command: &str) -> String {
    let example = |kind: &check::Kind| format!("proofkit check {} {}", kind.name, shell::quote(kind.example));
    match command {
        "check" => {
            let mut text = String::from(
                "proofkit check <kind> [VALUE...]

Reads each value the way real parsers do and reports whether they agree.

  OK         every reader accepts it and reads the same thing
  DIVERGENT  readers disagree: different values, or some accept what others reject
  REJECTED   not valid input of this kind; nothing to disagree about

Low-severity findings on an OK verdict are notes: they do not change the exit
status unless --fail-on low is given. --fail-on high lets medium findings pass.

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
        "sh" => "proofkit sh split [LINE]\nproofkit sh quote [WORD...]\n\nsplit prints the words a POSIX shell would pass to a program, one per line\n(a JSON array with --json). quote turns words into one command line that a\nshell splits back into exactly those words. Both match Python's shlex.\n\n  proofkit sh quote rm -rf 'my file; reboot'\n  proofkit sh split \"git commit -m 'fix: it'\\\"'\\\"'s done'\"\n"
            .to_string(),
        "explain" => "proofkit explain <rule>\n\nDescribes one rule: what was found, who reads it how, and why it matters.\n'proofkit list rules' prints every rule id.\n".to_string(),
        "list" => "proofkit list [kinds|forms|codecs|checksums|rules]\n\nPrints what proofkit knows. Without a section: everything except the rules.\n".to_string(),
        _ => help(),
    }
}

/// Worst severity among a report's findings, for callers that gate on it.
pub fn worst(report: &Report) -> Option<Severity> {
    report.findings.iter().map(|f| f.severity).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str], stdin: &str) -> (u8, String, String) {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, &mut stdin.as_bytes(), &mut out, &mut err, &Terminal { stdin_tty: false, tty: false, color: false });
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
        assert_eq!(cli(&["check", "hex", "aa", "--fail-on", "never"], "").0, EXIT_USAGE);
        assert_eq!(cli(&["check", "hex", "aa", "--fail-on"], "").0, EXIT_USAGE);
    }

    #[test]
    fn a_missing_value_at_a_terminal_is_a_usage_error() {
        let args = ["check".to_string(), "hex".to_string()];
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let terminal = Terminal { stdin_tty: true, tty: true, color: false };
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
        assert_eq!(cli(&["sh", "quote", "--", "--force", "a b"], "").1, "--force 'a b'\n");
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
        for line in help().lines().chain(help_for("check").lines()) {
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
