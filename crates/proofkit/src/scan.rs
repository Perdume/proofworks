//! Whole files. A Dockerfile, a `.env` file or a Terraform file is input too:
//! the build tool, the loader and the security scanner each read it with a
//! parser of their own. `scan` checks a file the way `check` checks a value
//! and reports findings with line numbers.
//!
//! Each file kind is an adapter over one engine. The engine decides what the
//! readers do with the file; the adapter gives each fact a rule id, a line, a
//! sentence and a severity on proofkit's one scale:
//!
//! - high: readers accept the file and read different things from it;
//! - medium: some readers accept what others reject;
//! - low: a note. Nothing modelled here reads the file two ways. That
//!   includes a file no reader accepts at all: `scan` compares readers, it is
//!   not a syntax checker.
//!
//! A file that its readers accept and an engine cannot take in (nested
//! deeper than the engine goes, larger than anything real, text that is not
//! UTF-8) is the opposite of a note: it was not compared, so it is reported
//! as medium, `not-checked`. Otherwise padding a file would be a way past
//! the check.
//!
//! Values are not printed. A `.env` file holds secrets and a CSV file holds
//! data, and a report ends up in build logs; findings name the key, the row
//! and the lengths, and show the values only when asked to.

use crate::json::{self, Json};
use crate::report::{visible, wrap, Finding, Severity, WIDTH};
use crate::rules;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// One kind of file `scan` understands.
pub struct FileKind {
    /// Name on the command line (`--as`, `--only`) and prefix of its rule ids.
    pub name: &'static str,
    /// The file names it is recognised by.
    pub files: &'static str,
    /// What is compared.
    pub about: &'static str,
    /// The readers whose behaviour the engine models or records.
    pub readers: &'static str,
    run: fn(&[u8], bool) -> Vec<Finding>,
}

/// Every file kind, in the order the help lists them.
pub const FILE_KINDS: &[FileKind] = &[
    FileKind {
        name: "dockerfile",
        files: "Dockerfile, Dockerfile.*, *.dockerfile, Containerfile",
        about: "lines that docker build and a Dockerfile scanner read differently",
        readers: "BuildKit v0.35 (docker build) against parsers without its heredoc, directive and Unicode rules; Checkov 3.4 is the recorded case",
        run: dockerfile,
    },
    FileKind {
        name: "env",
        files: ".env, .env.*, *.env",
        about: "keys that .env loaders read as different values",
        readers: "python-dotenv 1.2, npm dotenv 18, Node.js 22 --env-file, godotenv 1.5, Docker Compose (compose-go 2.17), dotenvy 0.15",
        run: env,
    },
    FileKind {
        name: "terraform",
        files: "*.tf, *.tfvars, *.hcl",
        about: "valid Terraform that IaC scanners cannot read (and so do not check)",
        readers: "Terraform (hashicorp/hcl v2.25) against Checkov's parser (bc-python-hcl2 0.4), python-hcl2 8 and hcl-rs 0.20",
        run: terraform,
    },
    FileKind {
        name: "toml",
        files: "*.toml",
        about: "valid TOML that popular parsers reject or read differently",
        readers: "TOML 1.0 and 1.1 against 14 recorded parsers, among them Python tomllib, the Rust toml crate, BurntSushi/toml and @iarna/toml",
        run: toml,
    },
    FileKind {
        name: "json",
        files: "*.json",
        about: "JSON that one of Go, Python and JavaScript refuses or reads differently",
        readers: "Go encoding/json, Python json, JavaScript JSON.parse",
        run: json_file,
    },
    FileKind {
        name: "csv",
        files: "*.csv",
        about: "CSV that readers split into different tables",
        readers: "Python csv, pandas 3.1, Go encoding/csv, Rust csv 1.3, papaparse 5.7, csv-parse 6.1, Ruby csv 3.2, PHP fgetcsv",
        run: csv,
    },
    FileKind {
        name: "gitconfig",
        files: ".gitmodules, .gitconfig, .lfsconfig, *.gitconfig",
        about: "git config that breaks git, or that git and other readers read differently",
        readers: "git 2.45 and later against git 2.44, libgit2, go-git, dulwich, GitPython and gix-config",
        run: gitconfig,
    },
];

impl FileKind {
    /// What to report for a file of this kind that was left unread because of
    /// its size. A lock file or a data file can be large, and is only
    /// mentioned; no real Dockerfile, .env, Terraform or git config file is,
    /// so one that size is a finding.
    /// `advice` ends the message: how to have the file checked anyway, if
    /// there is a way.
    pub fn too_large(&self, megabytes: u64, advice: &str) -> Option<Finding> {
        matches!(self.name, "dockerfile" | "env" | "terraform" | "gitconfig").then(|| not_checked(self.name, format_args!("larger than {megabytes} MiB{advice}"), None))
    }

    /// Why a file of this kind is left out of a walk although it is small
    /// enough to read, when it is. CSV is: the table of every reader is kept
    /// in memory, a few hundred bytes a cell, and a file of short cells has
    /// far more of them than its size suggests.
    pub fn too_much(&self, content: &[u8]) -> Option<String> {
        // Every character a reader may split fields or rows at.
        let cells = || content.iter().filter(|&&b| matches!(b, b',' | b';' | b'\t' | b'|' | b'\n' | b'\r' | 0x1e | 0x1f)).count();
        (self.name == "csv" && cells() > CSV_MAX_CELLS).then(|| format!("more than {} cells", thousands(CSV_MAX_CELLS)))
    }
}

/// A CSV file with more cells than this is left out of a walk.
pub const CSV_MAX_CELLS: usize = 250_000;

/// A file larger than this is not read when it is found in a directory.
pub const MAX_BYTES: u64 = 4 << 20;

/// What became of a file that was to be checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It was read and checked (or reported as not checked).
    Checked(FileReport),
    /// It was left alone.
    Skipped(Skipped),
}

/// Read the file at `path` and check it as `kind`; `shown` is its path in
/// the report and `size` its size in bytes. With `limits`, a file over
/// [`MAX_BYTES`] or with too many cells is not checked: it is reported as
/// `not-checked` where no real file is that large, and left alone where
/// data is; the text of `limits` ends such a finding with the way around
/// the limit, if there is one. Without `limits` the file is read whatever
/// its size. `Err` when it cannot be read.
pub fn read(path: &std::path::Path, shown: &str, size: u64, kind: &'static FileKind, limits: Option<&str>, show_values: bool) -> std::io::Result<Outcome> {
    let megabytes = MAX_BYTES >> 20;
    if let (Some(advice), true) = (limits, size > MAX_BYTES) {
        return Ok(match kind.too_large(megabytes, advice) {
            Some(finding) => Outcome::Checked(FileReport::of(shown, kind.name, vec![finding])),
            None => Outcome::Skipped(Skipped { path: shown.to_string(), kind: kind.name, why: format!("over {megabytes} MiB") }),
        });
    }
    let content = std::fs::read(path)?;
    Ok(match kind.too_much(&content).filter(|_| limits.is_some()) {
        Some(why) => Outcome::Skipped(Skipped { path: shown.to_string(), kind: kind.name, why }),
        None => Outcome::Checked(FileReport::new(shown, kind, &content, show_values)),
    })
}

/// `1234567` as `1,234,567`.
pub(crate) fn thousands(number: usize) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// The file kind with this name.
pub fn find(name: &str) -> Option<&'static FileKind> {
    FILE_KINDS.iter().find(|k| k.name == name)
}

/// Endings that say a `.env.<something>` file is not a dotenv file: code that
/// loads one, another format, or an encrypted copy.
const NOT_ENV: &[&str] = &[
    "php", "js", "mjs", "cjs", "ts", "py", "rb", "sh", "bash", "zsh", "fish", "ps1", "json", "yaml", "yml", "toml", "md", "enc", "gpg", "pgp", "asc", "age", "sops", "encrypted",
];

/// Endings that say a `Dockerfile.<something>` is not a Dockerfile: its
/// ignore file, or source code and documents about Dockerfiles.
const NOT_DOCKERFILE: &[&str] = &[
    "dockerignore", "py", "js", "mjs", "cjs", "ts", "go", "rs", "rb", "java", "kt", "php", "c", "h", "cpp", "cs", "sh", "bash", "ps1", "md", "rst", "txt", "html", "json", "yaml", "yml", "toml", "xml", "lock",
];

/// The kind of a file, from its name alone (the last component of `path`).
pub fn detect(path: &str) -> Option<&'static FileKind> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_lowercase();
    let extension = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    let kind = if name == "dockerfile" || name == "containerfile" || extension == "dockerfile" || ((name.starts_with("dockerfile.") || name.starts_with("containerfile.")) && !NOT_DOCKERFILE.contains(&extension)) {
        "dockerfile"
    } else if name == ".env" || (name.starts_with(".env.") && !NOT_ENV.contains(&extension)) || (extension == "env" && name.len() > ".env".len()) {
        "env"
    } else if matches!(extension, "tf" | "tfvars" | "hcl") {
        "terraform"
    } else if matches!(name.as_str(), ".gitmodules" | ".gitconfig" | ".lfsconfig" | "gitconfig") || extension == "gitconfig" {
        "gitconfig"
    } else {
        match extension {
            "toml" => "toml",
            "json" => "json",
            "csv" => "csv",
            _ => return None,
        }
    };
    find(kind)
}

/// Check the content of one file. `None` when there is no such kind.
/// Findings come in file order. `show_values` lets messages quote values
/// from the file (a `.env` value, a CSV cell); without it they give lengths.
pub fn scan(kind: &str, content: &[u8], show_values: bool) -> Option<Vec<Finding>> {
    let mut findings = (find(kind)?.run)(content, show_values);
    findings.sort_by(|a, b| a.line.unwrap_or(0).cmp(&b.line.unwrap_or(0)).then(b.severity.cmp(&a.severity)));
    Some(findings)
}

/// A finding. The engines end some of their sentences with a full stop and
/// others not; a report does not.
fn finding(rule: String, severity: Severity, message: impl Into<String>, line: Option<usize>) -> Finding {
    let mut message = message.into();
    if message.ends_with('.') && !message.ends_with("..") {
        message.pop();
    }
    Finding { rule, severity, message, line }
}

/// The file is one its readers take and the engine does not: say so, loudly
/// enough that it cannot pass for a clean file.
fn not_checked(kind: &str, why: impl core::fmt::Display, line: Option<usize>) -> Finding {
    finding(format!("{kind}/not-checked"), Severity::Medium, format!("not checked: {why}"), line)
}

/// The text of a file whose engine reads text, and for a file that is not
/// UTF-8 the finding that says so. Some readers refuse such a file; others
/// decode it anyway and put U+FFFD where a byte is wrong, so the text here
/// does too. It answers one question, whether the file is read at all: when
/// it is, what each reader makes of those bytes was not compared.
fn decoded<'a>(kind: &str, content: &'a [u8]) -> (Cow<'a, str>, Option<Finding>) {
    let not_utf8 = core::str::from_utf8(content).err().map(|error| not_checked(kind, "the file is not UTF-8 text", Some(line_at(content, error.valid_up_to()))));
    (String::from_utf8_lossy(content), not_utf8)
}

/// 1-based line of a byte offset.
fn line_at(content: &[u8], offset: usize) -> usize {
    1 + content[..offset.min(content.len())].iter().filter(|&&b| b == b'\n').count()
}

/// A value from a file, quoted and safe to print.
fn quoted(value: &str) -> String {
    format!("\"{}\"", visible(value, 40).replace('"', "\\\""))
}

/// How long a value is, for a message that must not show it.
fn characters(count: usize) -> String {
    match count {
        0 => "an empty value".to_string(),
        1 => "1 character".to_string(),
        _ => format!("{count} characters"),
    }
}

// ---- dockerfile --------------------------------------------------------------

/// The engine's words for a root image that a scanner is shown otherwise: a
/// `USER` line that is heredoc text, or uid 0 in a spelling that a check
/// comparing with `root` and `0` misses.
const SCANNER_MISLED: [&str; 2] = ["inside a heredoc", "miss it"];

fn dockerfile(content: &[u8], _show_values: bool) -> Vec<Finding> {
    dockerguard::lint(content)
        .findings
        .iter()
        .map(|f| {
            let severity = match f.rule.name {
                // docker build stops there: no image is built from a file read two ways.
                "parse-error" | "unknown-instruction" => Severity::Low,
                // What the image runs as is a fact about it, not a disagreement,
                // until a scanner is shown another user.
                "runs-as-root" if !SCANNER_MISLED.iter().any(|words| f.message.contains(words)) => Severity::Low,
                _ => match f.severity.as_str() {
                    "error" => Severity::High,
                    "warning" => Severity::Medium,
                    _ => Severity::Low,
                },
            };
            finding(format!("dockerfile/{}", f.rule.name), severity, visible(&f.message, 400), Some(f.line.max(1)))
        })
        .collect()
}

// ---- env ---------------------------------------------------------------------

/// The lines on which each name is assigned: `KEY=`, `export KEY=`, `KEY: `.
/// This only places a finding; what the loaders read is the engine's answer.
fn assignments(text: &str) -> BTreeMap<&str, Vec<usize>> {
    let mut lines: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        let mut rest = line.trim_start();
        if let Some(after) = rest.strip_prefix("export") {
            if after.starts_with([' ', '\t']) {
                rest = after.trim_start();
            }
        }
        let end = rest.find(['=', ':']).unwrap_or(0);
        let key = rest[..end].trim_end();
        if !key.is_empty() {
            lines.entry(key).or_default().push(index + 1);
        }
    }
    lines
}

/// The deepest `${...${...}}` nesting on one line, and that line.
fn env_nesting(text: &str) -> (usize, usize) {
    let (mut depth, mut deepest, mut line, mut at) = (0usize, 0usize, 1usize, 1usize);
    let bytes = text.as_bytes();
    for (i, &byte) in bytes.iter().enumerate() {
        match byte {
            b'\n' => (depth, line) = (0, line + 1),
            b'{' if i > 0 && bytes[i - 1] == b'$' => {
                depth += 1;
                if depth > deepest {
                    (deepest, at) = (depth, line);
                }
            }
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    (deepest, at)
}

/// Variable references nested deeper than this are not expanded: the engine
/// takes time and memory that grow with the square of the depth.
const ENV_MAX_NESTING: usize = 32;

/// The longest run of comment lines with no assignment between them, and
/// the line it starts on. Blank lines do not end a run.
fn env_comment_run(text: &str) -> (usize, usize) {
    let (mut run, mut start, mut longest, mut at) = (0usize, 1usize, 0usize, 1usize);
    for (index, line) in text.split('\n').enumerate() {
        let line = line.trim();
        if line.starts_with('#') {
            if run == 0 {
                start = index + 1;
            }
            run += 1;
            if run > longest {
                (longest, at) = (run, start);
            }
        } else if !line.is_empty() {
            run = 0;
        }
    }
    (longest, at)
}

/// More comment lines in a row than this are not read: two of the loader
/// models go one call deeper for each, as the Go code they follow does.
const ENV_MAX_COMMENT_RUN: usize = 1000;

fn env(content: &[u8], show_values: bool) -> Vec<Finding> {
    use dotenv_canon::Dialect;
    let (text, not_utf8) = decoded("env", content);
    let text: &str = &text;
    let (nesting, line) = env_nesting(text);
    if nesting > ENV_MAX_NESTING {
        return vec![not_checked("env", format_args!("${{...}} nested {nesting} deep on one line (more than {ENV_MAX_NESTING})"), Some(line))];
    }
    let (comments, line) = env_comment_run(text);
    if comments > ENV_MAX_COMMENT_RUN {
        return vec![not_checked("env", format_args!("{} comment lines in a row (more than {})", thousands(comments), thousands(ENV_MAX_COMMENT_RUN)), Some(line))];
    }
    let mut findings = Vec::new();
    let loads = dotenv_canon::Loader::new().load_all(text);
    // A model that stopped at a limit of its own has not read the file, and the loader
    // it stands for has not refused it: nothing was compared.
    if let Some(limit) = loads.iter().find_map(|load| load.error.filter(|_| load.beyond_model())) {
        return vec![not_checked("env", limit, None)];
    }
    let split = dotenv_canon::format::disagreement(&loads, &[]);
    let everyone = split.errors.iter().all(Option::is_some);
    if let (Some(not_utf8), false) = (not_utf8, everyone) {
        return vec![not_utf8];
    }
    let violations = dotenv_canon::check(text);
    let assigned = assignments(text);
    // The engine reports at most one violation per line.
    let violation_at: BTreeMap<usize, usize> = violations.iter().enumerate().map(|(index, v)| (v.line, index)).collect();
    let mut explained = vec![false; violations.len()];

    // Keys the six loaders actually read differently, each with the construct
    // on its line that explains the split.
    for key in &split.keys {
        let mut readings: Vec<(Option<&str>, Vec<&str>)> = Vec::new();
        for (index, loader) in Dialect::ALL.iter().enumerate() {
            // A loader that rejects the file reads nothing; that is its own finding.
            if loads[index].error.is_some() {
                continue;
            }
            let value = key.values[index].as_deref();
            match readings.iter_mut().find(|(v, _)| *v == value) {
                Some((_, loaders)) => loaders.push(loader.id()),
                None => readings.push((value, vec![loader.id()])),
            }
        }
        if readings.len() < 2 {
            continue;
        }
        let lines: &[usize] = assigned.get(key.key.as_str()).map(Vec::as_slice).unwrap_or(&[]);
        let cause = lines.iter().find_map(|line| violation_at.get(line).copied()).filter(|&index| !explained[index]);
        if let Some(index) = cause {
            explained[index] = true;
        }
        let name = visible(&key.key, 60);
        let message = if show_values {
            let shown: Vec<String> = readings
                .iter()
                .map(|(value, loaders)| match value {
                    Some(value) => format!("{} for {}", quoted(value), loaders.join(", ")),
                    None => format!("not set for {}", loaders.join(", ")),
                })
                .collect();
            format!("{name} is {}", shown.join("; "))
        } else {
            let lengths: Vec<usize> = readings.iter().filter_map(|(value, _)| value.map(|v| v.chars().count())).collect();
            let shown: Vec<String> = readings
                .iter()
                .map(|(value, loaders)| match value {
                    Some(value) => format!("{} read {}", loaders.join(", "), characters(value.chars().count())),
                    None => format!("{} do not set it", loaders.join(", ")),
                })
                .collect();
            let same_length = lengths.iter().enumerate().any(|(i, length)| lengths[..i].contains(length));
            format!("{name}: {}{}", shown.join("; "), if same_length { " (different text of the same length)" } else { "" })
        };
        let rule = match cause {
            Some(index) => format!("env/{}", violations[index].rule.name()),
            None => "env/loaders-disagree".to_string(),
        };
        let line = cause.map(|index| violations[index].line).or(lines.first().copied());
        findings.push(finding(rule, Severity::High, message, line));
    }

    // Loaders that refuse the whole file.
    let mut refusals: Vec<(&str, Vec<&str>)> = Vec::new();
    for (loader, error) in Dialect::ALL.iter().zip(&split.errors) {
        if let Some(error) = error {
            match refusals.iter_mut().find(|(e, _)| e == error) {
                Some((_, loaders)) => loaders.push(loader.id()),
                None => refusals.push((error, vec![loader.id()])),
            }
        }
    }
    for (error, loaders) in refusals {
        if everyone {
            findings.push(finding("env/invalid".to_string(), Severity::Low, format!("no loader reads this file ({}: {})", loaders.join(", "), visible(error, 120)), None));
        } else {
            findings.push(finding("env/loader-rejects".to_string(), Severity::Medium, format!("{} refuse the file ({}); the other loaders read it", loaders.join(", "), visible(error, 120)), None));
        }
    }

    // Constructs the loaders treat differently in general, where this file's
    // values happen to come out the same: notes.
    for (index, violation) in violations.iter().enumerate() {
        if !explained[index] {
            findings.push(finding(format!("env/{}", violation.rule.name()), Severity::Low, violation.rule.summary(), Some(violation.line)));
        }
    }
    findings
}

// ---- terraform ---------------------------------------------------------------

fn terraform(content: &[u8], _show_values: bool) -> Vec<Finding> {
    hclguard::lint::lint(content)
        .iter()
        .map(|f| {
            let name = f.rule.name();
            let severity = match name {
                // Terraform takes the file and the engine did not look.
                "nesting-limit" => return not_checked("terraform", "nested deeper than 128 levels, or an expression more than 512 operations tall; Terraform has no such limit", Some(f.line.max(1))),
                // Terraform refuses the file: a note.
                "syntax-error" => Severity::Low,
                // Another parser reads on, with other text in the value.
                "empty-heredoc" => Severity::High,
                // A scanner that cannot parse the file checks nothing in it.
                _ => Severity::Medium,
            };
            let message = if f.detail.is_empty() { f.rule.impact().to_string() } else { format!("{}: {}", f.rule.impact(), visible(f.detail, 200)) };
            finding(format!("terraform/{name}"), severity, message, Some(f.line.max(1)))
        })
        .collect()
}

// ---- toml --------------------------------------------------------------------

/// The most `.`-separated parts in one key of a TOML document, and its line:
/// dots outside strings and comments, counted between `=`, `,` and brackets.
/// A number has one dot; only a dotted key or a table header has many.
fn toml_key_parts(text: &str) -> (usize, usize) {
    let bytes = text.as_bytes();
    let (mut i, mut dots, mut most, mut line, mut at) = (0, 0usize, 0usize, 1usize, 1usize);
    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            quote @ (b'"' | b'\'') => {
                let long = bytes[i..].starts_with(&[quote; 3]);
                i += if long { 3 } else { 1 };
                while i < bytes.len() {
                    if long && bytes[i..].starts_with(&[quote; 3]) {
                        i += 2;
                        break;
                    }
                    if !long && (bytes[i] == quote || bytes[i] == b'\n') {
                        break;
                    }
                    line += usize::from(bytes[i] == b'\n');
                    i += if quote == b'"' && bytes[i] == b'\\' { 2 } else { 1 };
                }
                // The closing quote; a line break that ended the string is counted below.
                if i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'.' => {
                dots += 1;
                if dots > most {
                    (most, at) = (dots, line);
                }
                i += 1;
            }
            byte @ (b'=' | b',' | b'[' | b']' | b'{' | b'}' | b'\n') => {
                dots = 0;
                line += usize::from(byte == b'\n');
                i += 1;
            }
            _ => i += 1,
        }
    }
    (most + 1, at)
}

/// Keys with more dotted parts than this are not parsed: every part is a
/// nested table, and the engine has no limit of its own for them.
const TOML_MAX_KEY_PARTS: usize = 64;

fn toml(content: &[u8], _show_values: bool) -> Vec<Finding> {
    let (text, not_utf8) = decoded("toml", content);
    let text: &str = &text;
    let (parts, line) = toml_key_parts(text);
    if parts > TOML_MAX_KEY_PARTS {
        return vec![not_checked("toml", format_args!("a key of {parts} dotted parts (more than {TOML_MAX_KEY_PARTS})"), Some(line))];
    }
    match tomlguard::lint(text) {
        Err(error) => vec![finding("toml/invalid".to_string(), Severity::Low, format!("not TOML 1.1 ({}); nothing was compared", visible(&error.kind.to_string(), 160)), Some(error.line.max(1) as usize))],
        Ok(_) if not_utf8.is_some() => not_utf8.into_iter().collect(),
        Ok(found) => found
            .iter()
            .map(|f| {
                let code = f.rule.code();
                let severity = match code {
                    // Only the two recorded parsers that stayed on TOML 0.5
                    // (@iarna/toml, toml for Python) differ, on constructs
                    // that TOML 1.0 files use every day.
                    "mixed-array" | "lowercase-datetime" | "negative-zero-float" => Severity::Low,
                    // The recorded difference needs a particular nesting; an
                    // empty key by itself is read alike.
                    "empty-key" => Severity::Low,
                    _ => Severity::Medium,
                };
                finding(format!("toml/{code}"), severity, f.rule.message(), Some(f.line.max(1) as usize))
            })
            .collect(),
    }
}

// ---- json --------------------------------------------------------------------

/// Index just past the string that opens at `start` (a `"`). A line break
/// ends an unterminated string, so one stray quote cannot swallow a file.
fn skip_string(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() && bytes[i] != b'"' && bytes[i] != b'\n' {
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }
    (i + 1).min(bytes.len())
}

/// `text` without `//` and `/* */` comments and without commas that only
/// precede a closing bracket: what a JSONC reader (tsconfig.json, VS Code
/// settings) hands to its JSON parser. Line breaks are kept, so positions in
/// the result still name the same lines.
fn strip_jsonc(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let end = skip_string(bytes, i);
                out.extend_from_slice(&bytes[i..end]);
                i = end;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i < bytes.len() && !(bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/')) {
                    if bytes[i] == b'\n' {
                        out.push(b'\n');
                    }
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            b']' | b'}' => {
                // Drop a comma that has only white space between it and this bracket.
                if let Some(last) = out.iter().rposition(|b| !b.is_ascii_whitespace()) {
                    if out[last] == b',' {
                        out[last] = b' ';
                    }
                }
                out.push(bytes[i]);
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    // Only ASCII was removed or replaced, so this is still UTF-8.
    String::from_utf8(out).unwrap_or_default()
}

/// Where a JSON hazard first occurs, and how often.
struct Place {
    /// The engine's name for the hazard (`UnsafeInteger`).
    hazard: &'static str,
    line: usize,
    count: usize,
    /// The first literal, for `--show-values` (empty for `DeepNesting`,
    /// which is no literal).
    token: String,
}

/// Places of the hazards in a document, and its twin: the document with every
/// `NaN`, `Infinity` and `-Infinity` literal replaced by a `0` between spaces
/// (the same length, so the same offsets and lines). That is valid exactly
/// where Python's json module takes one of those literals, where a value
/// stands and nowhere else: a `0` without the space before it would also make
/// `1NaN` and `-NaN` valid, and a string would make `{NaN: 1}` valid, and
/// Python refuses all three. It also nests no deeper than the document does,
/// which an empty array in the literal's place would. This only locates:
/// which hazards a document has is the engine's answer, and numbers are
/// classified by the engine. The place of `DeepNesting` is the bracket that
/// opens one level more than [`jsonguard::NESTING_ALL_READ`].
fn json_places(doc: &[u8]) -> (Vec<Place>, Vec<u8>) {
    use jsonguard::NumberKind;
    let mut places: Vec<Place> = Vec::new();
    let mut depth = 0usize;
    let mut twin = doc.to_vec();
    let mut blank = |from: usize, len: usize| {
        twin[from..from + len].fill(b' ');
        twin[from + 1] = b'0';
    };
    let mut record = |hazard: &'static str, line: usize, token: &[u8]| match places.iter_mut().find(|p| p.hazard == hazard) {
        Some(place) => place.count += 1,
        None => places.push(Place { hazard, line, count: 1, token: String::from_utf8_lossy(token).into_owned() }),
    };
    let (mut i, mut line) = (0, 1);
    while i < doc.len() {
        match doc[i] {
            b'\n' => {
                line += 1;
                i += 1;
            }
            b'"' => {
                let end = skip_string(doc, i);
                // An escaped high surrogate must be followed by an escaped low one.
                let (mut j, mut high, mut lone) = (i + 1, false, false);
                while j + 1 < end {
                    let unit = if doc[j] == b'\\' && doc[j + 1] == b'u' { doc.get(j + 2..j + 6).and_then(|hex| core::str::from_utf8(hex).ok()).and_then(|hex| u16::from_str_radix(hex, 16).ok()) } else { None };
                    match unit {
                        Some(0xD800..=0xDBFF) => {
                            lone |= high;
                            high = true;
                        }
                        Some(0xDC00..=0xDFFF) => {
                            lone |= !high;
                            high = false;
                        }
                        _ => {
                            lone |= high;
                            high = false;
                        }
                    }
                    j += match (unit, doc[j]) {
                        (Some(_), _) => 6,
                        (None, b'\\') => 2,
                        _ => 1,
                    };
                }
                if lone || high {
                    record("LoneSurrogate", line, &doc[i..end]);
                }
                line += doc[i..end].iter().filter(|&&b| b == b'\n').count();
                i = end;
            }
            b'-' if doc[i..].starts_with(b"-Infinity") => {
                record("NanInfinityLiteral", line, b"-Infinity");
                blank(i, 9);
                i += 9;
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                i += 1;
                while i < doc.len() && matches!(doc[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-') {
                    i += 1;
                }
                let token = &doc[start..i];
                if token.iter().any(u8::is_ascii_digit) {
                    match jsonguard::classify_number(token) {
                        NumberKind::UnsafeInteger => record("UnsafeInteger", line, token),
                        NumberKind::Overflow => record("Overflow", line, token),
                        NumberKind::NegativeZero => record("NegativeZero", line, token),
                        _ => {}
                    }
                }
            }
            b'[' | b'{' => {
                depth += 1;
                if depth == jsonguard::NESTING_ALL_READ + 1 {
                    record("DeepNesting", line, b"");
                }
                i += 1;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'N' | b'I' => {
                let word: &[u8] = if doc[i..].starts_with(b"NaN") {
                    b"NaN"
                } else if doc[i..].starts_with(b"Infinity") {
                    b"Infinity"
                } else {
                    b""
                };
                if word.is_empty() {
                    i += 1;
                } else {
                    record("NanInfinityLiteral", line, word);
                    blank(i, word.len());
                    i += word.len();
                }
            }
            _ => i += 1,
        }
    }
    (places, twin)
}

/// How the compared parsers take a JSON document, as far as the engine says.
/// How deep it nests is not part of this: whether all of them go that deep
/// is the engine's `DeepNesting` hazard.
pub(crate) enum JsonReading {
    /// Strict JSON (RFC 8259): Go, Python and JavaScript all read it.
    Strict,
    /// Strict JSON but for `NaN`, `Infinity` or `-Infinity` where a value
    /// stands: Python's json module reads it, Go and JavaScript refuse it.
    PythonOnly,
    /// None of them reads it. The error is the strict parser's.
    Invalid(jsonguard::Error),
}

/// Which of those a document is, at any depth: the engine's strict
/// validator keeps the open arrays and objects in a list, and so do the
/// hazard scanner and [`json_places`]. What does recurse, canonicalization
/// (jcs), stops at 128 levels with an error of its own.
pub(crate) fn json_reading(doc: &[u8]) -> JsonReading {
    match jsonguard::validate(doc) {
        Ok(()) => JsonReading::Strict,
        Err(error) => {
            let (places, twin) = json_places(doc);
            // Python reads the literals. How deep it goes is up to its
            // version and, from CPython 3.14 on, to the stack it has left.
            if places.iter().any(|p| p.hazard == "NanInfinityLiteral") && jsonguard::validate(&twin).is_ok() {
                JsonReading::PythonOnly
            } else {
                JsonReading::Invalid(error)
            }
        }
    }
}

/// The message of a `json/deep-nesting` finding: how deep the document
/// goes, against the deepest that all three read.
pub(crate) fn json_deep_message(doc: &[u8]) -> String {
    format!("nested {} levels deep, past the {} that Go, Python and JavaScript all read", thousands(jsonguard::nesting(doc)), thousands(jsonguard::NESTING_ALL_READ))
}

/// The document behind the byte order marks at its start, if it has any.
pub(crate) fn json_behind_marks(mut doc: &[u8]) -> &[u8] {
    while let Some(rest) = doc.strip_prefix(b"\xef\xbb\xbf") {
        doc = rest;
    }
    doc
}

/// The rule's own words, in the form of the other findings: no capital to
/// start with and no full stop.
fn json_message(rule: &str) -> String {
    let sentence = rules::sentence(rule);
    let mut letters = sentence.trim_end_matches('.').chars();
    match (letters.next(), letters.clone().next()) {
        (Some(first), Some(second)) if second.is_lowercase() => first.to_lowercase().chain(letters).collect(),
        (first, _) => first.into_iter().chain(letters).collect(),
    }
}

fn json_file(content: &[u8], show_values: bool) -> Vec<Finding> {
    use jsonguard::Hazard;
    // Some readers make text of the bytes in a step of their own, and the
    // others refuse the file for what that step takes away. What is read
    // behind a byte order mark is a file like any other.
    let hazards = jsonguard::hazards(content);
    let of_the_file = |hazard: Hazard| {
        let rule = format!("json/{}", rules::name_of(&format!("{hazard:?}")));
        let (severity, message) = (rules::describe(&rule).0, json_message(&rule));
        finding(rule, severity, message, Some(1))
    };
    if hazards.contains(&Hazard::Utf16OrUtf32) {
        return vec![of_the_file(Hazard::Utf16OrUtf32)];
    }
    if hazards.contains(&Hazard::ByteOrderMark) {
        let mut findings = json_file(json_behind_marks(content), show_values);
        findings.push(of_the_file(Hazard::ByteOrderMark));
        return findings;
    }
    // JSONC readers drop a mark too.
    let content = content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content);
    let (text, not_utf8) = decoded("json", content);
    let content = text.as_bytes();
    let mut findings = Vec::new();
    let not_strict = |line: usize| finding("json/not-strict".to_string(), Severity::Low, "comments or trailing commas: JSONC readers accept the file, strict JSON parsers reject it", Some(line));
    // The document whose values are compared: the file itself; the file as a
    // JSONC reader sees it (comments are gone and line breaks are kept: the
    // same lines); or either one where Python reads NaN or Infinity.
    let mut document = Cow::Borrowed(content);
    match json_reading(content) {
        JsonReading::Strict | JsonReading::PythonOnly => {}
        JsonReading::Invalid(error) => {
            let line = line_at(content, error.pos);
            let relaxed = strip_jsonc(&text).into_bytes();
            match json_reading(&relaxed) {
                JsonReading::Strict | JsonReading::PythonOnly => {
                    findings.push(not_strict(line));
                    document = Cow::Owned(relaxed);
                }
                JsonReading::Invalid(_) => return vec![finding("json/invalid".to_string(), Severity::Low, format!("not JSON ({}); nothing was compared", crate::words(&error.kind)), Some(line))],
            }
        }
    }
    // Apart from its encoding the file is JSON.
    if let Some(not_utf8) = not_utf8 {
        return vec![not_utf8];
    }
    let (places, _) = json_places(&document);
    for hazard in jsonguard::hazards(&document) {
        let name = format!("{hazard:?}");
        let rule = format!("json/{}", rules::name_of(&name));
        let (severity, _) = rules::describe(&rule);
        let mut message = if hazard == Hazard::DeepNesting { json_deep_message(&document) } else { json_message(&rule) };
        let place = places.iter().find(|p| p.hazard == name);
        if let Some(place) = place {
            if show_values && !place.token.is_empty() {
                message.push_str(&format!("; here: {}", visible(&place.token, 40)));
            }
            if place.count > 1 {
                message.push_str(&format!(" ({} in this file)", thousands(place.count)));
            }
        }
        findings.push(finding(rule, severity, message, place.map(|p| p.line)));
    }
    findings
}

// ---- csv ---------------------------------------------------------------------

/// A readable name for each portability rule of the CSV engine.
fn csv_rule(code: &str) -> String {
    let name = match code {
        "U01" => "not-utf8",
        "B01" => "byte-order-mark",
        "E01" => "empty-document",
        "R01" => "quote-in-unquoted-field",
        "R02" => "text-after-closing-quote",
        "R03" => "unclosed-quote",
        "C01" => "bare-carriage-return",
        "L01" => "mixed-line-breaks",
        "L02" => "line-break-in-quotes-before-crlf",
        "K01" => "blank-line",
        "K02" => "whitespace-only-line",
        "F01" => "ragged-row",
        "X01" => "backslash-before-quote",
        "P01" => "papaparse-other-delimiter",
        "P02" => "papaparse-no-delimiter",
        "S01" => "huge-field",
        "S02" => "pandas-chunk-boundary",
        "Z01" => "empty-unquoted-field",
        "T01" => "final-line-break",
        other => return format!("csv/{}", other.to_ascii_lowercase()),
    };
    format!("csv/{name}")
}

fn csv(content: &[u8], show_values: bool) -> Vec<Finding> {
    use csvguard::lint::Difference;
    let report = csvguard::lint(content, csvguard::Profile::default());
    let note = |violation: &csvguard::Violation, severity: Severity| finding(csv_rule(violation.rule.code()), severity, format!("{}: {}", violation.rule.summary(), violation.rule.explain()), Some(violation.line.max(1) as usize));
    // The models read text. For bytes that are not UTF-8 the engine records
    // what the real readers do: four fail, two replace, two pass them on.
    // Whatever else is in such a file follows from its encoding.
    let Ok(text) = core::str::from_utf8(content) else {
        return report.violations.iter().filter(|v| v.rule.code() == "U01").take(1).map(|v| note(v, Severity::Medium)).collect();
    };

    // A file that another character splits into a rectangular table, where
    // commas do not, is not comma-separated: there is nothing to compare.
    let rectangular = |widths: &mut dyn Iterator<Item = usize>| {
        let first = widths.next().unwrap_or(0);
        let mut same = true;
        for width in widths {
            same &= width == first;
        }
        first >= 2 && same
    };
    if let (_, Some(delimiter)) = csvguard::dialect::papaparse_guesses(text) {
        let split = report.readers.iter().find(|reader| reader.dialect.id() == "papaparse").map(|reader| reader.reading.rows.as_slice()).unwrap_or(&[]);
        // papaparse returns one more row, [""], after a final line break.
        let split = match split.split_last() {
            Some((last, rest)) if last.len() == 1 && last[0].as_deref().unwrap_or("").is_empty() => rest,
            _ => split,
        };
        if delimiter != "," && rectangular(&mut split.iter().map(Vec::len)) && !rectangular(&mut report.table.iter().map(Vec::len)) {
            let name = match delimiter {
                "\t" => "tabs".to_string(),
                other => format!("'{}'", visible(other, 4)),
            };
            let columns = split.first().map(Vec::len).unwrap_or(0);
            return vec![finding("csv/not-comma-separated".to_string(), Severity::Low, format!("the fields are separated by {name} ({columns} columns that way), not by commas; nothing was compared"), Some(1))];
        }
    }

    // Which readers end up with something else than the RFC 4180 table, and
    // the construct on that record's lines that explains it.
    let document = csvguard::parse(content);
    let lines: Vec<usize> = document.records.iter().map(|record| record.line as usize).collect();
    let mut differences: Vec<(String, Severity, Option<usize>, Vec<&str>)> = Vec::new();
    for reader in report.disagreeing() {
        let Some(difference) = &reader.difference else { continue };
        let (row, severity) = match difference {
            // The reader stops: it accepts less than the others.
            Difference::Error { rows, .. } => (Some(*rows), Severity::Medium),
            // The reader returns a table, and it is another one.
            Difference::Fields { row, .. } | Difference::Value { row, .. } => (Some(*row), Severity::High),
            Difference::Rows { .. } => (None, Severity::High),
        };
        let text = match difference {
            // Not the reader's error: the model stopped following a reader that goes on.
            Difference::Error { error, .. } if error == csvguard::dialect::RUNAWAY => "the same lines read again and again, which this check does not follow to its end,".to_string(),
            Difference::Error { error, rows } => format!("an error after {} ({})", if *rows == 1 { "1 row".to_string() } else { format!("{rows} rows") }, visible(error, 120)),
            Difference::Rows { got, want } => format!("{got} rows instead of {want}"),
            Difference::Fields { row, got, want } => format!("row {} with {got} fields instead of {want}", row + 1),
            Difference::Value { row, field, got, want } => {
                let show = |value: &str| if show_values { quoted(value) } else { characters(value.chars().count()) };
                let got = got.as_deref().map(show).unwrap_or_else(|| "null".to_string());
                format!("row {} field {} is {got} instead of {}", row + 1, field + 1, show(want))
            }
        };
        let line = row.and_then(|row| lines.get(row).copied());
        match differences.iter_mut().find(|(t, _, _, _)| *t == text) {
            Some((_, _, _, readers)) => readers.push(reader.dialect.id()),
            None => differences.push((text, severity, line, vec![reader.dialect.id()])),
        }
    }

    // One finding per cause: the violation on the lines of the record where a
    // reader first differs, or the only kind of violation in the file.
    let mut explained = vec![false; report.violations.len()];
    let mut findings: Vec<(Option<usize>, Finding, usize)> = Vec::new();
    for (text, severity, line, readers) in differences {
        let next = line.and_then(|first| lines.iter().copied().find(|&l| l > first)).unwrap_or(usize::MAX);
        let on_record = line.and_then(|first| report.violations.iter().position(|v| (first..next).contains(&(v.line as usize))));
        let only_kind = report.violations.first().filter(|first| report.violations.iter().all(|v| v.rule == first.rule)).map(|_| 0);
        let cause = on_record.or(only_kind);
        let part = format!("{text} for {}", readers.join(", "));
        if let Some(index) = cause {
            explained[index] = true;
        }
        let key = cause.map(|index| report.violations[index].rule as usize);
        match findings.iter_mut().find(|(k, f, _)| *k == key && (key.is_some() || f.severity == severity)) {
            Some((_, found, parts)) => {
                *parts += 1;
                if *parts <= 4 {
                    found.message.push_str(&format!("; {part}"));
                }
                found.severity = found.severity.max(severity);
            }
            None => {
                let (rule, summary, at) = match cause {
                    Some(index) => {
                        let violation = &report.violations[index];
                        (csv_rule(violation.rule.code()), format!("{}; against the RFC 4180 table: ", violation.rule.summary()), Some(violation.line.max(1) as usize))
                    }
                    None if severity == Severity::High => ("csv/readers-disagree".to_string(), "against the RFC 4180 table: ".to_string(), line),
                    None => ("csv/reader-rejects".to_string(), "against the RFC 4180 table: ".to_string(), line),
                };
                findings.push((key, finding(rule, severity, format!("{summary}{part}"), at), 1));
            }
        }
    }
    let mut findings: Vec<Finding> = findings
        .into_iter()
        .map(|(_, mut found, parts)| {
            if parts > 4 {
                found.message.push_str(&format!("; and {} more", parts - 4));
            }
            found
        })
        .collect();

    // Outside the profile proven to be read identically, though every model
    // reads this file as the same table: notes.
    for (index, violation) in report.violations.iter().enumerate() {
        // A cause explains every violation of its rule.
        let rule_explained = report.violations.iter().zip(&explained).any(|(v, done)| *done && v.rule == violation.rule);
        if !explained[index] && !rule_explained {
            findings.push(note(violation, Severity::Low));
        }
    }
    findings
}

// ---- gitconfig ---------------------------------------------------------------

/// More `insteadOf` lines than this are not compared: the engine checks each
/// against every earlier one.
const GIT_MAX_INSTEAD_OF: usize = 2000;

fn gitconfig(content: &[u8], _show_values: bool) -> Vec<Finding> {
    let rewrites = content.split(|&b| b == b'\n').filter(|line| line.to_ascii_lowercase().windows(9).any(|w| w == b"insteadof")).count();
    if rewrites > GIT_MAX_INSTEAD_OF {
        return vec![not_checked("gitconfig", format_args!("{rewrites} insteadOf lines (more than {GIT_MAX_INSTEAD_OF})"), None)];
    }
    match gitconfig::lint::lint(content) {
        Err(error) => vec![finding("gitconfig/invalid".to_string(), Severity::Low, format!("git stops here (fatal: bad config line {}); nothing was compared", error.line()), Some(error.line().max(1)))],
        Ok(found) => found
            .iter()
            .map(|f| {
                // git dies on it, or a secret is in the file: high. git
                // silently does something else than the file says: medium.
                // Only other readers differ: a note.
                let severity = match format!("{:?}", f.hazard.severity()).as_str() {
                    "Breaks" | "Secret" => Severity::High,
                    "Silent" => Severity::Medium,
                    _ => Severity::Low,
                };
                finding(format!("gitconfig/{}", rules::name_of(&format!("{:?}", f.hazard))), severity, f.hazard.summary(), Some(f.line.max(1)))
            })
            .collect(),
    }
}

/// The git config hazards with a text for `explain`. A hazard the engine
/// adds later is still reported; it only has no entry here yet.
const GIT_HAZARDS: &[gitconfig::lint::Hazard] = {
    use gitconfig::lint::Hazard::*;
    &[
        SectionScanner, NulByte, HeaderCase, DottedSubsection, WhitespaceDialect, LoneCarriageReturn, LineContinuation, ContinuationGap, BackslashQuote, HeaderLineVariable, UnusualHeader, SubsectionEscape, HeaderComment, Valueless,
        ControlWhitespace, NotUtf8, InlineComment, QuotedOrEscaped, NoSection, ByteOrderMark, PlaintextPassword, IgnoredUrlSection, BadColor, ShortHexColor, UnknownGrepColor, CommentedHexColor, BadValue, OutOfRange, MergeAbort,
        UnknownCondition, GitdirPattern, UnknownKey, ShadowedAlias, OnbranchPattern, OptionalPath, ValuelessCrash, RewritesEveryUrl, ShadowedInsteadOf, CredentialGlob, BadAlias,
    ]
};

// ---- rule texts --------------------------------------------------------------

/// What a file rule means, in the words of the engine that reports it.
/// Rules that proofkit words itself are in [`rules::RULES`].
pub fn rule_text(id: &str) -> Option<String> {
    let (kind, name) = id.split_once('/')?;
    match kind {
        "dockerfile" => dockerguard::lint::rule(name).filter(|rule| rule.name == name).map(|rule| rule.summary.split_whitespace().collect::<Vec<_>>().join(" ")),
        "env" => dotenv_canon::Rule::ALL.iter().find(|rule| rule.name() == name).map(|rule| rule.summary().to_string()),
        "terraform" => {
            use hclguard::lint::Rule;
            [Rule::Syntax, Rule::ExponentNumber, Rule::EmptyHeredoc, Rule::StripMarker, Rule::NestingLimit].iter().find(|rule| rule.name() == name).map(|rule| rule.impact().to_string())
        }
        "toml" => tomlguard::Rule::from_code(name).map(|rule| format!("{}. Recorded parsers that reject it or read another value: {}.", rule.message(), rule.read_differently_by().join(", "))),
        "csv" => csvguard::Rule::ALL.iter().find(|rule| csv_rule(rule.code()) == id).map(|rule| format!("{}: {}", rule.summary(), rule.explain())),
        "gitconfig" => GIT_HAZARDS.iter().find(|hazard| rules::name_of(&format!("{hazard:?}")) == name).map(|hazard| hazard.summary().to_string()),
        _ => None,
    }
}

/// Every file rule an engine documents, as `(id, text)`, for `list rules`.
pub fn rule_texts() -> Vec<(String, String)> {
    let mut ids: Vec<String> = Vec::new();
    ids.extend(dockerguard::lint::RULES.iter().map(|rule| format!("dockerfile/{}", rule.name)));
    ids.extend(dotenv_canon::Rule::ALL.iter().map(|rule| format!("env/{}", rule.name())));
    {
        use hclguard::lint::Rule;
        ids.extend([Rule::Syntax, Rule::ExponentNumber, Rule::EmptyHeredoc, Rule::StripMarker, Rule::NestingLimit].iter().map(|rule| format!("terraform/{}", rule.name())));
    }
    ids.extend(tomlguard::Rule::ALL.iter().map(|rule| format!("toml/{}", rule.code())));
    ids.extend(csvguard::Rule::ALL.iter().map(|rule| csv_rule(rule.code())));
    ids.extend(GIT_HAZARDS.iter().map(|hazard| format!("gitconfig/{}", rules::name_of(&format!("{hazard:?}")))));
    ids.into_iter().filter(|id| rules::find(id).is_none()).filter_map(|id| rule_text(&id).map(|text| (id, text))).collect()
}

// ---- reports -----------------------------------------------------------------

/// A report lists at most this many findings of one rule and severity in
/// one file, and counts the rest: a file made of ten thousand copies of one
/// line says one thing.
pub const PER_RULE: usize = 100;

/// Whether `pattern` names `rule`: the rule id itself, or the start of it
/// followed by `*` (`csv/*`).
pub fn rule_matches(pattern: &str, rule: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(start) => rule.starts_with(start),
        None => pattern == rule,
    }
}

/// The findings in one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileReport {
    /// The path as it was named or found.
    pub path: String,
    /// The file kind it was read as.
    pub kind: &'static str,
    /// In file order; at most [`PER_RULE`] of one rule and severity.
    pub findings: Vec<Finding>,
    /// The findings beyond that: the rule, the severity, how many.
    pub omitted: Vec<(String, Severity, usize)>,
}

impl FileReport {
    /// Check `content` as a file of `kind`.
    pub fn new(path: &str, kind: &'static FileKind, content: &[u8], show_values: bool) -> FileReport {
        FileReport::of(path, kind.name, scan(kind.name, content, show_values).unwrap_or_default())
    }

    /// The report of these findings, which are in file order.
    pub fn of(path: &str, kind: &'static str, all: Vec<Finding>) -> FileReport {
        let mut report = FileReport { path: path.to_string(), kind, findings: Vec::new(), omitted: Vec::new() };
        for f in all {
            let seen = report.omitted.iter().position(|(rule, severity, _)| *rule == f.rule && *severity == f.severity);
            let index = seen.unwrap_or_else(|| {
                report.omitted.push((f.rule.clone(), f.severity, 0));
                report.omitted.len() - 1
            });
            report.omitted[index].2 += 1;
            if report.omitted[index].2 <= PER_RULE {
                report.findings.push(f);
            }
        }
        report.omitted.retain_mut(|(_, _, count)| {
            *count = count.saturating_sub(PER_RULE);
            *count > 0
        });
        report
    }

    /// Leave out the findings of the rules that `patterns` name (see
    /// [`rule_matches`]). Returns how many that were.
    pub fn disable(&mut self, patterns: &[String]) -> usize {
        let named = |rule: &str| patterns.iter().any(|pattern| rule_matches(pattern, rule));
        let before = self.findings.len() + self.omitted.iter().map(|(_, _, count)| count).sum::<usize>();
        self.findings.retain(|f| !named(&f.rule));
        self.omitted.retain(|(rule, _, _)| !named(rule));
        before - self.findings.len() - self.omitted.iter().map(|(_, _, count)| count).sum::<usize>()
    }

    /// Whether a finding at or above `fail_on` is in the file.
    pub fn fails(&self, fail_on: Severity) -> bool {
        self.findings.iter().any(|f| f.severity >= fail_on)
    }

    /// The machine-readable form: every finding, notes included.
    pub fn to_json(&self, fail_on: Severity) -> Json {
        let findings = self
            .findings
            .iter()
            .map(|f| {
                let mut pairs = vec![("rule", json::s(f.rule.as_str())), ("severity", json::s(f.severity.as_str())), ("message", json::s(f.message.as_str()))];
                if let Some(line) = f.line {
                    pairs.push(("line", json::n(line)));
                }
                json::obj(pairs)
            })
            .collect();
        let mut pairs = vec![("path", json::s(self.path.as_str())), ("kind", json::s(self.kind)), ("ok", Json::Bool(!self.fails(fail_on))), ("findings", json::arr(findings))];
        if !self.omitted.is_empty() {
            let omitted = self.omitted.iter().map(|(rule, severity, count)| json::obj(vec![("rule", json::s(rule.as_str())), ("severity", json::s(severity.as_str())), ("count", json::n(*count))]));
            pairs.push(("omitted", json::arr(omitted.collect())));
        }
        json::obj(pairs)
    }

    /// The human-readable form of the findings at or above `least`:
    /// `path:line  severity  rule`, and the message under it. More than
    /// three findings of one rule are counted, not listed.
    pub fn render(&self, least: Severity, color: bool) -> String {
        const LISTED: usize = 3;
        let mut out = String::new();
        let mut seen: Vec<(&str, usize, Vec<usize>)> = Vec::new();
        let path = visible(&self.path, 200);
        for f in self.findings.iter().filter(|f| f.severity >= least) {
            let index = match seen.iter().position(|(rule, _, _)| *rule == f.rule) {
                Some(index) => index,
                None => {
                    seen.push((&f.rule, 0, Vec::new()));
                    seen.len() - 1
                }
            };
            seen[index].1 += 1;
            if seen[index].1 > LISTED {
                seen[index].2.extend(f.line);
                continue;
            }
            let place = match f.line {
                Some(line) => format!("{path}:{line}"),
                None => path.clone(),
            };
            let (place, severity) = if color {
                let code = match f.severity {
                    Severity::High => "1;31",
                    Severity::Medium => "33",
                    Severity::Low => "2",
                };
                (format!("\x1b[1m{place}\x1b[0m"), format!("\x1b[{code}m{}\x1b[0m", f.severity.as_str()))
            } else {
                (place, f.severity.as_str().to_string())
            };
            out.push_str(&format!("{place}  {severity}  {}\n", f.rule));
            out.push_str(&wrap(&visible(&f.message, 600), 4, WIDTH));
        }
        for (rule, severity, count) in &self.omitted {
            if let Some(entry) = seen.iter_mut().find(|(seen, _, _)| seen == rule).filter(|_| *severity >= least) {
                entry.1 += count;
            }
        }
        for (rule, count, lines) in seen.iter().filter(|(_, count, _)| *count > LISTED) {
            let mut places: Vec<String> = lines.iter().take(8).map(usize::to_string).collect();
            if count - LISTED > places.len() {
                places.push("...".to_string());
            }
            let on = if lines.is_empty() { String::new() } else { format!(" (lines {})", places.join(", ")) };
            out.push_str(&format!("{path}  {} more of {rule}{on}\n", thousands(count - LISTED)));
        }
        out
    }

    /// The findings at or above `least` as GitHub Actions annotations.
    pub fn github(&self, least: Severity) -> String {
        let level = |severity: Severity| match severity {
            Severity::High => "error",
            Severity::Medium => "warning",
            Severity::Low => "notice",
        };
        let mut out = String::new();
        for f in self.findings.iter().filter(|f| f.severity >= least) {
            out.push_str(&annotation(level(f.severity), &self.path, f.line, &f.rule, &visible(&f.message, 600)));
        }
        for (rule, severity, count) in self.omitted.iter().filter(|(_, severity, _)| *severity >= least) {
            out.push_str(&annotation(level(*severity), &self.path, None, rule, &format!("{} more findings of this rule in the file", thousands(*count))));
        }
        out
    }
}

/// One GitHub Actions workflow command that annotates a file.
fn annotation(level: &str, path: &str, line: Option<usize>, title: &str, message: &str) -> String {
    // Workflow commands end at a line break and split properties at , and :
    let data = |text: &str| text.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A");
    let property = |text: &str| data(text).replace(':', "%3A").replace(',', "%2C");
    let line = line.map(|line| format!(",line={line}")).unwrap_or_default();
    format!("::{level} file={}{line},title={}::{}\n", property(path), property(title), data(message))
}

/// A file that a walk found and left alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    /// The path as it was found.
    pub path: String,
    /// The file kind its name says it is.
    pub kind: &'static str,
    /// Why it was not read, as a few words: `over 4 MiB`.
    pub why: String,
}

impl Skipped {
    /// The machine-readable form: no `ok`, because nothing was decided.
    pub fn to_json(&self) -> Json {
        json::obj(vec![("path", json::s(self.path.as_str())), ("kind", json::s(self.kind)), ("skipped", json::s(self.why.as_str()))])
    }

    /// As a GitHub Actions annotation.
    pub fn github(&self) -> String {
        annotation("notice", &self.path, None, "not checked", &format!("{}; name the file to check it anyway", visible(&self.why, 200)))
    }
}

/// What a run found, for the last line of the human-readable output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// Files read and checked.
    pub checked: usize,
    /// Files with a finding that is shown.
    pub files: usize,
    /// Shown findings by severity: low, medium, high.
    pub shown: [usize; 3],
    /// Notes that were not shown.
    pub hidden: usize,
}

impl Totals {
    /// Count one file's findings; those below `least` are hidden.
    pub fn add(&mut self, report: &FileReport, least: Severity) {
        self.checked += 1;
        let listed = report.findings.iter().map(|f| (f.severity, 1));
        let counted = report.omitted.iter().map(|(_, severity, count)| (*severity, *count));
        let mut any = false;
        for (severity, count) in listed.chain(counted) {
            if severity >= least {
                self.shown[severity as usize] += count;
                any = true;
            } else {
                self.hidden += count;
            }
        }
        self.files += usize::from(any);
    }

    /// One sentence: how many findings, in how many files.
    pub fn sentence(&self) -> String {
        let plural = |count: usize, word: &str| if count == 1 { format!("1 {word}") } else { format!("{} {word}s", thousands(count)) };
        let total: usize = self.shown.iter().sum();
        let mut text = if total == 0 {
            format!("{} checked: no findings.", plural(self.checked, "file"))
        } else {
            let parts: Vec<String> = [(2, "high"), (1, "medium"), (0, "low")].iter().filter(|(index, _)| self.shown[*index] > 0).map(|(index, name)| format!("{} {name}", thousands(self.shown[*index]))).collect();
            format!("{} in {} of {} checked: {}.", plural(total, "finding"), thousands(self.files), plural(self.checked, "file"), parts.join(", "))
        };
        if self.hidden > 0 {
            text.push_str(&format!(" {} not shown (--notes).", plural(self.hidden, "note")));
        }
        text
    }
}

/// A path as a SARIF artifact URI: relative stays relative, with `/`
/// separators and percent-encoding.
fn sarif_uri(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut uri = String::new();
    if path.starts_with('/') {
        uri.push_str("file://");
    } else if path.as_bytes().get(1) == Some(&b':') {
        uri.push_str("file:///");
    }
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~') || (byte == b':' && !uri.is_empty()) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// One SARIF 2.1.0 log, the format code scanning services ingest: the
/// findings at or above `least` as results; the files that were left alone
/// and the paths that could not be read (`problems`: path and reason) as
/// notifications of the run.
pub fn sarif(reports: &[FileReport], skipped: &[Skipped], problems: &[(String, String)], least: Severity) -> Json {
    let level = |severity: Severity| match severity {
        Severity::High => "error",
        Severity::Medium => "warning",
        Severity::Low => "note",
    };
    let text = |text: &str| json::obj(vec![("text", json::s(text))]);
    let location = |path: &str, line: Option<usize>| {
        let mut physical = vec![("artifactLocation", json::obj(vec![("uri", json::s(sarif_uri(path)))]))];
        if let Some(line) = line {
            physical.push(("region", json::obj(vec![("startLine", json::n(line.max(1)))])));
        }
        json::arr(vec![json::obj(vec![("physicalLocation", json::obj(physical))])])
    };
    let mut rule_ids: Vec<&str> = Vec::new();
    let mut rule_objects: Vec<Json> = Vec::new();
    let mut results: Vec<Json> = Vec::new();
    for report in reports {
        let listed = report.findings.iter().map(|f| (f.rule.as_str(), f.severity, f.message.clone(), f.line));
        let counted = report.omitted.iter().map(|(rule, severity, count)| (rule.as_str(), *severity, format!("{} more findings of this rule in the file", thousands(*count)), None));
        for (rule, severity, message, line) in listed.chain(counted).filter(|(_, severity, _, _)| *severity >= least) {
            let index = match rule_ids.iter().position(|id| *id == rule) {
                Some(index) => index,
                None => {
                    let (title, detail) = match explain(rule) {
                        Some(explanation) => (explanation.title, explanation.detail),
                        None => (rule.to_string(), String::new()),
                    };
                    let mut pairs = vec![("id", json::s(rule)), ("shortDescription", text(&title))];
                    if !detail.is_empty() {
                        pairs.push(("fullDescription", text(&detail)));
                        pairs.push(("help", text(&detail)));
                    }
                    rule_ids.push(rule);
                    rule_objects.push(json::obj(pairs));
                    rule_ids.len() - 1
                }
            };
            results.push(json::obj(vec![
                ("ruleId", json::s(rule)),
                ("ruleIndex", json::n(index)),
                ("level", json::s(level(severity))),
                ("message", text(&message)),
                ("locations", location(&report.path, line)),
            ]));
        }
    }
    let mut notifications: Vec<Json> = Vec::new();
    for file in skipped {
        notifications.push(json::obj(vec![("level", json::s("note")), ("message", text(&format!("not checked: {}", file.why))), ("locations", location(&file.path, None))]));
    }
    for (path, problem) in problems {
        notifications.push(json::obj(vec![("level", json::s("error")), ("message", text(&format!("not read: {problem}"))), ("locations", location(path, None))]));
    }
    let driver = json::obj(vec![
        ("name", json::s("proofkit")),
        ("version", json::s(crate::VERSION)),
        ("informationUri", json::s("https://github.com/Perdume/proofworks/tree/main/crates/proofkit")),
        ("rules", json::arr(rule_objects)),
    ]);
    let invocation = json::obj(vec![("executionSuccessful", Json::Bool(problems.is_empty())), ("toolExecutionNotifications", json::arr(notifications))]);
    json::obj(vec![
        ("$schema", json::s("https://json.schemastore.org/sarif-2.1.0.json")),
        ("version", json::s("2.1.0")),
        ("runs", json::arr(vec![json::obj(vec![("tool", json::obj(vec![("driver", driver)])), ("invocations", json::arr(vec![invocation])), ("results", json::arr(results))])])),
    ])
}

/// What a rule means: from [`rules::RULES`], or for a file rule from the
/// engine that reports it.
pub struct Explanation {
    /// The rule id.
    pub id: String,
    /// The severity of every finding with this rule, when it has just one.
    pub severity: Option<Severity>,
    /// One line: what was found.
    pub title: String,
    /// Who reads it how, and why that matters.
    pub detail: String,
}

impl Explanation {
    /// The machine-readable form: `rule`, `severity` when the rule has just
    /// one, `title` and `detail`.
    pub fn to_json(&self) -> Json {
        let mut pairs = vec![("rule", json::s(self.id.as_str()))];
        if let Some(severity) = self.severity {
            pairs.push(("severity", json::s(severity.as_str())));
        }
        pairs.push(("title", json::s(self.title.as_str())));
        pairs.push(("detail", json::s(self.detail.as_str())));
        json::obj(pairs)
    }
}

/// Every rule: the ones proofkit words itself, then the file rules in the
/// words of their engines.
pub fn all_rules() -> Vec<Explanation> {
    let mut all: Vec<Explanation> = rules::RULES.iter().filter_map(|rule| explain(rule.id)).collect();
    all.extend(rule_texts().into_iter().filter_map(|(id, _)| explain(&id)));
    all
}

/// The explanation of any rule id `check` or `scan` can report.
pub fn explain(id: &str) -> Option<Explanation> {
    if let Some(rule) = rules::find(id) {
        return Some(Explanation { id: id.to_string(), severity: Some(rule.severity), title: rule.title.to_string(), detail: rule.detail.to_string() });
    }
    let title = rule_text(id)?;
    let kind = find(id.split('/').next().unwrap_or(""))?;
    let detail = format!("Reported by 'proofkit scan' in {}. The readers behind it: {}.", kind.files, kind.readers);
    Some(Explanation { id: id.to_string(), severity: None, title, detail })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules_of(kind: &str, content: &str) -> Vec<(String, Option<usize>, Severity)> {
        rules_of_bytes(kind, content.as_bytes())
    }

    fn rules_of_bytes(kind: &str, content: &[u8]) -> Vec<(String, Option<usize>, Severity)> {
        scan(kind, content, false).unwrap().into_iter().map(|f| (f.rule, f.line, f.severity)).collect()
    }

    #[test]
    fn files_are_recognised_by_name() {
        for (path, kind) in [
            ("Dockerfile", "dockerfile"),
            ("docker/Dockerfile.prod", "dockerfile"),
            ("Dockerfile.arm64", "dockerfile"),
            ("Containerfile.dev", "dockerfile"),
            ("api.dockerfile", "dockerfile"),
            ("Containerfile", "dockerfile"),
            (".env", "env"),
            ("config/.env.production", "env"),
            (".env.example", "env"),
            ("prod.env", "env"),
            ("infra/main.tf", "terraform"),
            ("vars.tfvars", "terraform"),
            (".terraform.lock.hcl", "terraform"),
            ("Cargo.toml", "toml"),
            ("package.json", "json"),
            (".env.json", "json"),
            ("data/export.CSV", "csv"),
            (".gitmodules", "gitconfig"),
            ("C:\\repo\\.gitconfig", "gitconfig"),
        ] {
            assert_eq!(detect(path).map(|k| k.name), Some(kind), "{path}");
        }
        for path in ["Dockerfile.dockerignore", "util/dockerfile.py", "Dockerfile.md", ".envrc", ".env.local.php", ".env.gpg", "README.md", "main.rs", "env", "notes.txt", ".git/config"] {
            assert!(detect(path).is_none(), "{path}");
        }
    }

    #[test]
    fn a_user_inside_a_heredoc_is_not_an_instruction() {
        let found = rules_of("dockerfile", "FROM alpine\nRUN <<EOF\necho hi\nUSER app\nEOF\n");
        assert!(found.contains(&("dockerfile/heredoc-phantom-instruction".to_string(), Some(4), Severity::High)), "{found:?}");
        assert!(found.contains(&("dockerfile/runs-as-root".to_string(), Some(1), Severity::High)), "{found:?}");
        assert!(rules_of("dockerfile", "FROM alpine\nUSER app\nCMD [\"true\"]\n").is_empty());
    }

    #[test]
    fn a_root_image_is_a_note_until_a_scanner_is_misled() {
        // No USER at all, or USER root: every scanner sees the same thing.
        assert_eq!(rules_of("dockerfile", "FROM alpine\nCMD [\"true\"]\n"), [("dockerfile/runs-as-root".to_string(), Some(1), Severity::Low)]);
        assert_eq!(rules_of("dockerfile", "FROM alpine\nUSER root\n"), [("dockerfile/runs-as-root".to_string(), Some(2), Severity::Low)]);
        // uid 0 in a spelling a check for "root" or "0" misses.
        assert_eq!(rules_of("dockerfile", "FROM alpine\nUSER +0\n"), [("dockerfile/runs-as-root".to_string(), Some(2), Severity::High)]);
        // docker build fails: nothing is built from the file.
        assert_eq!(rules_of("dockerfile", "FROM alpine\nFROBNICATE x\nUSER app\n"), [("dockerfile/unknown-instruction".to_string(), Some(2), Severity::Low)]);
    }

    #[test]
    fn env_keys_the_loaders_split_on() {
        let found = scan("env", b"A=1\nPASS=p@ss#word\nKEY= # set me\n", false).unwrap();
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!((found[0].rule.as_str(), found[0].line, found[0].severity), ("env/unquoted-hash", Some(2), Severity::High));
        assert_eq!(found[0].message, "PASS: python, godotenv, compose, dotenvy read 9 characters; npm, node read 4 characters");
        assert_eq!((found[1].rule.as_str(), found[1].line), ("env/comment-after-empty", Some(3)));
        assert!(scan("env", b"A=1\nB=two\n", false).unwrap().is_empty());
    }

    #[test]
    fn text_that_is_not_utf8_is_not_compared() {
        // A Latin-1 comment: some loaders decode the file anyway, and what
        // they make of it is not modelled. Not a clean file.
        assert_eq!(rules_of_bytes("env", b"A=1\n# caf\xe9\nPASS=p@ss#word\n"), [("env/not-checked".to_string(), Some(2), Severity::Medium)]);
        assert_eq!(rules_of_bytes("toml", b"a = 1\n\nname = \"caf\xe9\"\n"), [("toml/not-checked".to_string(), Some(3), Severity::Medium)]);
        assert_eq!(rules_of_bytes("json", b"{\"a\": 1,\n \"name\": \"caf\xe9\", \"id\": 9007199254740993}"), [("json/not-checked".to_string(), Some(2), Severity::Medium)]);
        assert_eq!(rules_of_bytes("json", b"{\n // jsonc\n \"name\": \"caf\xe9\",\n}"), [("json/not-checked".to_string(), Some(3), Severity::Medium)]);
        let message = &scan("json", b"[\"\xff\"]", false).unwrap()[0].message;
        assert_eq!(message, "not checked: the file is not UTF-8 text");
        // Bytes that no reader takes as the format stay a note: nothing reads them.
        assert_eq!(rules_of_bytes("json", b"\xff\xfe{\0"), [("json/invalid".to_string(), Some(1), Severity::Low)]);
        assert_eq!(rules_of_bytes("toml", b"\x00\x01\xff = \n"), [("toml/invalid".to_string(), Some(1), Severity::Low)]);
    }

    #[test]
    fn json_that_some_readers_decode_first_is_compared() {
        let mark = |text: &[u8]| [b"\xef\xbb\xbf", text].concat();
        let found = |rule: &str, line: usize, severity: Severity| (format!("json/{rule}"), Some(line), severity);
        // Saved by an editor that writes the mark: Python (given the bytes),
        // fetch and require read the file, and round its numbers or do not.
        assert_eq!(rules_of_bytes("json", &mark(b"{\n \"id\": 9007199254740993}")), [found("byte-order-mark", 1, Severity::Medium), found("unsafe-integer", 2, Severity::High)]);
        assert_eq!(rules_of_bytes("json", &mark(b"{\"a\": 1}")), [found("byte-order-mark", 1, Severity::Medium)]);
        assert_eq!(rules_of_bytes("json", &mark(b"[1,\n\"caf\xe9\"]")), [found("byte-order-mark", 1, Severity::Medium), found("not-checked", 2, Severity::Medium)]);
        // A JSONC reader drops the mark as well: the values are compared as
        // without it, and strict parsers refuse the file for its comments.
        assert_eq!(rules_of_bytes("json", &mark(b"{ // c\n \"id\": 9007199254740993,\n}")), [found("not-strict", 1, Severity::Low), found("unsafe-integer", 2, Severity::High)]);
        assert_eq!(rules_of_bytes("json", &mark(b"{oops}")), [found("invalid", 1, Severity::Low)]);
        // Python alone reads UTF-16 and UTF-32.
        assert_eq!(rules_of_bytes("json", b"\xff\xfe{\0}\0"), [found("utf16-or-utf32", 1, Severity::Medium)]);
        assert_eq!(rules_of_bytes("json", b"[\x001\0]\0"), [found("utf16-or-utf32", 1, Severity::Medium)]);
        for rule in ["json/byte-order-mark", "json/utf16-or-utf32"] {
            assert!(explain(rule).is_some_and(|e| e.severity == Some(Severity::Medium)), "{rule}");
        }
    }

    #[test]
    fn values_are_shown_only_on_request() {
        let hidden = scan("env", b"PASS=p@ss#word\n", false).unwrap();
        assert!(hidden.iter().all(|f| !f.message.contains("p@ss")), "{hidden:?}");
        let shown = scan("env", b"PASS=p@ss#word\n", true).unwrap();
        assert_eq!(shown[0].message, "PASS is \"p@ss#word\" for python, godotenv, compose, dotenvy; \"p@ss\" for npm, node");

        let csv = b"id,name\r\n1,\"secret\r\ncell\"\r\n";
        let hidden = scan("csv", csv, false).unwrap();
        assert!(hidden.iter().all(|f| !f.message.contains("secret")), "{hidden:?}");
        assert!(scan("csv", csv, true).unwrap().iter().any(|f| f.message.contains("secret")));

        let json = b"{\"id\": 9007199254740993}";
        assert!(!scan("json", json, false).unwrap()[0].message.contains("9007199254740993"));
        assert!(scan("json", json, true).unwrap()[0].message.contains("9007199254740993"));
    }

    #[test]
    fn terraform_a_scanner_cannot_read() {
        let found = rules_of("terraform", "variable \"t\" {\n  default = 1e3\n}\n");
        assert_eq!(found, [("terraform/exponent-number".to_string(), Some(2), Severity::Medium)]);
        // Terraform refuses it too: a note.
        assert_eq!(rules_of("terraform", "variable \"t\" {\n")[0], ("terraform/syntax-error".to_string(), Some(2), Severity::Low));
        assert!(rules_of("terraform", "variable \"t\" {\n  default = 1000\n}\n").is_empty());
    }

    #[test]
    fn toml_older_parsers_reject() {
        let found = rules_of("toml", "a = 1\npoint = { x = 1, }\n");
        assert_eq!(found, [("toml/requires-1.1".to_string(), Some(2), Severity::Medium)]);
        // What every pyproject.toml does and only TOML 0.5 parsers refuse: notes.
        assert_eq!(rules_of("toml", "dev = [\"pytest\", { include-group = \"test\" }]\n[tool.setuptools.package-dir]\n\"\" = \"src\"\n"), [("toml/mixed-array".to_string(), Some(1), Severity::Low), ("toml/empty-key".to_string(), Some(3), Severity::Low)]);
        assert_eq!(rules_of("toml", "a = \n"), [("toml/invalid".to_string(), Some(1), Severity::Low)]);
        assert!(rules_of("toml", "a = 1\n[b]\nc = \"d\"\n").is_empty());
    }

    #[test]
    fn json_values_and_json_with_comments() {
        assert_eq!(rules_of("json", "{\n  \"a\": 1,\n  \"id\": 9007199254740993\n}"), [("json/unsafe-integer".to_string(), Some(3), Severity::High)]);
        assert_eq!(rules_of("json", "{\n  \"a\": 1,\n  oops\n}"), [("json/invalid".to_string(), Some(3), Severity::Low)]);
        // tsconfig.json style: a note, and the values inside are still checked.
        let found = rules_of("json", "{\n  // comment\n  \"id\": 9007199254740993, /* why */\n  \"list\": [1, 2,],\n}\n");
        assert_eq!(found, [("json/not-strict".to_string(), Some(2), Severity::Low), ("json/unsafe-integer".to_string(), Some(3), Severity::High)]);
        assert!(rules_of("json", "{\"url\": \"http://example.com/a//b\", \"n\": [1, 2]}").is_empty());
        // Several of one hazard are one finding, at the first.
        let found = scan("json", b"[1,\n 9007199254740993,\n 9007199254740995]", false).unwrap();
        assert_eq!((found.len(), found[0].line), (1, Some(2)));
        assert!(found[0].message.ends_with("(2 in this file)"), "{}", found[0].message);
    }

    #[test]
    fn json_python_reads_and_the_others_reject() {
        // NaN: Python's json module reads the file, so readers do disagree.
        assert_eq!(rules_of("json", "{\"a\": 1,\n \"x\": NaN, \"y\": -Infinity}"), [("json/nan-infinity-literal".to_string(), Some(2), Severity::Medium)]);
        // NaN in a file that is broken anyway: nobody reads it.
        assert_eq!(rules_of("json", "{\"x\": NaN, oops}")[0].0, "json/invalid");
        // The word inside a string is text.
        assert!(rules_of("json", "{\"x\": \"NaN\", \"y\": \"Infinity\"}").is_empty());
        // A surrogate escape without its pair.
        assert_eq!(rules_of("json", "[\"ok \\ud83d\\ude00\",\n \"\\ud83d\"]"), [("json/lone-surrogate".to_string(), Some(2), Severity::High)]);
        // The literal at any depth: compared, at its line. Past the depth all
        // three read CPython 3.13 refuses the file as well, and 3.14 reads it.
        let nested = |levels: usize| format!("{}\nNaN{}", "[".repeat(levels), "]".repeat(levels));
        for levels in [128, 129, jsonguard::NESTING_ALL_READ] {
            assert_eq!(rules_of("json", &nested(levels)), [("json/nan-infinity-literal".to_string(), Some(2), Severity::Medium)], "{levels}");
        }
        assert_eq!(
            rules_of("json", &nested(jsonguard::NESTING_ALL_READ + 1)),
            [("json/deep-nesting".to_string(), Some(1), Severity::Medium), ("json/nan-infinity-literal".to_string(), Some(2), Severity::Medium)]
        );
    }

    #[test]
    fn json_deep_files_are_compared() {
        let all_read = jsonguard::NESTING_ALL_READ;
        // A level per line: the finding is on the line of the bracket that
        // opens one level more than all three read.
        let deep = |levels: usize| format!("{}1{}", "{\"a\":\n".repeat(levels), "}".repeat(levels));
        assert!(rules_of("json", &deep(all_read)).is_empty());
        assert_eq!(rules_of("json", &deep(all_read + 1)), [("json/deep-nesting".to_string(), Some(all_read + 1), Severity::Medium)]);
        let found = scan("json", deep(20_000).as_bytes(), true).unwrap();
        assert_eq!(found[0].message, "nested 20,000 levels deep, past the 9,998 that Go, Python and JavaScript all read", "no value to show");
        // Other hazards down there are found too, each at its own line.
        let both = format!("{}[-0, 9007199254740993]{}", "[\n".repeat(all_read + 5), "]".repeat(all_read + 5));
        let rules: Vec<(String, Option<usize>, Severity)> = rules_of("json", &both);
        assert!(rules.contains(&("json/unsafe-integer".to_string(), Some(all_read + 6), Severity::High)), "{rules:?}");
        assert!(rules.contains(&("json/deep-nesting".to_string(), Some(all_read + 1), Severity::Medium)), "{rules:?}");
        // With comments, as a JSONC reader sees it.
        let jsonc = format!("// deep\n{}1{}", "[".repeat(all_read + 1), "]".repeat(all_read + 1));
        assert_eq!(rules_of("json", &jsonc).iter().map(|(rule, line, _)| (rule.as_str(), *line)).collect::<Vec<_>>(), [("json/not-strict", Some(1)), ("json/deep-nesting", Some(2))]);
    }

    #[test]
    fn stripping_jsonc_keeps_strings_and_lines() {
        assert_eq!(strip_jsonc("{\"a\": \"// not a comment\", \"b\": \"x\\\"/*\"}"), "{\"a\": \"// not a comment\", \"b\": \"x\\\"/*\"}");
        assert_eq!(strip_jsonc("[1, /* a\nb */ 2,\n]"), "[1, \n 2 \n]");
        assert_eq!(strip_jsonc("{} // end"), "{} ");
        // Unterminated pieces must not panic or loop.
        for text in ["\"abc", "/* abc", "//", "\"\\", "[1,", "/", "\"\\u12", "N", "-", "Infinit"] {
            let _ = strip_jsonc(text);
            let _ = json_places(text.as_bytes());
            let _ = scan("json", text.as_bytes(), true);
        }
    }

    #[test]
    fn csv_one_reader_gets_another_table() {
        let found = scan("csv", b"id,name\r\n1,\"a\r\nb\"\r\n", false).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].rule.as_str(), found[0].severity, found[0].line), ("csv/bare-carriage-return", Severity::High, Some(2)));
        assert_eq!(found[0].message, "carriage return outside a CRLF line break; against the RFC 4180 table: row 2 field 2 is 3 characters instead of 4 characters for go");
        assert!(scan("csv", b"id,name\r\n1,\"a\r\nb\"\r\n", true).unwrap()[0].message.ends_with("row 2 field 2 is \"a\\nb\" instead of \"a\\r\\nb\" for go"));
        // One finding for one cause, whatever each reader makes of it. A
        // reader that only stops accepts less than the others: medium.
        let found = scan("csv", b"a,b\nc,d\ne\n", false).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].rule.as_str(), found[0].line), ("csv/ragged-row", Some(3)));
        assert!(found[0].message.contains("an error after 2 rows") && found[0].message.contains(" for go"), "{}", found[0].message);
        assert!(scan("csv", b"id,name\r\n1,a\r\n2,b\r\n", false).unwrap().is_empty());
        assert!(scan("csv", b"id,name\n1,a\n2,\n", false).unwrap().is_empty());
        // pandas loses a blank of the row that its next 256 KiB start in.
        assert_eq!(rules_of("csv", &"   a,b\n".repeat(40_000)), [("csv/pandas-chunk-boundary".to_string(), Some(37_450), Severity::High)]);
        // Bytes that are not UTF-8: the readers split by construction.
        assert_eq!(rules_of("csv", "a,b\n")[..], []);
        assert_eq!(rules_of_bytes("csv", b"a,\xff\n\0\n"), [("csv/not-utf8".to_string(), Some(1), Severity::Medium)]);
    }

    #[test]
    fn csv_with_another_delimiter_is_not_compared() {
        // Semicolons, and commas as decimal points: ragged by commas, a table by semicolons.
        let found = scan("csv", b"name;price;qty\nnut;1,5;3\nbolt;2;10\n", false).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].rule.as_str(), found[0].severity), ("csv/not-comma-separated", Severity::Low));
        assert_eq!(found[0].message, "the fields are separated by ';' (3 columns that way), not by commas; nothing was compared");
        assert_eq!(rules_of("csv", "a\tb\tc\n1\t2\t3\n"), [("csv/not-comma-separated".to_string(), Some(1), Severity::Low)]);
        // A comma-separated table stays one, whatever papaparse guesses.
        let found = rules_of("csv", "a;b;c,d\ne;f;g,h\n");
        assert!(found.iter().any(|(rule, _, severity)| rule == "csv/papaparse-other-delimiter" && *severity == Severity::High), "{found:?}");
    }

    #[test]
    fn gitconfig_secrets_and_silent_misreadings() {
        let found = rules_of("gitconfig", "[submodule \"lib\"]\n\tpath = lib\n\turl = https://user:hunter2@example.com/lib.git\n");
        assert_eq!(found, [("gitconfig/plaintext-password".to_string(), Some(3), Severity::High)]);
        assert_eq!(rules_of("gitconfig", "[core\n")[0], ("gitconfig/invalid".to_string(), Some(1), Severity::Low));
        assert!(rules_of("gitconfig", "[submodule \"lib\"]\n\tpath = lib\n\turl = https://example.com/lib.git\n").is_empty());
        // The password itself never reaches the report.
        let report = scan("gitconfig", b"[remote \"o\"]\n\turl = https://user:hunter2@example.com/x.git\n", true).unwrap();
        assert!(report.iter().all(|f| !f.message.contains("hunter2")));
    }

    #[test]
    fn what_an_engine_cannot_take_in_is_reported_not_run() {
        // Each of these is small, and without the guard aborts the process,
        // exhausts memory or runs for minutes.
        let key = format!("{} = 1\n", vec!["a"; 100_000].join("."));
        assert_eq!(rules_of("toml", &key), [("toml/not-checked".to_string(), Some(1), Severity::Medium)]);
        let header = format!("x = 1\n[{}]\n", vec!["\"a.b\""; 100_000].join(" . "));
        assert_eq!(rules_of("toml", &header), [("toml/not-checked".to_string(), Some(2), Severity::Medium)]);
        let inline = format!("a = {{ {} = 1 }}\n", vec!["b"; 100_000].join("."));
        assert_eq!(rules_of("toml", &inline)[0].0, "toml/not-checked");
        let nested = format!("A=1\nK={}x{}\n", "${A:-".repeat(200_000), "}".repeat(200_000));
        assert_eq!(rules_of("env", &nested), [("env/not-checked".to_string(), Some(2), Severity::Medium)]);
        // A value may refer to an earlier one ten times over: eight such lines are a
        // gigabyte to a loader that expands them. The engine follows a megabyte.
        let mut chain = String::from("V0=aaaaaaaaaa\n");
        for i in 1..=8 {
            chain += &format!("V{i}={}\n", format!("${{V{}}}", i - 1).repeat(10));
        }
        let found = scan("env", chain.as_bytes(), false).unwrap();
        assert_eq!((found.len(), found[0].rule.as_str(), found[0].severity), (1, "env/not-checked", Severity::Medium));
        assert!(found[0].message.starts_with("not checked: expansion too large to model"), "{}", found[0].message);
        // Thirty references around a long text: every level reads the text again.
        let around = format!("A={}{}{}\n", "${A:-".repeat(30), "x".repeat(1 << 16), "}".repeat(30));
        let found = scan("env", around.as_bytes(), false).unwrap();
        assert_eq!((found.len(), found[0].rule.as_str()), (1, "env/not-checked"));
        assert!(found[0].message.starts_with("not checked: interpolation too deep to model"), "{}", found[0].message);
        let rewrites = format!("[url \"https://e.example/\"]\n{}", (0..120_000).map(|i| format!("\tinsteadOf = x{i}\n")).collect::<String>());
        assert_eq!(rules_of("gitconfig", &rewrites), [("gitconfig/not-checked".to_string(), None, Severity::Medium)]);
        // JSON is read at any depth (json_deep_files_are_compared).
        let deep = format!("{}1{}", "[".repeat(200), "]".repeat(200));
        assert!(rules_of("json", &deep).is_empty());
        let tall = format!("x = {}1{}\n", "[".repeat(200), "]".repeat(200));
        assert_eq!(rules_of("terraform", &tall)[0].0, "terraform/not-checked");

        // What real files do stays far inside the limits.
        assert_eq!(toml_key_parts("a.b.c = 1.5 # x.y.z.w\ns = \"1.2.3.4.5\"\nt = '''a.b\n.c.d.e'''\n[x.y]\nv = [1.5, 2.5, 3.5]\n"), (3, 1));
        assert_eq!(toml_key_parts("s = \"\"\"\n\"\"\"\n[a.b.c.d]\n"), (4, 3));
        assert_eq!(env_nesting("A=${B:-${C:-x}}\nD=${E}${F}\n"), (2, 1));
        // A comment block that never ends: two loader models recurse on each line.
        let comments = format!("A=1\n{}B=2\n", "# c\n\n \t\n".repeat(40_000));
        let found = scan("env", comments.as_bytes(), false).unwrap();
        assert_eq!((found.len(), found[0].rule.as_str(), found[0].line), (1, "env/not-checked", Some(2)));
        assert_eq!(found[0].message, "not checked: 40,000 comment lines in a row (more than 1,000)");
        assert_eq!(env_comment_run("# a\n#b\n\nA=1 # not a comment line\n  # c\n\r\n\t#d\n# e\nB=2\n#f"), (3, 5));
        assert_eq!(env_comment_run("A=1\n"), (0, 1));
        assert!(scan("env", format!("{}A=1\n", "# licence\n".repeat(1000)).as_bytes(), false).unwrap().is_empty());
        assert!(rules_of("env", "A=${B:-${C:-x}}\n").iter().all(|(rule, _, _)| rule != "env/not-checked"));
        for text in ["\"", "'", "\"\"\"", "'''", "\"\\", "a.", ".", "\"\"\"\\"] {
            let _ = toml_key_parts(text);
        }

        // A file left unread for its size: a finding where no real file is that large.
        assert!(find("dockerfile").unwrap().too_large(4, "").is_some_and(|f| f.rule == "dockerfile/not-checked" && f.severity == Severity::Medium && f.message == "not checked: larger than 4 MiB"));
        assert!(find("env").unwrap().too_large(4, "; name the file to check it").is_some_and(|f| f.message == "not checked: larger than 4 MiB; name the file to check it"));
        assert!(find("json").unwrap().too_large(4, "").is_none() && find("csv").unwrap().too_large(4, "").is_none() && find("toml").unwrap().too_large(4, "").is_none());

        // JSON deeper than 128 levels is read like any other, with comments
        // and with literals that Python alone reads.
        let deep = format!("// c\n{}1{}", "[".repeat(200), "]".repeat(200));
        assert_eq!(rules_of("json", &deep), [("json/not-strict".to_string(), Some(1), Severity::Low)]);
        let deep = format!("{}NaN{}", "[".repeat(200), "]".repeat(200));
        assert_eq!(rules_of("json", &deep), [("json/nan-infinity-literal".to_string(), Some(1), Severity::Medium)]);
        let deep = format!("[NaN,\n{}1{}]", "[".repeat(200), "]".repeat(200));
        assert_eq!(rules_of("json", &deep), [("json/nan-infinity-literal".to_string(), Some(1), Severity::Medium)]);

        // NaN and Infinity only where Python reads them. Anywhere else the
        // file is one nobody reads, and that is what is said.
        for python_reads in ["NaN", "[NaN]", "-Infinity", "{\"a\": [Infinity, -Infinity]}", "[NaN] // c\n", "[NaN,]"] {
            assert!(rules_of("json", python_reads).iter().any(|(rule, _, _)| rule == "json/nan-infinity-literal"), "{python_reads}");
            assert!(rules_of("json", python_reads).iter().all(|(rule, _, _)| rule != "json/invalid"), "{python_reads}");
        }
        for nobody_reads in ["NaN1", "[1NaN]", "-NaN", "[1.NaN]", "[1e+NaN]", "[1-Infinity]", "--Infinity", "{NaN:1}", "NaNNaN", "[\"a\"NaN]", "[NaN[]]", "[1NaN] // c\n"] {
            assert_eq!(rules_of("json", nobody_reads), [("json/invalid".to_string(), Some(1), Severity::Low)], "{nobody_reads}");
        }

        // CSV of short cells: far more of them than its size suggests.
        let csv = find("csv").unwrap();
        assert_eq!(csv.too_much("a\n".repeat(CSV_MAX_CELLS + 1).as_bytes()).as_deref(), Some("more than 250,000 cells"));
        assert_eq!(csv.too_much("a;b\tc|d\r".repeat(CSV_MAX_CELLS / 4 + 1).as_bytes()).as_deref(), Some("more than 250,000 cells"));
        assert_eq!(csv.too_much("a,b\n".repeat(CSV_MAX_CELLS / 2).as_bytes()), None);
        assert_eq!(find("json").unwrap().too_much(",".repeat(CSV_MAX_CELLS + 1).as_bytes()), None);
        assert_eq!((thousands(0), thousands(999), thousands(1000), thousands(1234567)), ("0".to_string(), "999".to_string(), "1,000".to_string(), "1,234,567".to_string()));
    }

    #[test]
    fn every_engine_rule_has_a_text() {
        let texts = rule_texts();
        assert!(texts.len() > 100, "{}", texts.len());
        for (id, text) in &texts {
            assert!(!text.is_empty() && rule_text(id).as_deref() == Some(text.as_str()), "{id}");
            assert!(explain(id).is_some_and(|e| e.severity.is_none() && e.detail.contains("proofkit scan")), "{id}");
        }
        // Each CSV rule has a name here, not the engine's code.
        assert_eq!(csvguard::Rule::ALL.iter().map(|rule| csv_rule(rule.code())).find(|id| id.len() == "csv/s01".len()), None);
        assert!(rule_text("dockerfile/heredoc-phantom-instruction").unwrap().contains("heredoc"));
        assert!(rule_text("csv/bare-carriage-return").unwrap().contains("CR"));
        assert!(rule_text("gitconfig/plaintext-password").unwrap().contains("password"));
        assert_eq!(rule_text("dockerfile/DG101"), None);
        assert_eq!(rule_text("nonsense"), None);
        assert!(explain("url/host-mismatch").is_some_and(|e| e.severity == Some(Severity::High)));
        assert!(explain("env/nope").is_none());
    }

    #[test]
    fn every_finding_of_the_samples_can_be_explained() {
        let samples: [(&str, &[u8]); 9] = [
            ("dockerfile", b"FROM alpine\nRUN <<EOF\nUSER app\nEOF\nFROBNICATE\n"),
            ("env", b"PASS=p@ss#word\nKEY= # set me\nexport A=1\n"),
            ("env", b"A=\"unterminated\n"),
            ("terraform", b"variable \"t\" {\n  default = 1e3\n}\n"),
            ("toml", b"a = 1\npoint = { x = 1, }\n"),
            ("toml", b"a = \n"),
            ("json", b"{\n // c\n \"id\": 9007199254740993, \"x\": -0}\n"),
            ("csv", b"a,b\n\nc\n\"x\r\ny\",d\n"),
            ("gitconfig", b"[core]\n\tfoo = bar ; comment\n[remote \"o\"]\n\turl = https://u:p@example.com/x.git\n"),
        ];
        let mut explained = 0;
        for (kind, content) in samples {
            let found = scan(kind, content, false).unwrap();
            assert!(!found.is_empty(), "{kind}: nothing found");
            for f in found {
                assert!(explain(&f.rule).is_some(), "{} has no explanation", f.rule);
                explained += 1;
            }
        }
        assert!(explained >= 12, "{explained}");
    }

    fn report(findings: &[(&str, Severity, Option<usize>)]) -> FileReport {
        FileReport::of("a b/.env", "env", findings.iter().map(|(rule, severity, line)| finding(rule.to_string(), *severity, "the message", *line)).collect())
    }

    #[test]
    fn text_hides_notes_and_counts_repeats() {
        let r = report(&[("env/x", Severity::High, Some(2)), ("env/note", Severity::Low, Some(3)), ("env/y", Severity::Medium, None)]);
        assert_eq!(r.render(Severity::Medium, false), "a b/.env:2  high  env/x\n    the message\na b/.env  medium  env/y\n    the message\n");
        assert!(r.render(Severity::Low, false).contains("a b/.env:3  low  env/note\n"));
        assert!(r.render(Severity::High, true).starts_with("\x1b[1ma b/.env:2\x1b[0m  \x1b[1;31mhigh\x1b[0m  env/x\n"));

        let many: Vec<(&str, Severity, Option<usize>)> = (1..=20).map(|line| ("env/x", Severity::High, Some(line))).collect();
        let text = report(&many).render(Severity::Medium, false);
        assert_eq!(text.matches("the message").count(), 3);
        assert!(text.ends_with("a b/.env  17 more of env/x (lines 4, 5, 6, 7, 8, 9, 10, 11, ...)\n"), "{text}");

        let mut totals = Totals::default();
        totals.add(&r, Severity::Medium);
        totals.add(&report(&[]), Severity::Medium);
        assert_eq!(totals.sentence(), "2 findings in 1 of 2 files checked: 1 high, 1 medium. 1 note not shown (--notes).");
        assert_eq!(Totals { checked: 1, ..Totals::default() }.sentence(), "1 file checked: no findings.");
    }

    #[test]
    fn a_rule_that_fires_thousands_of_times_is_listed_once_and_counted() {
        // 250 high and 150 low findings of one rule, and one of another.
        let mut all: Vec<(&str, Severity, Option<usize>)> = (1..=400).map(|line| ("env/dollar", if line % 8 < 5 { Severity::High } else { Severity::Low }, Some(line))).collect();
        all.push(("env/bad-key", Severity::Medium, Some(401)));
        let r = report(&all);
        assert_eq!(r.findings.len(), 2 * PER_RULE + 1);
        assert_eq!(r.omitted, [("env/dollar".to_string(), Severity::High, 150), ("env/dollar".to_string(), Severity::Low, 50)]);
        assert_eq!(r.findings.last().map(|f| f.rule.as_str()), Some("env/bad-key"));
        // Every finding is still counted.
        let mut totals = Totals::default();
        totals.add(&r, Severity::Medium);
        assert_eq!(totals, Totals { checked: 1, files: 1, shown: [0, 1, 250], hidden: 150 });
        totals = Totals::default();
        totals.add(&r, Severity::Low);
        assert_eq!(totals.sentence(), "401 findings in 1 of 1 file checked: 250 high, 1 medium, 150 low.");
        let text = r.render(Severity::Medium, false);
        assert!(text.contains("a b/.env  247 more of env/dollar (lines 4, 8, 9, 10, 11, 12, 16, 17, ...)\n"), "{text}");
        let listed = json::to_string(&r.to_json(Severity::Medium));
        assert!(listed.ends_with(",\"omitted\":[{\"rule\":\"env/dollar\",\"severity\":\"high\",\"count\":150},{\"rule\":\"env/dollar\",\"severity\":\"low\",\"count\":50}]}"), "{listed}");
        assert!(r.github(Severity::Medium).ends_with("::error file=a b/.env,title=env/dollar::150 more findings of this rule in the file\n"));
        let log = json::to_string(&sarif(&[r.clone()], &[], &[], Severity::Medium));
        assert_eq!(log.matches("\"ruleId\":\"env/dollar\"").count(), PER_RULE + 1);
        assert!(log.contains("{\"text\":\"150 more findings of this rule in the file\"}"));

        // Rules that are switched off leave nothing behind.
        let mut some = r.clone();
        assert_eq!(some.disable(&["env/bad-key".to_string()]), 1);
        assert_eq!((some.findings.len(), some.omitted.len()), (2 * PER_RULE, 2));
        let mut none = r.clone();
        assert_eq!(none.disable(&["toml/*".to_string(), "env/*".to_string()]), 401);
        assert!(none.findings.is_empty() && none.omitted.is_empty() && !none.fails(Severity::Low));
        assert!(rule_matches("csv/*", "csv/ragged-row") && rule_matches("csv/ragged-row", "csv/ragged-row") && rule_matches("csv/r*", "csv/ragged-row"));
        assert!(!rule_matches("csv/ragged", "csv/ragged-row") && !rule_matches("csv/*", "json/invalid") && !rule_matches("", "csv/x"));
    }

    #[test]
    fn machine_formats_carry_every_field() {
        let r = report(&[("env/unquoted-hash", Severity::High, Some(2)), ("env/note", Severity::Low, None)]);
        assert_eq!(
            json::to_string(&r.to_json(Severity::Medium)),
            "{\"path\":\"a b/.env\",\"kind\":\"env\",\"ok\":false,\"findings\":[{\"rule\":\"env/unquoted-hash\",\"severity\":\"high\",\"message\":\"the message\",\"line\":2},{\"rule\":\"env/note\",\"severity\":\"low\",\"message\":\"the message\"}]}"
        );
        assert!(json::to_string(&report(&[("env/note", Severity::Low, None)]).to_json(Severity::Medium)).contains("\"ok\":true"));

        assert_eq!(r.github(Severity::Low), "::error file=a b/.env,line=2,title=env/unquoted-hash::the message\n::notice file=a b/.env,title=env/note::the message\n");
        let hostile = FileReport::of("a,b:c%.env", "env", vec![finding("env/x".to_string(), Severity::Medium, "50% of\nit", Some(1))]);
        assert_eq!(hostile.github(Severity::Medium), "::warning file=a%2Cb%3Ac%25.env,line=1,title=env/x::50%25 of\\nit\n");

        let skipped = Skipped { path: "data/big one.csv".to_string(), kind: "csv", why: "over 4 MiB".to_string() };
        assert_eq!(json::to_string(&skipped.to_json()), "{\"path\":\"data/big one.csv\",\"kind\":\"csv\",\"skipped\":\"over 4 MiB\"}");
        assert_eq!(skipped.github(), "::notice file=data/big one.csv,title=not checked::over 4 MiB; name the file to check it anyway\n");

        let clean = json::to_string(&sarif(&[], &[], &[], Severity::Medium));
        assert!(clean.ends_with("\"invocations\":[{\"executionSuccessful\":true,\"toolExecutionNotifications\":[]}],\"results\":[]}]}"), "{clean}");
        let troubled = json::to_string(&sarif(&[], &[skipped], &[("gone.env".to_string(), "No such file".to_string())], Severity::Medium));
        assert!(troubled.contains("\"executionSuccessful\":false"), "{troubled}");
        assert!(troubled.contains("{\"level\":\"note\",\"message\":{\"text\":\"not checked: over 4 MiB\"},\"locations\":[{\"physicalLocation\":{\"artifactLocation\":{\"uri\":\"data/big%20one.csv\"}}}]}"), "{troubled}");
        assert!(troubled.contains("{\"level\":\"error\",\"message\":{\"text\":\"not read: No such file\"}"), "{troubled}");

        let log = sarif(&[r.clone(), r], &[], &[], Severity::Medium);
        let run = &json::as_array(json::get(&log, "runs").unwrap()).unwrap()[0];
        let results = json::as_array(json::get(run, "results").unwrap()).unwrap();
        assert_eq!(results.len(), 2);
        let text = json::to_string(&log);
        assert!(text.contains("\"uri\":\"a%20b/.env\"") && text.contains("\"startLine\":2") && text.contains("\"level\":\"error\""), "{text}");
        // One rule entry, however many results name it; it carries the engine's text.
        assert_eq!(text.matches("\"id\":\"env/unquoted-hash\"").count(), 1);
        assert!(text.contains("\"shortDescription\":{\"text\":"));
        assert_eq!(sarif_uri("/abs/x y.tf"), "file:///abs/x%20y.tf");
        assert_eq!(sarif_uri("C:\\repo\\main.tf"), "file:///C:/repo/main.tf");
    }
}
