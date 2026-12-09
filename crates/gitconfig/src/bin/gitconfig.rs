//! `gitconfig`: read, check and edit git config files without git.
//!
//! Output and exit codes follow `git config --file FILE ...`.

use std::io::Write;
use std::process::ExitCode;

use gitconfig::edit::{self, EditError, ValuePattern};
use gitconfig::value::{self, BoolOrInt};
use gitconfig::{Dialect, color, lint};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
gitconfig - read, check and edit git config files byte for byte like git

usage: gitconfig [--git244] <command> FILE [args]

  list [-z] [--includes] [--show-origin] FILE
                                   like git config -f FILE --list [-z];
                                   --includes follows include.path and
                                   includeIf (gitdir:, gitdir/i:,
                                   onbranch:, hasconfig:remote.*.url:)
                                   from the current directory's repository
  get [--type T] [--all] FILE KEY  like git config -f FILE --get[-all] KEY
                                   T: bool | int | bool-or-int | color
  get-urlmatch [-z] [--type T] FILE NAME URL
                                   like git config -f FILE --get-urlmatch:
                                   the http.<url>.* (or any section) entry
                                   that matches URL best, git's ranking
  remote-url [--push] FILE NAME    the URLs git uses for the remote NAME
                                   (git remote get-url [--push] --all), or
                                   for NAME as a URL (git ls-remote
                                   --get-url): url.<base>.insteadOf and
                                   pushInsteadOf applied as git does
  credential URL [FILE...]         the credential helpers git runs for URL,
                                   in order, with the user name and path
                                   it sends them and what it prompts for;
                                   reads FILEs, or every file git reads
                                   here (as doctor does); also lists
                                   credential.<url> entries for the same
                                   host that do not apply, and why, and
                                   the helpers cargo (git2-rs) runs
                                   instead when they differ
  set FILE KEY VALUE               like git config -f FILE KEY VALUE
  add FILE KEY VALUE               like git config -f FILE --add KEY VALUE
  replace-all FILE KEY VALUE [--fixed-value V]
  unset FILE KEY [--fixed-value V]
  unset-all FILE KEY [--fixed-value V]
  rename-section [--git-scanner] FILE OLD NEW
  remove-section [--git-scanner] FILE NAME
                                   by default these use git's parser and
                                   touch exactly the named section;
                                   --git-scanner reproduces git byte for
                                   byte, including its scanner bugs
  canonical FILE                   rewrite in canonical form to stdout
  portable [--valueless-true] FILE rewrite to stdout so that libgit2,
                                   gix-config, dulwich, GitPython and
                                   go-git read the values git reads
  lint [--format F] FILE...        report constructs other readers misread,
                                   and values git would die on
  fix [--dry-run] FILE...          repair, in place, the findings that have one
                                   clear fix: a misspelt key or word, #rgb
                                   colors, a color git takes for a comment,
                                   an alias git may not run as written;
                                   prints each repair; exit 1 if findings
                                   are left
  doctor [--all | --files] [--format F]
                                   lint every file git reads here: system,
                                   global, repository, worktree and the
                                   files they include; without --all, only
                                   what breaks git, what git silently
                                   ignores, and passwords (--all adds
                                   portability notes and missing include
                                   files); --files lists the files instead
                                   F: text (FILE:LINE: Kind: message), json
                                   (one object per line: file, line, kind,
                                   severity, message) or github (GitHub
                                   Actions annotations)

options:
  --git244       read as git <= 2.44 does: its value whitespace rules,
                 and no #rgb colors (default: current git)
  -h, --help     print this help
  -V, --version  print the version

exit status: as git config --file: 0 success, 1 key not found (get) or lint
findings, 3 or 128 a file git refuses; 2 usage error
";

/// Wrong arguments for a command: exit 2 (git itself uses 129).
fn bad_args(cmd: &str) -> ExitCode {
    cli::usage_error(format_args!("wrong arguments for '{cmd}'"))
}

fn die(msg: &str, code: u8) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::from(code)
}

fn read(path: &str) -> Result<Option<Vec<u8>>, ExitCode> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(die(&format!("error: {path}: {e}"), 1)),
    }
}

fn write_atomic(path: &str, bytes: &[u8]) -> Result<(), ExitCode> {
    let tmp = format!("{path}.lock");
    let res = (|| {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        if let Ok(meta) = std::fs::metadata(path) {
            f.set_permissions(meta.permissions())?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    res.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        die(
            &format!("error: could not write config file {path}: {e}"),
            4,
        )
    })
}

fn edit_exit(path: &str, e: EditError) -> ExitCode {
    let msg = match &e {
        EditError::BadConfigLine(f) => format!("fatal: bad config line {} in file {path}", f.line),
        EditError::InvalidFile(_) => format!("error: invalid config file {path}"),
        other => format!("error: {other}"),
    };
    die(&msg, e.exit_code() as u8)
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    if let Some(i) = args.iter().position(|a| a == flag) {
        args.remove(i);
        true
    } else {
        false
    }
}

fn take_opt(args: &mut Vec<String>, flag: &str) -> Option<String> {
    let i = args.iter().position(|a| a == flag)?;
    if i + 1 < args.len() {
        let v = args.remove(i + 1);
        args.remove(i);
        Some(v)
    } else {
        None
    }
}

/// How `lint` and `doctor` print what they find.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    /// `FILE:LINE: Kind: message`, one per line.
    Text,
    /// One JSON object per line: file, line, kind, severity, message.
    Json,
    /// GitHub Actions workflow commands: each finding annotates its line.
    Github,
}

/// `--format text|json|github` (or `--format=...`); text by default.
fn take_format(args: &mut Vec<String>) -> Result<Format, ExitCode> {
    let value = match args.iter().position(|a| a.starts_with("--format=")) {
        Some(i) => Some(args.remove(i)["--format=".len()..].to_string()),
        None => take_opt(args, "--format"),
    };
    if args.iter().any(|a| a == "--format") {
        cli::usage_error("--format needs a value: text, json or github");
    }
    match value.as_deref() {
        None | Some("text") => Ok(Format::Text),
        Some("json") => Ok(Format::Json),
        Some("github") => Ok(Format::Github),
        Some(other) => cli::usage_error(format_args!(
            "unknown --format '{other}' (text, json or github)"
        )),
    }
}

/// A JSON string literal: quotes, backslashes and control characters
/// escaped, everything else as is (the input is already UTF-8).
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
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A workflow command's message (`::error ...::MESSAGE`), escaped as the
/// GitHub Actions toolkit does.
fn github_data(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// A workflow command's property value (`file=...`), which also escapes
/// `:` and `,`.
fn github_property(s: &str) -> String {
    github_data(s).replace(':', "%3A").replace(',', "%2C")
}

fn severity_name(s: lint::Severity) -> &'static str {
    match s {
        lint::Severity::Breaks => "breaks",
        lint::Severity::Silent => "silent",
        lint::Severity::Secret => "secret",
        lint::Severity::Portability => "portability",
    }
}

/// Prints findings in the chosen [`Format`].
struct Report<W: Write> {
    format: Format,
    out: W,
}

impl<W: Write> Report<W> {
    /// One finding. `text` is what the text format prints after
    /// `FILE:LINE: ` (`Kind: message` for most findings); the other formats
    /// label it with `kind` and `severity` and give the message alone.
    fn finding(
        &mut self,
        file: &str,
        line: Option<usize>,
        kind: &str,
        severity: lint::Severity,
        text: &str,
    ) {
        let message = text
            .strip_prefix(kind)
            .and_then(|t| t.strip_prefix(": "))
            .unwrap_or(text);
        let _ = match self.format {
            Format::Text => match line {
                Some(l) => writeln!(self.out, "{file}:{l}: {text}"),
                None => writeln!(self.out, "{file}: {text}"),
            },
            Format::Json => writeln!(
                self.out,
                "{{\"file\":{},\"line\":{},\"kind\":{},\"severity\":\"{}\",\"message\":{}}}",
                json_str(file),
                line.map_or("null".to_string(), |l| l.to_string()),
                json_str(kind),
                severity_name(severity),
                json_str(message)
            ),
            Format::Github => {
                let level = match severity {
                    lint::Severity::Breaks | lint::Severity::Secret => "error",
                    lint::Severity::Silent => "warning",
                    lint::Severity::Portability => "notice",
                };
                let line = line.map_or(String::new(), |l| format!(",line={l}"));
                writeln!(
                    self.out,
                    "::{level} file={}{line},title={}::{}",
                    github_property(file),
                    github_property(&format!("gitconfig {kind}")),
                    github_data(message)
                )
            }
        };
    }
}

/// How much a finding doctor makes itself matters, by its kind.
fn doctor_severity(kind: &str) -> lint::Severity {
    match kind {
        "ShadowedAlias" | "ShadowedInsteadOf" | "WrongScope" | "PlatformMismatch"
        | "ShadowedIdent" | "EmptyEmail" => lint::Severity::Silent,
        "MissingInclude" => lint::Severity::Portability,
        // MissingCommand, MissingHelper, MissingPath, NoSigningKey,
        // UnknownTool, and git refusing the file.
        _ => lint::Severity::Breaks,
    }
}

/// Why a `--type` conversion failed.
enum Bad {
    /// git died with its own message (bool and int).
    Died(ExitCode),
    /// `--type=color`: git printed this error and the config callback
    /// failed, so `--get` dies with `bad config line N` and
    /// `--get-urlmatch` goes on to the next key.
    Color(String),
}

/// `--type=bool|int|bool-or-int|color` formatting, as git's
/// `format_config`.
fn format_typed(
    v: Option<&[u8]>,
    ty: &str,
    key: &str,
    path: &str,
    dialect: Dialect,
) -> Result<Vec<u8>, Bad> {
    let tf = |b: bool| {
        if b {
            b"true".to_vec()
        } else {
            b"false".to_vec()
        }
    };
    let shown = String::from_utf8_lossy(v.unwrap_or_default()).into_owned();
    let numeric = |err: &dyn std::fmt::Display| {
        Bad::Died(die(
            &format!("fatal: bad numeric config value '{shown}' for '{key}' in file {path}: {err}"),
            128,
        ))
    };
    match ty {
        "bool" => value::boolean(v).map(tf).map_err(|_| {
            Bad::Died(die(
                &format!("fatal: bad boolean config value '{shown}' for '{key}'"),
                128,
            ))
        }),
        "int" => value::int64(Some(v.unwrap_or_default()))
            .map(|n| n.to_string().into_bytes())
            .map_err(|err| numeric(&err)),
        "bool-or-int" => match value::bool_or_int(v) {
            Ok(BoolOrInt::Bool(b)) => Ok(tf(b)),
            Ok(BoolOrInt::Int(n)) => Ok(n.to_string().into_bytes()),
            Err(err) => Err(numeric(&err)),
        },
        "color" => {
            let Some(v) = v else {
                return Err(Bad::Color(format!("error: missing value for '{key}'")));
            };
            let parsed = match dialect {
                Dialect::Git244 => color::parse_before_2_46(v),
                _ => color::parse(v),
            };
            parsed.map(|c| c.to_ansi()).map_err(|_| {
                // git prints the value up to a NUL, as a C string.
                let end = v.iter().position(|&c| c == 0).unwrap_or(v.len());
                Bad::Color(format!(
                    "error: invalid color value: {}",
                    String::from_utf8_lossy(&v[..end])
                ))
            })
        }
        other => cli::usage_error(format_args!(
            "unsupported type '{other}' (want bool, int, bool-or-int or color)"
        )),
    }
}

/// `--get` dying on a bad typed value of the entry on `line`.
fn typed_death(bad: Bad, line: usize, path: &str) -> ExitCode {
    match bad {
        Bad::Died(c) => c,
        Bad::Color(msg) => {
            eprintln!("{msg}");
            die(
                &format!("fatal: bad config line {line} in file {path}"),
                128,
            )
        }
    }
}

/// `remote-url`: the URLs of a remote, or a URL rewritten for fetching.
fn remote_url(path: &str, name: &str, push: bool, dialect: Dialect) -> ExitCode {
    use gitconfig::remote::{EmptyUrl, fetch_url, remote};
    let input = match read(path) {
        Ok(b) => b.unwrap_or_default(),
        Err(c) => return c,
    };
    let cfg = match gitconfig::parse_with(&input, dialect) {
        Ok(c) => c,
        Err(e) => {
            return die(
                &format!("fatal: bad config line {} in file {path}", e.line()),
                128,
            );
        }
    };
    let empty = match dialect {
        Dialect::Git244 => EmptyUrl::Kept,
        _ => EmptyUrl::Resets,
    };
    let missing = |m: gitconfig::remote::MissingValue| {
        die(
            &format!(
                "error: missing value for '{}'",
                String::from_utf8_lossy(&m.key)
            ),
            128,
        )
    };
    let urls = match remote(&cfg, name.as_bytes(), empty) {
        Ok(Some(r)) if push => r.push_urls,
        Ok(Some(r)) => r.urls,
        Ok(None) => match fetch_url(&cfg, name.as_bytes(), empty) {
            Ok(Some(u)) => vec![u],
            Ok(None) => return die(&format!("fatal: bad repository '{name}'"), 128),
            Err(m) => return missing(m),
        },
        Err(m) => return missing(m),
    };
    let mut out = std::io::stdout().lock();
    for u in urls {
        let _ = out.write_all(&u);
        let _ = out.write_all(b"\n");
    }
    let _ = out.flush();
    ExitCode::SUCCESS
}

fn credential(url: &str, files: &[String], dialect: Dialect) -> ExitCode {
    use gitconfig::credential::{
        ConfigError, Matched, Miss, Request, helper_command, settings_for,
    };
    use gitconfig::include::{self, Options, StdEnv};
    let request = match Request::from_url(url) {
        Ok(r) => r,
        Err(_) => {
            return die(
                &format!("fatal: credential url cannot be parsed: {url}"),
                128,
            );
        }
    };
    let mut env = match StdEnv::from_process() {
        Ok(e) => e,
        Err(e) => return die(&format!("fatal: {e}"), 128),
    };
    let roots: Vec<Vec<u8>> = if files.is_empty() {
        match env.config_scopes(|k| std::env::var_os(k).map(|v| v.into_encoded_bytes())) {
            Ok(r) => r.into_iter().map(|(_, p)| p).collect(),
            Err(e) => return die(&format!("fatal: {e}"), 128),
        }
    } else {
        files.iter().map(|f| f.as_bytes().to_vec()).collect()
    };
    let refs: Vec<&[u8]> = roots.iter().map(|p| p.as_slice()).collect();
    let loaded = include::load(&mut env, &refs, Options::git(dialect, false));
    if let Err(e) = loaded.result() {
        return die(&format!("fatal: {e}"), e.exit_code() as u8);
    }
    let cfg = loaded.config();
    let located: Vec<include::Located<'_>> = loaded.entries().collect();
    let at = |e: &gitconfig::Entry| -> String {
        let i = cfg
            .entries()
            .iter()
            .position(|x| std::ptr::eq(x, e))
            .expect("entry of cfg");
        format!(
            "{}, {}:{}",
            String::from_utf8_lossy(e.key()),
            String::from_utf8_lossy(located[i].path),
            e.line()
        )
    };
    let s = match settings_for(cfg.entries(), request) {
        Ok(s) => s,
        Err(err) => {
            let e = err.entry();
            let i = cfg
                .entries()
                .iter()
                .position(|x| std::ptr::eq(x, e))
                .unwrap();
            let name = String::from_utf8_lossy(e.name());
            let msg = match err {
                ConfigError::MissingValue(_) => format!(
                    "error: missing value for 'credential.{name}'\n\
                     fatal: bad config variable '{}' in file '{}' at line {}",
                    String::from_utf8_lossy(e.key()),
                    String::from_utf8_lossy(located[i].path),
                    e.line()
                ),
                ConfigError::BadBool(_) => format!(
                    "fatal: bad boolean config value '{}' for 'credential.{name}'",
                    String::from_utf8_lossy(e.value().unwrap_or_default())
                ),
            };
            return die(&msg, 128);
        }
    };
    let mut out = String::new();
    if s.complete {
        out += "the URL has a user name and a password: git asks no helper and reads no \
                credential config\n";
        print!("{out}");
        return ExitCode::SUCCESS;
    }
    let partial = |e: &gitconfig::Entry| {
        s.applied
            .iter()
            .any(|(x, how)| std::ptr::eq(*x, e) && *how == Matched::Partial)
    };
    if s.helpers.is_empty() {
        out += "helpers: none\n";
    } else {
        out += "helpers, in the order git asks them:\n";
    }
    for (n, e) in s.helpers.iter().enumerate() {
        let cmd = helper_command(e.value().unwrap(), "get");
        out += &format!("  {}. {}\n", n + 1, String::from_utf8_lossy(&cmd));
        out += &format!("     ({})", at(e));
        if partial(e) {
            out += " (partial URL, compared field by field)";
        }
        out += "\n";
        if let Some(why) = helper_missing(e.value().unwrap(), &mut env) {
            out += &format!("     not installed: {why}, and git goes on with the next\n");
        }
    }
    // Helpers an empty `helper =` threw away, with the entry that did it.
    let mut dropped: Vec<(&gitconfig::Entry, &gitconfig::Entry)> = Vec::new();
    let mut pending: Vec<&gitconfig::Entry> = Vec::new();
    for (e, _) in &s.applied {
        if e.name() == b"helper" {
            if e.value() == Some(b"".as_slice()) {
                dropped.extend(pending.drain(..).map(|p| (p, *e)));
            } else {
                pending.push(e);
            }
        }
    }
    if !dropped.is_empty() {
        out += "cleared by an empty helper value:\n";
        for (e, by) in dropped {
            out += &format!(
                "  {} ({}){}\n     cleared by {}\n",
                String::from_utf8_lossy(e.value().unwrap()),
                at(e),
                if partial(e) { " (partial URL)" } else { "" },
                at(by)
            );
        }
    }
    let r = &s.request;
    match &r.username {
        Some(u) => {
            let from = s
                .applied
                .iter()
                .rev()
                .find(|(e, _)| e.name() == b"username" && !r.username_from_url);
            out += &format!("username: {}", String::from_utf8_lossy(u));
            match from {
                Some((e, _)) => out += &format!(" ({})\n", at(e)),
                None => out += " (from the URL)\n",
            }
        }
        None => out += "username: none\n",
    }
    if r.protocol
        .as_deref()
        .is_some_and(|p| p == b"http" || p == b"https")
    {
        let full = Request::from_url(url).ok().and_then(|f| f.path);
        match (&r.path, full) {
            (Some(p), _) => {
                out += &format!("path: sent ('{}')\n", String::from_utf8_lossy(p));
            }
            (None, Some(p)) => {
                out += &format!(
                    "path: not sent ('{}' only selects entries; credential.useHttpPath \
                     sends it)\n",
                    String::from_utf8_lossy(&p)
                );
            }
            (None, None) => {}
        }
    }
    let (what, desc) = s.prompt();
    out += &format!(
        "if no helper answers, git asks: {what} for '{}'\n",
        String::from_utf8_lossy(&desc)
    );
    if r.protocol
        .as_deref()
        .is_some_and(|p| p == b"http" || p == b"https")
    {
        // cargo's own lookup (git2-rs), unless net.git-fetch-with-cli.
        let user = Request::from_url(url)
            .ok()
            .and_then(|f| f.username)
            .filter(|u| !u.is_empty());
        let g = gitconfig::credential::git2_settings(&cfg, url.as_bytes(), user.as_deref());
        let same = g.helpers.len() == s.helpers.len()
            && g.helpers
                .iter()
                .zip(&s.helpers)
                .all(|(a, b)| a.value() == b.value());
        if !same {
            out += if g.helpers.is_empty() {
                "cargo (git2-rs) runs no helper here, unless net.git-fetch-with-cli = true\n"
            } else {
                "cargo (git2-rs) runs other helpers, unless net.git-fetch-with-cli = true:\n"
            };
            for (n, e) in g.helpers.iter().enumerate() {
                let cmd = helper_command(e.value().unwrap(), "get");
                out += &format!(
                    "  {}. {}\n     ({})\n",
                    n + 1,
                    String::from_utf8_lossy(&cmd),
                    at(e)
                );
            }
            out += "  (it reads only credential.<URL as written>.helper, \
                    credential.<scheme>://<host>.helper and credential.helper, one value each)\n";
        }
    }
    if !s.missed.is_empty() {
        out += "entries for this host that do not apply:\n";
        for (e, why) in &s.missed {
            let why = match why {
                Miss::Scheme => "another scheme",
                Miss::Port => "another port",
                Miss::HostCase => "a partial URL, compared case-sensitively",
                Miss::User => "another user name",
                Miss::UserNotInUrl => {
                    "names a user the URL lacks; credential.username does not count here"
                }
                Miss::Path => "the path does not cover this URL's",
            };
            out += &format!("  {} ({why})\n", at(e));
        }
    }
    print!("{out}");
    ExitCode::SUCCESS
}

fn get_urlmatch(
    path: &str,
    name: &str,
    url: &str,
    ty: Option<&str>,
    nul: bool,
    dialect: Dialect,
) -> ExitCode {
    if let Err(e) = gitconfig::urlmatch::Url::parse(url) {
        return die(&format!("fatal: {e}"), 128);
    }
    let input = match read(path) {
        Ok(b) => b.unwrap_or_default(),
        Err(c) => return c,
    };
    let cfg = match gitconfig::parse_with(&input, dialect) {
        Ok(c) => c,
        Err(e) => {
            return die(
                &format!("fatal: bad config line {} in file {path}", e.line()),
                128,
            );
        }
    };
    let Ok(found) = cfg.get_urlmatch(name, url) else {
        return ExitCode::from(128);
    };
    if found.is_empty() {
        return ExitCode::from(1);
    }
    let show_keys = !name.contains('.');
    let (delim, term) = if nul { (b'\n', 0u8) } else { (b' ', b'\n') };
    let mut stdout = std::io::stdout().lock();
    for m in found.iter() {
        let mut buf = Vec::new();
        if show_keys {
            buf.extend_from_slice(m.key);
        }
        let key = String::from_utf8_lossy(m.key).into_owned();
        let v = match ty {
            Some(t) => match format_typed(m.entry.value(), t, &key, path, dialect) {
                Ok(b) => Some(b),
                Err(Bad::Died(c)) => return c,
                Err(Bad::Color(msg)) => {
                    // git ignores format_config's failure here: what it
                    // had formatted (the key and delimiter) is printed
                    // without a terminator, and the next key follows.
                    eprintln!("{msg}");
                    if show_keys {
                        buf.push(delim);
                    }
                    let _ = stdout.write_all(&buf);
                    continue;
                }
            },
            None => m.entry.value().map(<[u8]>::to_vec),
        };
        if let Some(v) = v {
            if show_keys {
                buf.push(delim);
            }
            buf.extend_from_slice(&v);
        }
        buf.push(term);
        let _ = stdout.write_all(&buf);
    }
    ExitCode::SUCCESS
}

/// Prefix every record of `--list` output with `file:PATH`.
fn with_origin(path: &str, listed: &[u8], nul: bool) -> Vec<u8> {
    let mut prefix = b"file:".to_vec();
    if nul {
        prefix.extend_from_slice(path.as_bytes());
        prefix.push(0);
    } else {
        gitconfig::include::quote_c_style(path.as_bytes(), &mut prefix);
        prefix.push(b'\t');
    }
    let mut out = Vec::new();
    let mut rest = listed;
    while !rest.is_empty() {
        let end = if nul {
            // key \n value \0  or  key \0
            rest.iter()
                .position(|&c| c == 0)
                .map_or(rest.len(), |i| i + 1)
        } else {
            rest.iter()
                .position(|&c| c == b'\n')
                .map_or(rest.len(), |i| i + 1)
        };
        out.extend_from_slice(&prefix);
        out.extend_from_slice(&rest[..end]);
        rest = &rest[end..];
    }
    out
}

fn list_includes(path: &str, dialect: Dialect, nul: bool, origin: bool) -> ExitCode {
    use gitconfig::include::{self, Env, Fetch, Options, StdEnv};
    let mut env = match StdEnv::from_process() {
        Ok(e) => e,
        Err(e) => return die(&format!("fatal: {e}"), 128),
    };
    if env.fetch(path.as_bytes()) == Fetch::Missing {
        return die(
            &format!("fatal: unable to read config file '{path}': No such file or directory"),
            128,
        );
    }
    let loaded = include::load(&mut env, &[path.as_bytes()], Options::git(dialect, false));
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(&loaded.list(nul, origin));
    let _ = stdout.flush();
    match loaded.result() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => die(&format!("fatal: {e}"), e.exit_code() as u8),
    }
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let mut args: Vec<String> = cli::args().skip(1).collect();
    let dialect = if take_flag(&mut args, "--git244") {
        Dialect::Git244
    } else {
        Dialect::Git245
    };
    if args.is_empty() {
        eprint!("{}", cli::usage_text(USAGE));
        return ExitCode::from(2);
    }
    let cmd = args.remove(0);
    let mut stdout = std::io::stdout().lock();
    match cmd.as_str() {
        "list" => {
            let nul = take_flag(&mut args, "-z");
            let includes = take_flag(&mut args, "--includes");
            let origin = take_flag(&mut args, "--show-origin");
            let [path] = &args[..] else {
                return bad_args(&cmd);
            };
            if includes {
                return list_includes(path, dialect, nul, origin);
            }
            let input = match read(path) {
                Ok(Some(b)) => b,
                Ok(None) => {
                    return die(
                        &format!(
                            "fatal: unable to read config file '{path}': No such file or directory"
                        ),
                        128,
                    );
                }
                Err(c) => return c,
            };
            let (out, res) = gitconfig::list(&input, dialect, nul);
            let out = if origin {
                with_origin(path, &out, nul)
            } else {
                out
            };
            let _ = stdout.write_all(&out);
            let _ = stdout.flush();
            match res {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => die(
                    &format!("fatal: bad config line {} in file {path}", e.line()),
                    128,
                ),
            }
        }
        "get" => {
            let ty = take_opt(&mut args, "--type");
            let all = take_flag(&mut args, "--all");
            let [path, key] = &args[..] else {
                return bad_args(&cmd);
            };
            let input = match read(path) {
                Ok(b) => b.unwrap_or_default(),
                Err(c) => return c,
            };
            if let Err(e) = gitconfig::Key::parse(key) {
                return die(&format!("error: {e}: {key}"), e.exit_code() as u8);
            }
            let cfg = match gitconfig::parse_with(&input, dialect) {
                Ok(c) => c,
                Err(e) => {
                    // git formats each match while it parses, so a bad
                    // typed value before the bad line dies first.
                    if let (Some(t), Ok(k)) = (ty.as_deref(), gitconfig::Key::parse(key)) {
                        for x in e
                            .entries_before()
                            .iter()
                            .filter(|x| x.key() == k.as_bytes())
                        {
                            if let Err(bad) = format_typed(x.value(), t, key, path, dialect) {
                                return typed_death(bad, x.line(), path);
                            }
                        }
                    }
                    return die(
                        &format!("fatal: bad config line {} in file {path}", e.line()),
                        128,
                    );
                }
            };
            let hits: Vec<_> = cfg.get_all(key).collect();
            let hits = if all {
                &hits[..]
            } else {
                &hits[hits.len().saturating_sub(1)..]
            };
            if hits.is_empty() {
                return ExitCode::from(1);
            }
            // git formats every match (and can die on any of them)
            // before it prints the last one.
            let mut out = Vec::new();
            for e in cfg.get_all(key) {
                let v = e.value();
                let mut line: Vec<u8> = match ty.as_deref() {
                    None => v.unwrap_or_default().to_vec(),
                    Some(t) => match format_typed(v, t, key, path, dialect) {
                        Ok(b) => b,
                        Err(bad) => return typed_death(bad, e.line(), path),
                    },
                };
                line.push(b'\n');
                out.push(line);
            }
            for line in &out[out.len() - hits.len()..] {
                let _ = stdout.write_all(line);
            }
            ExitCode::SUCCESS
        }
        "remote-url" => {
            let push = take_flag(&mut args, "--push");
            let [path, name] = &args[..] else {
                return bad_args(&cmd);
            };
            remote_url(path, name, push, dialect)
        }
        "get-urlmatch" => {
            let ty = take_opt(&mut args, "--type");
            let nul = take_flag(&mut args, "-z");
            let [path, name, url] = &args[..] else {
                return bad_args(&cmd);
            };
            get_urlmatch(path, name, url, ty.as_deref(), nul, dialect)
        }
        "set" | "add" | "replace-all" | "unset" | "unset-all" => {
            let fixed = take_opt(&mut args, "--fixed-value");
            let needs_value = matches!(cmd.as_str(), "set" | "add" | "replace-all");
            let (path, key, val) = match (&args[..], needs_value) {
                ([p, k, v], true) => (p, k, Some(v.as_bytes())),
                ([p, k], false) => (p, k, None),
                _ => return bad_args(&cmd),
            };
            let input = match read(path) {
                Ok(b) => b,
                Err(c) => return c,
            };
            let pattern = match (&fixed, cmd.as_str()) {
                (_, "add") => ValuePattern::Nothing,
                (Some(f), _) => ValuePattern::Fixed(f.as_bytes()),
                (None, _) => ValuePattern::Any,
            };
            let multi = matches!(cmd.as_str(), "replace-all" | "unset-all");
            match edit::set_multivar(input.as_deref(), key, val, pattern, multi, dialect) {
                Ok(out) => match write_atomic(path, &out) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(c) => c,
                },
                Err(e) => edit_exit(path, e),
            }
        }
        "rename-section" | "remove-section" => {
            let scanner = take_flag(&mut args, "--git-scanner");
            let input = match args.first().map(|p| read(p)) {
                Some(Ok(b)) => b,
                Some(Err(c)) => return c,
                None => return bad_args(&cmd),
            };
            let res = match (&args[..], scanner) {
                ([_, old, new], true) if cmd == "rename-section" => {
                    edit::rename_section(input.as_deref(), old, new)
                }
                ([_, old, new], false) if cmd == "rename-section" => {
                    edit::rename_section_parsed(input.as_deref(), old, new)
                }
                ([_, name], true) if cmd == "remove-section" => {
                    edit::remove_section(input.as_deref(), name)
                }
                ([_, name], false) if cmd == "remove-section" => {
                    edit::remove_section_parsed(input.as_deref(), name)
                }
                _ => return bad_args(&cmd),
            };
            match res {
                Ok(out) => match write_atomic(&args[0], &out) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(c) => c,
                },
                Err(e) => edit_exit(&args[0], e),
            }
        }
        "canonical" => {
            let [path] = &args[..] else {
                return bad_args(&cmd);
            };
            let input = match read(path) {
                Ok(b) => b.unwrap_or_default(),
                Err(c) => return c,
            };
            match gitconfig::parse_with(&input, dialect) {
                Ok(cfg) => match cfg.to_canonical() {
                    Ok(out) => {
                        let _ = stdout.write_all(&out);
                        ExitCode::SUCCESS
                    }
                    Err(e) => die(&format!("error: {e}"), 1),
                },
                Err(e) => die(
                    &format!("fatal: bad config line {} in file {path}", e.line()),
                    128,
                ),
            }
        }
        "portable" => {
            let (valueless_as_true, rest) = match &args[..] {
                [flag, rest @ ..] if flag == "--valueless-true" => (true, rest),
                rest => (false, rest),
            };
            let [path] = rest else {
                return bad_args(&cmd);
            };
            let input = match read(path) {
                Ok(b) => b.unwrap_or_default(),
                Err(c) => return c,
            };
            let cfg = match gitconfig::parse_with(&input, dialect) {
                Ok(cfg) => cfg,
                Err(e) => {
                    return die(
                        &format!("fatal: bad config line {} in file {path}", e.line()),
                        128,
                    );
                }
            };
            let opts = gitconfig::write::Portable { valueless_as_true };
            match gitconfig::write::write_portable(cfg.entries(), opts) {
                Ok(out) => {
                    let _ = stdout.write_all(&out);
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    let entry = &cfg.entries()[e.index];
                    die(
                        &format!(
                            "error: {path}:{}: {} {}",
                            entry.line(),
                            String::from_utf8_lossy(entry.key()),
                            match e.reason {
                                gitconfig::write::UnportableReason::Valueless => {
                                    "has no value (go-git reads it as \"\"); --valueless-true writes `= true`"
                                }
                                _ => "cannot be written so that every reader agrees",
                            }
                        ),
                        1,
                    )
                }
            }
        }
        "fix" => {
            let dry_run = take_flag(&mut args, "--dry-run");
            if args.is_empty() || args.iter().any(|a| a.starts_with('-')) {
                return bad_args("fix");
            }
            let (mut status, mut repaired, mut left) = (0u8, 0usize, 0usize);
            for path in &args {
                let input = match read(path) {
                    Ok(Some(b)) => b,
                    Ok(None) => {
                        return die(&format!("error: {path}: No such file or directory"), 1);
                    }
                    Err(c) => return c,
                };
                let fixes = match gitconfig::fix::fixes(&input) {
                    Ok(f) => f,
                    Err(e) => {
                        let _ = writeln!(
                            stdout,
                            "{path}:{}: rejected by git ({:?})",
                            e.line(),
                            e.reason()
                        );
                        status = 2;
                        continue;
                    }
                };
                for f in &fixes {
                    let _ = writeln!(
                        stdout,
                        "{path}:{}: {:?}: '{}' -> '{}'",
                        f.line,
                        f.hazard,
                        String::from_utf8_lossy(&input[f.range.clone()]),
                        String::from_utf8_lossy(f.replacement.trim_ascii_end())
                    );
                }
                let fixed = gitconfig::fix::apply(&input, &fixes);
                if !dry_run && !fixes.is_empty() {
                    if let Err(c) = write_atomic(path, &fixed) {
                        return c;
                    }
                }
                repaired += fixes.len();
                let remaining = lint::lint(&fixed).map_or(0, |f| f.len());
                left += remaining;
                if remaining > 0 {
                    status = status.max(1);
                }
            }
            let _ = stdout.flush();
            eprintln!(
                "fix: {repaired} {}{}, {left} finding{} left{}",
                if repaired == 1 { "repair" } else { "repairs" },
                if dry_run {
                    " (not written: --dry-run)"
                } else {
                    ""
                },
                if left == 1 { "" } else { "s" },
                if left > 0 {
                    " (gitconfig lint shows them)"
                } else {
                    ""
                }
            );
            ExitCode::from(status)
        }
        "lint" => {
            let format = match take_format(&mut args) {
                Ok(f) => f,
                Err(c) => return c,
            };
            if args.is_empty() {
                return bad_args(&cmd);
            }
            let mut report = Report {
                format,
                out: stdout,
            };
            let mut status = 0u8;
            for path in &args {
                let input = match read(path) {
                    Ok(b) => b.unwrap_or_default(),
                    Err(c) => return c,
                };
                match lint::lint(&input) {
                    Ok(findings) => {
                        let cfg = gitconfig::parse(&input).ok();
                        let ctx = Context::new(&input, cfg.as_ref());
                        for f in &findings {
                            let kind = format!("{:?}", f.hazard);
                            report.finding(
                                path,
                                Some(f.line),
                                &kind,
                                f.hazard.severity(),
                                &format!("{kind}: {}", explain(&ctx, f)),
                            );
                        }
                        if !findings.is_empty() {
                            status = status.max(1);
                        }
                    }
                    Err(e) => {
                        report.finding(
                            path,
                            Some(e.line()),
                            "GitRefuses",
                            lint::Severity::Breaks,
                            &format!("rejected by git ({:?})", e.reason()),
                        );
                        status = 2;
                    }
                }
            }
            let _ = report.out.flush();
            ExitCode::from(status)
        }
        "doctor" => doctor(args, dialect),
        "credential" => match args.split_first() {
            Some((url, files)) => credential(url, files, dialect),
            None => bad_args(&cmd),
        },
        _ => cli::usage_error(format_args!("unknown command '{cmd}'")),
    }
}

/// What [`explain`] looks up for the findings of one file, worked out
/// once so that a file with many findings takes linear time: the line each
/// entry starts on, the entries on each line, the insteadOf rules git
/// never applies, and each alias's last definition and what git does
/// with it.
struct Context<'a> {
    entries: &'a [gitconfig::Entry],
    /// Where each line feed is.
    newlines: Vec<usize>,
    lines: Vec<usize>,
    by_line: std::collections::BTreeMap<usize, Vec<usize>>,
    /// The rule that shadows the insteadOf rule on a line, by line.
    shadowed: std::collections::BTreeMap<usize, usize>,
    aliases: std::collections::BTreeMap<Vec<u8>, usize>,
    runs: std::cell::OnceCell<std::collections::BTreeMap<Vec<u8>, Option<lint::AliasRun>>>,
}

impl<'a> Context<'a> {
    fn new(input: &[u8], cfg: Option<&'a gitconfig::Config>) -> Self {
        let entries = cfg.map(|c| c.entries()).unwrap_or_default();
        let newlines: Vec<usize> = input
            .iter()
            .enumerate()
            .filter_map(|(i, &c)| (c == b'\n').then_some(i))
            .collect();
        let lines: Vec<usize> = entries
            .iter()
            .map(|e| 1 + newlines.partition_point(|&p| p < e.span().start))
            .collect::<Vec<usize>>();
        let mut by_line = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        for (i, &l) in lines.iter().enumerate() {
            by_line.entry(l).or_default().push(i);
        }
        let mut aliases = std::collections::BTreeMap::new();
        for (i, e) in entries.iter().enumerate() {
            if (e.section(), e.subsection()) == (b"alias", None) {
                aliases.insert(e.name().to_ascii_lowercase(), i);
            }
        }
        let mut shadowed = std::collections::BTreeMap::new();
        for (s, w) in gitconfig::remote::shadowed_rules(entries) {
            shadowed.entry(lines[s]).or_insert(w);
        }
        Context {
            entries,
            newlines,
            lines,
            by_line,
            shadowed,
            aliases,
            runs: std::cell::OnceCell::new(),
        }
    }

    /// The line (from 1) holding the byte at `offset`.
    fn line_of(&self, offset: usize) -> usize {
        1 + self.newlines.partition_point(|&p| p < offset)
    }

    /// An alias's value, the last definition's (names compare ignoring case).
    fn alias(&self, name: &[u8]) -> Option<&'a [u8]> {
        let entries = self.entries;
        self.aliases
            .get(&name.to_ascii_lowercase())
            .and_then(|&i| entries[i].value())
    }

    /// [`lint::alias_run`] for an alias, all of them worked out at once.
    fn alias_run(&self, name: &[u8]) -> Option<lint::AliasRun> {
        let runs = self.runs.get_or_init(|| {
            let names: Vec<&[u8]> = self
                .aliases
                .values()
                .map(|&i| self.entries[i].name())
                .collect();
            let found = lint::alias_runs(|n| self.alias(n), &names, false);
            self.aliases.keys().cloned().zip(found).collect()
        });
        runs.get(&name.to_ascii_lowercase()).cloned().flatten()
    }
}

/// A finding's one-line summary, with the key it misspells for
/// [`lint::Hazard::UnknownKey`], the word for [`lint::Hazard::BadValue`],
/// the command for [`lint::Hazard::ShadowedAlias`] and the URL for
/// [`lint::Hazard::IgnoredUrlSection`].
fn explain(ctx: &Context<'_>, f: &lint::Finding) -> String {
    let summary = f.hazard.summary();
    // Findings name the line an entry starts on.
    let at_line = || {
        ctx.by_line
            .get(&f.line)
            .into_iter()
            .flatten()
            .map(|&i| &ctx.entries[i])
    };
    match f.hazard {
        lint::Hazard::UnknownKey => match at_line().find_map(|e| lint::suggest(e.key())) {
            Some(k) => format!(
                "{}: did you mean {k}?",
                summary.trim_end_matches(" (a misspelling?)")
            ),
            None => summary.to_string(),
        },
        lint::Hazard::BadValue => {
            let dies = at_line().find(|e| e.value().is_none()).and_then(|e| {
                let key = String::from_utf8_lossy(e.key()).into_owned();
                Some((lint::valueless_dies(e.key())?, key))
            });
            if let Some((d, key)) = dies {
                return valueless_dies_text(d, &key);
            }
            let refspec = at_line().find(|e| {
                matches!(e.section(), b"remote")
                    && e.subsection().is_some()
                    && matches!(e.name(), b"fetch" | b"push")
            });
            if let Some(e) = refspec {
                let base = "git cannot parse this refspec: git status, branch, fetch and push die";
                return match e.value().and_then(|v| lint::suggest_refspec(e.key(), v)) {
                    Some(r) => format!("{base}: did you mean '{}'?", String::from_utf8_lossy(&r)),
                    None => base.to_string(),
                };
            }
            if let Some(e) = at_line().find(|e| {
                e.section() == b"http"
                    && matches!(e.name(), b"sslbackend" | b"sslcainfo" | b"sslcert")
            }) {
                let v = String::from_utf8_lossy(e.value().unwrap_or_default());
                return match lint::path_key(e.key()) {
                    Some(k) => format!("an empty {} names no file: {}", http_key(e, k.name), k.effect),
                    None if v.is_empty() => "an empty http.sslBackend names no TLS library: every \
                         http and https fetch, pull, push and clone dies (\"Unsupported SSL backend \
                         ''\")"
                        .to_string(),
                    None => format!(
                        "no libcurl has a TLS library called '{v}': every http and https fetch, \
                         pull, push and clone dies (\"Unsupported SSL backend '{v}'\"); libcurl \
                         knows {}",
                        lint::SSL_BACKENDS[..8].join(", ")
                    ),
                };
            }
            if let Some(e) = at_line()
                .find(|e| matches!(e.key(), b"user.name" | b"author.name" | b"committer.name"))
            {
                let v = e.value().unwrap_or_default();
                return if v.is_empty() {
                    "git commit dies (\"empty ident name (for <...>) not allowed\"): an empty \
                     user.name does not fall back to anything; set a name or remove the line"
                        .to_string()
                } else {
                    format!(
                        "git commit dies (\"name consists only of disallowed characters: {}\"): \
                         git drops whitespace, quotes, <, > and , : ; around a name, and nothing \
                         is left",
                        String::from_utf8_lossy(v)
                    )
                };
            }
            if let Some(e) = at_line().find(|e| e.key() == b"init.defaultbranch") {
                let v = String::from_utf8_lossy(e.value().unwrap_or_default());
                return format!(
                    "'{v}' is no branch name: git init dies (\"invalid branch name: \
                     init.defaultBranch = {v}\"), and so does every git clone on git 2.43 \
                     (git 2.52 clones); git init -b NAME still works"
                );
            }
            if let Some(e) = at_line().find(|e| e.key() == b"gpg.format") {
                let fix = match e.value().and_then(|v| lint::suggest_value(e.key(), v)) {
                    Some(w) => format!("; did you mean '{w}'?"),
                    None => String::new(),
                };
                return format!(
                    "git signs only with gpg.format = openpgp, x509 or ssh, in lower case: \
                     commit -S, commit.gpgSign and tag -s die (\"invalid value for \
                     'gpg.format'\"), other commands ignore it{fix}"
                );
            }
            match at_line().find_map(|e| lint::suggest_value(e.key(), e.value()?)) {
                Some(w) => format!("{summary}: did you mean '{w}'?"),
                None => summary.to_string(),
            }
        }
        lint::Hazard::ShadowedAlias => match at_line().find_map(|e| {
            let since = lint::builtin_command(e.name())?;
            Some((String::from_utf8_lossy(e.name()).into_owned(), since))
        }) {
            Some((name, "")) => {
                format!("'git {name}' runs git's own command and never this alias")
            }
            Some((name, since)) => format!(
                "git {since} has its own '{name}' command and never runs this alias \
                 (git 2.43 did)"
            ),
            None => summary.to_string(),
        },
        lint::Hazard::OptionalPath => match at_line().find_map(|e| lint::path_key(e.key())) {
            Some(k) if k.optional_crashes => format!(
                "git 2.52.0 crashes here when the file does not exist (it frees a path it never \
                 set); git 2.51 and older take ':(optional)' for part of the path: {}",
                k.effect
            ),
            Some(k) => format!(
                "':(optional)' is new in git 2.52; older git takes it for part of the path: {}",
                k.effect
            ),
            None => summary.to_string(),
        },
        lint::Hazard::RewritesEveryUrl => {
            match at_line().find_map(|e| Some((e.subsection()?, e.name()))) {
                Some((base, name)) => {
                    let (kind, verb) = match name {
                        b"insteadof" => ("insteadOf", "fetches https://example.com/r from"),
                        _ => ("pushInsteadOf", "pushes https://example.com/r to"),
                    };
                    format!(
                        "empty {kind} matches every URL: git {verb} '{}https://example.com/r' \
                     unless a longer prefix matches",
                        String::from_utf8_lossy(base)
                    )
                }
                None => summary.to_string(),
            }
        }
        lint::Hazard::ShadowedInsteadOf => {
            // One lookup per finding: a search of every shadowed rule
            // made lint quadratic in them.
            let winner = ctx.shadowed.get(&f.line).copied();
            match winner {
                Some(wi) => {
                    let w = &ctx.entries[wi];
                    format!(
                        "url.{}.{} on line {} has the same prefix and git met that base first: git \
                     never uses this rule",
                        String::from_utf8_lossy(w.subsection().unwrap_or_default()),
                        if w.name() == b"insteadof" {
                            "insteadOf"
                        } else {
                            "pushInsteadOf"
                        },
                        ctx.lines[wi]
                    )
                }
                None => summary.to_string(),
            }
        }
        lint::Hazard::ValuelessCrash => {
            match at_line().find_map(|e| lint::valueless_crash(e.key())) {
                Some(c) => valueless_crash_text(c),
                None => summary.to_string(),
            }
        }
        lint::Hazard::IgnoredUrlSection => {
            let fix = at_line().find_map(|e| {
                let sub = e.subsection()?;
                let err = gitconfig::urlmatch::Url::parse_pattern(sub).err()?;
                let mut https = b"https://".to_vec();
                https.extend_from_slice(sub);
                let hint = match gitconfig::urlmatch::Url::parse_pattern(&https) {
                    Ok(_) => format!("; write [http \"{}\"]", String::from_utf8_lossy(&https)),
                    Err(_) => String::new(),
                };
                Some(format!("{err}{hint}"))
            });
            match fix {
                Some(why) => format!("{summary} ({why})"),
                None => summary.to_string(),
            }
        }
        lint::Hazard::BadAlias => {
            let alias = |n: &[u8]| ctx.alias(n);
            let found = at_line()
                .find(|e| e.section() == b"alias")
                .and_then(|e| Some((e, ctx.alias_run(e.name())?)));
            match found {
                Some((e, r)) => {
                    let name = String::from_utf8_lossy(e.name());
                    let failing = String::from_utf8_lossy(&r.alias);
                    let via = if r.alias == e.name() {
                        String::new()
                    } else {
                        format!(" (through alias '{failing}')")
                    };
                    match &r.failure {
                        lint::AliasFailure::Query(o) => format!(
                            "'git {name}' prints what {} asks for and exits: the rest never runs",
                            String::from_utf8_lossy(o)
                        ),
                        lint::AliasFailure::ChangesEnvironment(o) => format!(
                            "'git {name}' stops{via}: {} changes git's environment, which an \
                             alias may not do; write alias.{failing} as '!git {}'",
                            String::from_utf8_lossy(o),
                            String::from_utf8_lossy(alias(&r.alias).unwrap_or_default())
                        ),
                        _ => format!(
                            "'git {name}' stops{via}: {} (exit {})",
                            r.message(e.name()).trim_end_matches(':'),
                            r.exit_code()
                        ),
                    }
                }
                None => summary.to_string(),
            }
        }
        lint::Hazard::CredentialGlob => {
            match at_line()
                .find_map(|e| e.subsection())
                .filter(|s| !s.windows(3).any(|w| w == b"://"))
            {
                Some(sub) => format!(
                    "{summary}; write [credential \"https://{}\"] (one '*' per host name \
                     component, any path)",
                    String::from_utf8_lossy(sub)
                ),
                None => summary.to_string(),
            }
        }
        lint::Hazard::LiteralProgram => {
            let found = at_line().find_map(|e| {
                let v = e.value()?;
                Some((
                    lint::command_key(e.key())?,
                    v,
                    lint::literal_program(e.key(), v)?,
                ))
            });
            match found {
                Some((k, v, lint::Literal::Arguments(p))) => format!(
                    "git runs '{}' as one program, without a shell, so {}: set {} to '{}' \
                     alone, or to a script that adds the arguments",
                    String::from_utf8_lossy(lint::program_value(k, v).unwrap_or(v)),
                    k.effect,
                    k.name,
                    String::from_utf8_lossy(p)
                ),
                Some((k, v, lint::Literal::Tilde(Some(since)))) => format!(
                    "git before {since} runs '{}' as is, without expanding ~, so {}: write the \
                     full path if an older git reads this file",
                    String::from_utf8_lossy(v),
                    k.effect
                ),
                Some((k, v, lint::Literal::Tilde(None))) => format!(
                    "git runs '{}' as is, without expanding ~, so {}: write the full path",
                    String::from_utf8_lossy(v),
                    k.effect
                ),
                None => summary.to_string(),
            }
        }
        lint::Hazard::IdentValue => match at_line().find(|e| {
            matches!(e.section(), b"user" | b"author" | b"committer")
                && matches!(e.name(), b"name" | b"email")
        }) {
            Some(e) => {
                let v = e.value().unwrap_or_default();
                let w = gitconfig::ident::written(v);
                let what = if e.name() == b"email" {
                    "address"
                } else {
                    "name"
                };
                if w.is_empty() {
                    let who = match e.section() {
                        b"author" => "author ",
                        b"committer" => "committer ",
                        _ => "",
                    };
                    let why = if v.is_empty() {
                        format!(
                            "git takes an empty {} as set and looks no further",
                            String::from_utf8_lossy(e.key())
                        )
                    } else {
                        "git drops '<', '>', quotes and , : ; around an email, and nothing is \
                         left"
                            .to_string()
                    };
                    format!("every commit gets an empty {who}email (<>): {why}; set the address")
                } else {
                    format!(
                        "git writes '{}' on every commit: it drops '<', '>' and newlines; set \
                         {} to the {what} alone",
                        String::from_utf8_lossy(&w),
                        String::from_utf8_lossy(e.key())
                    )
                }
            }
            None => summary.to_string(),
        },
        // Never the secret itself: the header's name at most.
        lint::Hazard::PlaintextSecret => match at_line().find(|e| e.value().is_some()) {
            Some(e) if e.name() == b"extraheader" => {
                let v = e.value().unwrap_or_default();
                let header = v
                    .split(|&c| c == b':')
                    .next()
                    .unwrap_or_default()
                    .trim_ascii();
                format!(
                    "{} sends a '{}' header with credentials stored here in plain text: anyone \
                     who can read this file can use them",
                    String::from_utf8_lossy(e.key()),
                    String::from_utf8_lossy(header)
                )
            }
            Some(e) => format!(
                "{} holds a password or token in plain text: anyone who can read this file can \
                 use it",
                String::from_utf8_lossy(e.key())
            ),
            None => summary.to_string(),
        },
        lint::Hazard::LiteralPath => match at_line().find_map(|e| {
            let k = lint::path_key(e.key())?;
            Some((
                http_key(e, k.name),
                String::from_utf8_lossy(e.value()?),
                k.effect,
            ))
        }) {
            Some((key, v, effect)) => format!(
                "git passes {key} to libcurl as written, though its documentation calls it a \
                 pathname: '{v}' is not expanded and names no file: {effect}; write the full path"
            ),
            None => summary.to_string(),
        },
        lint::Hazard::SslBackend => match at_line().find_map(|e| e.value()) {
            Some(v) => format!(
                "git dies on every http and https fetch, pull, push and clone where its libcurl \
                 lacks '{}' (\"Unsupported SSL backend\"), though its documentation says the \
                 setting is then ignored: Debian and Ubuntu's git takes only gnutls, a git whose \
                 libcurl has OpenSSL alone only openssl, and schannel is Windows' own library",
                String::from_utf8_lossy(v)
            ),
            None => summary.to_string(),
        },
        _ => summary.to_string(),
    }
}

/// What `explain` says for a key git dies on with no value.
fn valueless_dies_text(d: &lint::ValuelessDies, key: &str) -> String {
    let both = d.git_2_43 == d.git_2_52 && d.every_2_43 == d.every_2_52;
    let (release, cmds, every) = if !d.git_2_52.is_empty() || d.every_2_52 {
        (
            if both { "git" } else { "git 2.52.0" },
            d.git_2_52,
            d.every_2_52,
        )
    } else {
        ("git 2.43", d.git_2_43, d.every_2_43)
    };
    format!(
        "no '=': {release} dies in {} ({}); give it a value or remove the line",
        command_list(cmds, every),
        d.message.replace("{key}", key)
    )
}

/// "git status, git fetch and 3 more", "every command".
fn command_list(cmds: &[&str], every: bool) -> String {
    if every {
        return "every command".into();
    }
    if cmds.iter().all(|c| c.ends_with(" in a bare repository")) {
        return "every command in a bare repository git finds".into();
    }
    let shown: Vec<String> = cmds.iter().take(4).map(|c| format!("git {c}")).collect();
    match cmds.len() {
        n if n > 4 => format!("{} and {} more", shown.join(", "), n - 4),
        _ => shown.join(", "),
    }
}

/// What `explain` says for [`lint::Hazard::ValuelessCrash`]: where git
/// 2.52.0 and 2.43 crash, and what 2.52.0 does when only 2.43 crashes.
fn valueless_crash_text(c: &lint::ValuelessCrash) -> String {
    let list = command_list;
    let new = !c.git_2_52.is_empty() || c.every_2_52;
    let old = !c.git_2_43.is_empty() || c.every_2_43;
    let mut text = String::from("no '=': ");
    if new {
        text += &format!(
            "git 2.52.0 crashes (SIGSEGV) in {}",
            list(c.git_2_52, c.every_2_52)
        );
        if old && c.git_2_43 != c.git_2_52 {
            text += &format!("; git 2.43 in {}", list(c.git_2_43, c.every_2_43));
        } else if old {
            text += "; git 2.43 too";
        } else {
            text += " (git 2.43 does not crash)";
        }
    } else {
        text += &format!(
            "git 2.43 crashes (SIGSEGV) in {}",
            list(c.git_2_43, c.every_2_43)
        );
        match c.git_2_52_instead.split_once(": ") {
            Some(("dies", msg)) => text += &format!("; git 2.52.0 dies instead ({msg})"),
            Some(("warns", msg)) => text += &format!("; git 2.52.0 warns instead ({msg})"),
            _ => text += "; git 2.52.0 ignores it",
        }
    }
    text + "; give it a value or remove the line"
}

/// Whether the file system at `dir` tells upper and lower case apart: the
/// name of `dir` (or of the nearest parent with a letter in it) with its
/// case flipped names nothing.
fn case_sensitive(dir: &std::path::Path) -> Option<bool> {
    for d in dir.ancestors() {
        let name = d.file_name()?.to_str()?;
        if !name.bytes().any(|b| b.is_ascii_alphabetic()) {
            continue;
        }
        let flipped: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_lowercase() {
                    c.to_ascii_uppercase()
                } else {
                    c.to_ascii_lowercase()
                }
            })
            .collect();
        return Some(std::fs::symlink_metadata(d.with_file_name(flipped)).is_err());
    }
    None
}

/// A key as `http.sslCAInfo` or `http.<url>.sslCAInfo`, in the case git
/// documents (`name`), with the entry's URL.
fn http_key(e: &gitconfig::Entry, name: &str) -> String {
    match (name.split_once('.'), e.subsection()) {
        (Some((sec, var)), Some(url)) => {
            format!("{sec}.{}.{var}", String::from_utf8_lossy(url))
        }
        _ => name.to_string(),
    }
}

/// The value up to a NUL byte, as git reads it.
fn gitconfig_cstr(v: &[u8]) -> &[u8] {
    v.split(|&b| b == 0).next().unwrap_or_default()
}

/// The `git-remote-https` git runs, when it links Debian's and Ubuntu's
/// `libcurl-gnutls.so` (libcurl built with GnuTLS alone, which takes no
/// `http.sslBackend` but `gnutls`; research/gitconfig/ssl).
fn gnutls_only_curl() -> Option<std::path::PathBuf> {
    let prog = exec_dirs()
        .into_iter()
        .map(|d| d.join("git-remote-https"))
        .find(|p| p.is_file())?;
    let bytes = std::fs::read(&prog).ok()?;
    let needle = b"libcurl-gnutls.so";
    bytes
        .windows(needle.len())
        .any(|w| w == needle)
        .then_some(prog)
}

/// git's exec path: `$GIT_EXEC_PATH`, else `libexec/git-core` or
/// `lib/git-core` next to the `git` found on `PATH`, else the usual
/// install locations.
fn exec_dirs() -> Vec<std::path::PathBuf> {
    // The same for every program doctor looks up.
    static DIRS: std::sync::OnceLock<Vec<std::path::PathBuf>> = std::sync::OnceLock::new();
    DIRS.get_or_init(find_exec_dirs).clone()
}

fn find_exec_dirs() -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(exec) = std::env::var_os("GIT_EXEC_PATH") {
        dirs.push(exec.into());
        return dirs;
    }
    let path: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let git = path.iter().map(|d| d.join("git")).find(|g| is_program(g));
    if let Some(prefix) = git
        .and_then(|g| std::fs::canonicalize(g).ok())
        .and_then(|g| Some(g.parent()?.parent()?.to_path_buf()))
    {
        dirs.push(prefix.join("libexec/git-core"));
        dirs.push(prefix.join("lib/git-core"));
    }
    for d in ["/usr/libexec/git-core", "/usr/lib/git-core"] {
        dirs.push(d.into());
    }
    dirs
}

/// The program `git NAME` runs when git has no built-in command `NAME`:
/// `git-NAME` in git's exec path (`$GIT_EXEC_PATH`, else `libexec/git-core`
/// or `lib/git-core` next to the `git` found on `PATH`, else the usual
/// install locations), then on `PATH`.
fn git_program(name: &[u8]) -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let name = std::str::from_utf8(name).ok()?;
    let path: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let mut dirs = exec_dirs();
    dirs.extend(path);
    let file = format!("git-{name}");
    dirs.iter()
        .flat_map(|d| [d.join(&file), d.join(format!("{file}.exe"))])
        .find(|p| is_program(p))
}

/// Whether `program` (the first word of a command, see
/// `lint::command_program`) is found where git and the shell look: a path
/// (`~/` expanded) as it stands, a name in git's exec path or on `PATH`.
fn command_found(program: &[u8], env: &mut gitconfig::include::StdEnv) -> bool {
    use gitconfig::include::Env;
    let Ok(name) = std::str::from_utf8(program) else {
        return true;
    };
    if let Some(rest) = name.strip_prefix("~/") {
        return match env.home() {
            Some(h) => is_program(&std::path::Path::new(&*String::from_utf8_lossy(&h)).join(rest)),
            None => true,
        };
    }
    if name.contains('/') {
        let p = std::path::Path::new(name);
        // A relative path depends on where git runs it: not checked.
        return !p.is_absolute() || is_program(p);
    }
    let mut dirs: Vec<std::path::PathBuf> = exec_dirs();
    if let Some(p) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&p));
    }
    dirs.iter()
        .flat_map(|d| [d.join(name), d.join(format!("{name}.exe"))])
        .any(|p| is_program(&p))
}

/// `gpg.openpgp.program` as `gpg.program`: git keeps one openpgp program,
/// the last of the two keys (research/gitconfig/signing).
fn openpgp_one(key: &[u8]) -> &[u8] {
    match key {
        b"gpg.openpgp.program" => b"gpg.program",
        k => k,
    }
}

/// What git prints when the program a `credential.helper` value runs is
/// not installed (it then goes on with the next helper), or `None` when
/// it is installed or cannot be checked (a complex shell command, a
/// relative path).
fn helper_missing(helper: &[u8], env: &mut gitconfig::include::StdEnv) -> Option<String> {
    if let Some(shell) = helper.strip_prefix(b"!") {
        let (program, _) = lint::command_program(shell.trim_ascii_start())?;
        return (!command_found(program, env)).then(|| {
            let p = String::from_utf8_lossy(program);
            format!("the shell says '{p}: not found'")
        });
    }
    if helper.first() == Some(&b'/') {
        let (program, _) = lint::command_program(helper)?;
        return (!command_found(program, env)).then(|| {
            format!(
                "the shell says '{}: not found'",
                String::from_utf8_lossy(program)
            )
        });
    }
    let name = helper.split(|c| c.is_ascii_whitespace()).next()?;
    let mut cmd = b"credential-".to_vec();
    cmd.extend_from_slice(name);
    if lint::builtin_command(&cmd).is_some() || git_program(&cmd).is_some() {
        return None;
    }
    let cmd = String::from_utf8_lossy(&cmd);
    Some(format!("git says \"git: '{cmd}' is not a git command\""))
}

fn is_program(p: &std::path::Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        m.is_file()
    }
}

/// `gitconfig doctor`: lint every file git reads here.
fn doctor(mut args: Vec<String>, dialect: Dialect) -> ExitCode {
    use gitconfig::include::{self, Env, Fetch, Options, StdEnv};
    use gitconfig::lint::Severity;
    let all = take_flag(&mut args, "--all");
    let list_files = take_flag(&mut args, "--files");
    let format = match take_format(&mut args) {
        Ok(f) => f,
        Err(c) => return c,
    };
    if !args.is_empty() {
        return bad_args("doctor");
    }
    let mut env = match StdEnv::from_process() {
        Ok(e) => e,
        Err(e) => return die(&format!("fatal: {e}"), 128),
    };
    let roots = match env.config_scopes(|k| std::env::var_os(k).map(|v| v.into_encoded_bytes())) {
        Ok(r) => r,
        Err(e) => return die(&format!("fatal: {e}"), 128),
    };
    let refs: Vec<&[u8]> = roots.iter().map(|(_, p)| p.as_slice()).collect();
    let loaded = include::load(&mut env, &refs, Options::git(dialect, false));
    let mut files: Vec<&[u8]> = Vec::new();
    for f in loaded.files() {
        if !files.contains(&f.as_slice()) {
            files.push(f);
        }
    }
    let mut stdout = std::io::stdout().lock();
    if list_files {
        for f in &files {
            let _ = stdout.write_all(f);
            let _ = stdout.write_all(b"\n");
        }
        let _ = stdout.flush();
        return match loaded.result() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => die(&format!("fatal: {e}"), e.exit_code() as u8),
        };
    }
    // Path-valued keys that name nothing, per key (`http.<url>.sslCAInfo`
    // apart from `http.sslCAInfo`): only the value git uses counts (the
    // last one; for blame.ignoreRevsFile, which collects a list, every one
    // after the last empty value).
    let mut path_notes: Vec<(Vec<u8>, usize, String)> = Vec::new();
    {
        use std::collections::{BTreeMap, BTreeSet};
        type Locs<'a> = Vec<include::Located<'a>>;
        let mut last: BTreeMap<Vec<u8>, (&'static lint::PathKey, Locs<'_>)> = BTreeMap::new();
        // http.sslVerify, the URLs with a client certificate (for the
        // server, `sslcert`, or the proxy, `proxysslcert`) or a key, and
        // http.sslBackend; `None` is `http.*` (every URL).
        let mut verify: BTreeMap<Option<&[u8]>, bool> = BTreeMap::new();
        let mut cert: BTreeSet<(&[u8], Option<&[u8]>)> = BTreeSet::new();
        let mut keyed: BTreeSet<(&[u8], Option<&[u8]>)> = BTreeSet::new();
        let mut backend: BTreeMap<Vec<u8>, include::Located<'_>> = BTreeMap::new();
        // An HTTPS proxy anywhere: the proxy's files matter only then.
        let https = |v: &[u8]| v.len() >= 8 && v[..8].eq_ignore_ascii_case(b"https://");
        let mut https_proxy = ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
            .iter()
            .any(|v| std::env::var_os(v).is_some_and(|v| https(v.as_encoded_bytes())));
        for loc in loaded.entries() {
            let e = &loc.entry;
            if matches!(e.section(), b"http" | b"remote") && e.name() == b"proxy" {
                https_proxy |= e.value().is_some_and(https);
            }
            if e.section() == b"http" {
                // git ignores a section whose URL it cannot parse.
                if e.subsection()
                    .is_some_and(|u| gitconfig::urlmatch::Url::parse_pattern(u).is_err())
                {
                    continue;
                }
                match e.name() {
                    b"sslverify" => {
                        if let Ok(b) = value::boolean(e.value()) {
                            verify.insert(e.subsection(), b);
                        }
                    }
                    b"sslcert" | b"proxysslcert" => {
                        cert.insert((e.name(), e.subsection()));
                    }
                    b"sslkey" | b"proxysslkey" => {
                        keyed.insert((e.name(), e.subsection()));
                    }
                    b"sslbackend" => {
                        backend.insert(e.key().to_vec(), loc);
                    }
                    _ => {}
                }
            }
            let Some(k) = lint::path_key(e.key()) else {
                continue;
            };
            let list = k.name == "blame.ignoreRevsFile";
            let slot = last.entry(e.key().to_vec()).or_insert((k, Vec::new()));
            if !list || e.value() == Some(b"".as_slice()) {
                slot.1.clear();
            }
            slot.1.push(loc);
        }
        let env_set = |name: &str| std::env::var_os(name).is_some();
        // Whether a client certificate goes with a key at this URL; a
        // `None` key only where no http.<url> key replaces it.
        let with_cert = |name: &'static [u8], key: &'static [u8], url: Option<&[u8]>| match url {
            Some(_) => cert.contains(&(name, url)) || cert.contains(&(name, None)),
            None => cert
                .iter()
                .any(|&(n, u)| n == name && (u.is_none() || !keyed.contains(&(key, u)))),
        };
        for (k, locs) in last.values() {
            let url = locs[0].entry.subsection();
            // The environment wins over the files; http.<url>.* over http.*.
            let skip = match k.name {
                "http.sslCAInfo" => {
                    let off = |u| verify.get(&u) == Some(&false);
                    env_set("GIT_SSL_CAINFO")
                        || env_set("GIT_SSL_NO_VERIFY")
                        || match url {
                            Some(_) => off(url) || (!verify.contains_key(&url) && off(None)),
                            None => off(None) && verify.values().all(|&v| !v),
                        }
                }
                "http.sslCert" => env_set("GIT_SSL_CERT"),
                // A key without a certificate is never read.
                "http.sslKey" => {
                    env_set("GIT_SSL_KEY")
                        || !(env_set("GIT_SSL_CERT") || with_cert(b"sslcert", b"sslkey", url))
                }
                // The proxy's files (sslVerify does not reach them).
                "http.proxySSLCAInfo" => !https_proxy || env_set("GIT_PROXY_SSL_CAINFO"),
                "http.proxySSLCert" => !https_proxy || env_set("GIT_PROXY_SSL_CERT"),
                "http.proxySSLKey" => {
                    !https_proxy
                        || env_set("GIT_PROXY_SSL_KEY")
                        || !(env_set("GIT_PROXY_SSL_CERT")
                            || with_cert(b"proxysslcert", b"proxysslkey", url))
                }
                _ => false,
            };
            if skip {
                continue;
            }
            for loc in locs {
                let shown_key = http_key(loc.entry, k.name);
                let Some(value) = loc.entry.value() else {
                    continue;
                };
                // lint reports an empty http.sslCAInfo and http.sslCert
                // (BadValue); an empty http.sslKey matters only with a
                // certificate.
                if value.is_empty() {
                    if matches!(k.name, "http.sslKey" | "http.proxySSLKey") {
                        path_notes.push((
                            loc.path.to_vec(),
                            loc.entry.span().start,
                            format!("MissingPath: {shown_key} is empty: {}", k.effect),
                        ));
                    }
                    continue;
                }
                // Not a file: hashes of the key, and "-" (git reads no
                // cookies then); a path git does not expand is lint's
                // LiteralPath.
                if (k.name == "http.pinnedPubkey" && value.starts_with(b"sha256//"))
                    || (k.name == "http.cookieFile" && value == b"-")
                    || (k.literal
                        && [b"~".as_slice(), b"%(prefix)/", b":(optional)"]
                            .iter()
                            .any(|p| value.starts_with(p)))
                {
                    continue;
                }
                let optional = value.starts_with(b":(optional)");
                let bare = value.strip_prefix(b":(optional)").unwrap_or(value);
                let shown_value = String::from_utf8_lossy(value);
                let note = match env.config_path(bare) {
                    None => Some(format!(
                        "MissingPath: git cannot expand '{shown_value}': every command that reads \
                         {shown_key} dies"
                    )),
                    // git 2.52 skips a missing `:(optional)` path; lint reports
                    // the prefix itself.
                    Some(_) if optional => None,
                    Some(p) => {
                        let problem = match std::fs::metadata(&p) {
                            Ok(m) if k.directory && !m.is_dir() => Some("is not a directory"),
                            Ok(m) if !k.directory && m.is_dir() && k.name.starts_with("http.") => {
                                Some("is a directory")
                            }
                            Ok(_) => None,
                            Err(e) => matches!(
                                e.kind(),
                                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                            )
                            .then_some("does not exist"),
                        };
                        problem.map(|what| {
                            let kind = if k.dies { "MissingPath" } else { "IgnoredPath" };
                            let hint = if k.dies
                                && !k.optional_crashes
                                && !k.literal
                                && what == "does not exist"
                            {
                                format!(" (git 2.52 and later skip ':(optional){shown_value}')")
                            } else {
                                String::new()
                            };
                            format!(
                                "{kind}: {shown_key} names {}, which {what}: {}{hint}",
                                p.display(),
                                k.effect
                            )
                        })
                    }
                };
                if let Some(note) = note {
                    path_notes.push((loc.path.to_vec(), loc.entry.span().start, note));
                }
            }
        }
        // http.sslBackend naming a TLS library this machine's git does not
        // have (lint reports an empty value and names no libcurl knows).
        if !backend.is_empty() {
            let gnutls = gnutls_only_curl();
            for loc in backend.values() {
                let Some(v) = loc.entry.value().map(gitconfig_cstr) else {
                    continue;
                };
                if !lint::SSL_BACKENDS
                    .iter()
                    .any(|b| b.as_bytes().eq_ignore_ascii_case(v))
                {
                    continue;
                }
                let is = |name: &str| v.eq_ignore_ascii_case(name.as_bytes());
                let why = match &gnutls {
                    Some(_) if is("gnutls") => continue,
                    Some(prog) => format!(
                        "this machine's git has libcurl with GnuTLS alone ({} links \
                         libcurl-gnutls), so only gnutls works",
                        prog.display()
                    ),
                    None if !cfg!(windows) && is("schannel") => {
                        "schannel is Windows' own TLS library, which no libcurl here has".into()
                    }
                    None if !cfg!(target_os = "macos") && is("secure-transport") => {
                        "secure-transport is macOS's own TLS library, which no libcurl here has"
                            .into()
                    }
                    None => continue,
                };
                let shown = String::from_utf8_lossy(v);
                path_notes.push((
                    loc.path.to_vec(),
                    loc.entry.span().start,
                    format!(
                        "UnsupportedBackend: {} = {shown}, but {why}: every http and https fetch, \
                         pull, push and clone dies (\"Unsupported SSL backend '{shown}'\"), though \
                         git's documentation says the setting is then ignored",
                        http_key(loc.entry, "http.sslBackend")
                    ),
                ));
            }
        }
    }
    // Keys in a file git does not read them from.
    for loc in loaded.entries() {
        let Some(k) = lint::scoped_key(loc.entry.key()) else {
            continue;
        };
        use include::Scope;
        use lint::Place;
        let place = match (roots[loc.root].0, loc.included) {
            (Scope::System, false) => Place::System,
            (Scope::System, true) => Place::SystemInclude,
            (Scope::Global, false) => Place::Global,
            (Scope::Global, true) => Place::GlobalInclude,
            (Scope::Local, false) => Place::Local,
            (Scope::Local, true) => Place::LocalInclude,
            (Scope::Worktree, false) => Place::Worktree,
            (Scope::Worktree, true) => Place::WorktreeInclude,
        };
        if k.read_from.contains(&place) {
            continue;
        }
        let older = match k.git_2_43 {
            "" => String::new(),
            n => format!(" ({n})"),
        };
        path_notes.push((
            loc.path.to_vec(),
            loc.entry.span().start,
            format!(
                "WrongScope: {} {}, but git reads it {}: in {} it has no effect{older}",
                String::from_utf8_lossy(loc.entry.key()),
                k.effect,
                k.where_read,
                place.describe()
            ),
        ));
    }
    // core.* keys git init writes into every repository (a system or
    // global value never applies there), and values for another kind of
    // machine where they apply (research/gitconfig/initkeys).
    {
        use include::Scope;
        let mut effective: std::collections::BTreeMap<&'static str, include::Located<'_>> =
            std::collections::BTreeMap::new();
        for loc in loaded.entries() {
            let Some(k) = lint::init_key(loc.entry.key()) else {
                continue;
            };
            let scope = roots[loc.root].0;
            if k.written && matches!(scope, Scope::System | Scope::Global) {
                let file = match (scope, loc.included) {
                    (Scope::System, false) => "the system config",
                    (Scope::System, true) => "a file the system config includes",
                    (_, false) => "the global config",
                    (_, true) => "a file the global config includes",
                };
                path_notes.push((
                    loc.path.to_vec(),
                    loc.entry.span().start,
                    format!(
                        "WrongScope: {name} in {file} never applies in a repository git made: \
                         git init and git clone write {name} into every repository's config, \
                         which wins; set it in the repository (git config {name} ...)",
                        name = k.name
                    ),
                ));
            }
            effective.insert(k.name, loc);
        }
        for (name, loc) in effective {
            let Some((foreign, effect)) = lint::init_key(name.as_bytes()).and_then(|k| k.foreign)
            else {
                continue;
            };
            // core.autocrlf also takes `input`, which is not a boolean.
            if value::boolean(loc.entry.value()) != Ok(foreign == "true") {
                continue;
            }
            let why = match name {
                "core.ignoreCase" => {
                    let here = std::env::current_dir().ok();
                    if here.as_deref().and_then(case_sensitive) != Some(true) {
                        continue;
                    }
                    "the file system here tells upper and lower case apart"
                }
                "core.symlinks" if cfg!(unix) => "this system has symbolic links",
                "core.autocrlf" if !cfg!(windows) => {
                    "text files here end lines with LF (true is Windows' setting; input or false \
                     keeps LF)"
                }
                _ => continue,
            };
            path_notes.push((
                loc.path.to_vec(),
                loc.entry.span().start,
                format!("PlatformMismatch: {name} = {foreign}, but {why}: {effect}"),
            ));
        }
    }
    // Who commits: author.* and committer.* win over user.* from any file,
    // and what is missing when only one of them is set
    // (research/gitconfig/identity). lint reports the values themselves.
    {
        use gitconfig::ident::{Death, IdentEnv, Identity, Role};
        let locs: Vec<include::Located<'_>> = loaded.entries().collect();
        let mut id = Identity::default();
        let mut last: std::collections::BTreeMap<&[u8], usize> = std::collections::BTreeMap::new();
        for (i, loc) in locs.iter().enumerate() {
            if id.set(loc.entry.key(), loc.entry.value()) {
                last.insert(loc.entry.key(), i);
            }
        }
        let var = |k: &str| std::env::var_os(k).map(|v| v.into_encoded_bytes());
        let (an, ae, cn, ce) = (
            var("GIT_AUTHOR_NAME"),
            var("GIT_AUTHOR_EMAIL"),
            var("GIT_COMMITTER_NAME"),
            var("GIT_COMMITTER_EMAIL"),
        );
        let email = var("EMAIL");
        let env = IdentEnv {
            author_name: an.as_deref(),
            author_email: ae.as_deref(),
            committer_name: cn.as_deref(),
            committer_email: ce.as_deref(),
            email: email.as_deref(),
        };
        let shown = |i: usize| String::from_utf8_lossy(locs[i].entry.value().unwrap_or_default());
        let mut note = |i: usize, text: String| {
            path_notes.push((locs[i].path.to_vec(), locs[i].entry.span().start, text));
        };
        // author.email in ~/.gitconfig beats user.email in the repository.
        for (own, user, envvar, role) in [
            ("author.name", "user.name", "GIT_AUTHOR_NAME", "author"),
            ("author.email", "user.email", "GIT_AUTHOR_EMAIL", "author"),
            (
                "committer.name",
                "user.name",
                "GIT_COMMITTER_NAME",
                "committer",
            ),
            (
                "committer.email",
                "user.email",
                "GIT_COMMITTER_EMAIL",
                "committer",
            ),
        ] {
            let (Some(&o), Some(&u)) = (last.get(own.as_bytes()), last.get(user.as_bytes())) else {
                continue;
            };
            if var(envvar).is_some()
                || locs[o].entry.value().is_none_or(<[u8]>::is_empty)
                || o > u
                || locs[o].path == locs[u].path
            {
                continue;
            }
            note(
                o,
                format!(
                    "ShadowedIdent: {own} = {} wins over {user} = {} in {}, though git reads that \
                     file later: commits here get {} as {role} {field}; remove {own} or set it \
                     there too",
                    shown(o),
                    shown(u),
                    String::from_utf8_lossy(locs[u].path),
                    String::from_utf8_lossy(&gitconfig::ident::written(
                        locs[o].entry.value().unwrap_or_default()
                    )),
                    field = &own[own.find('.').unwrap_or(0) + 1..],
                ),
            );
        }
        // Only author.* (or committer.*) and no user.*: the other one is
        // empty. An empty user.* is lint's.
        let gap = |field: &str, role: Role| -> Option<(usize, &'static str)> {
            let (mine, other, envvar) = match (field, role) {
                ("name", Role::Author) => ("author.name", "committer.name", "GIT_AUTHOR_NAME"),
                ("name", Role::Committer) => {
                    ("committer.name", "author.name", "GIT_COMMITTER_NAME")
                }
                (_, Role::Author) => ("author.email", "committer.email", "GIT_AUTHOR_EMAIL"),
                (_, Role::Committer) => ("committer.email", "author.email", "GIT_COMMITTER_EMAIL"),
            };
            let user: &[u8] = if field == "name" {
                b"user.name"
            } else {
                b"user.email"
            };
            if last.contains_key(user) || var(envvar).is_some() {
                return None;
            }
            let set = |k: &str| {
                last.get(k.as_bytes())
                    .copied()
                    .filter(|&i| locs[i].entry.value().is_some_and(|v| !v.is_empty()))
            };
            if set(mine).is_some() {
                return None;
            }
            set(other).map(|i| {
                (
                    i,
                    if role == Role::Author {
                        "author"
                    } else {
                        "committer"
                    },
                )
            })
        };
        let gap_text = |i: usize, field: &str, role: &str| {
            format!(
                "{} without user.{field}: git takes the {role}'s {field} from {role}.{field} or \
                 user.{field} only",
                String::from_utf8_lossy(locs[i].entry.key()),
            )
        };
        match id.commit(&env) {
            Err(d @ (Death::NoEmail | Death::NoName)) => {
                let in_repo = roots.iter().any(|(s, _)| *s == include::Scope::Local);
                if let (true, Some(&i)) = (in_repo, last.get(b"user.useconfigonly".as_slice())) {
                    let field = if d == Death::NoEmail { "email" } else { "name" };
                    note(
                        i,
                        format!(
                            "IdentDies: user.useConfigOnly is set and no file sets user.{field} \
                             for this repository: git commit dies (\"{}\"); set it here (git \
                             config user.{field} ...)",
                            d.message()
                        ),
                    );
                }
            }
            Err(d @ Death::EmptyName { .. }) => {
                for role in [Role::Author, Role::Committer] {
                    if let Some((i, who)) = gap("name", role) {
                        let why = gap_text(i, "name", who);
                        note(
                            i,
                            format!("IdentDies: {why}: git commit dies (\"{}\")", d.message()),
                        );
                        break;
                    }
                }
            }
            Err(Death::OnlyCrud { .. }) => {}
            Ok((author, committer)) => {
                for (role, person) in [(Role::Author, author), (Role::Committer, committer)] {
                    if person.email.as_deref() != Some(b"".as_slice()) {
                        continue;
                    }
                    if let Some((i, who)) = gap("email", role) {
                        let why = gap_text(i, "email", who);
                        note(
                            i,
                            format!(
                                "EmptyEmail: {why}: every commit gets an empty {who} email (<>)"
                            ),
                        );
                    }
                }
            }
        }
    }
    // insteadOf rules that a rule in another file shadows (lint reports
    // those within one file).
    {
        let locs: Vec<include::Located<'_>> = loaded.entries().collect();
        let entries: Vec<gitconfig::Entry> = locs.iter().map(|l| l.entry.clone()).collect();
        for (s, w) in gitconfig::remote::shadowed_rules(&entries) {
            let (shadowed, winner) = (&locs[s], &locs[w]);
            if shadowed.path == winner.path {
                continue;
            }
            path_notes.push((
                shadowed.path.to_vec(),
                shadowed.entry.span().start,
                format!(
                    "ShadowedInsteadOf: url.{}.{} in {}:{} has the same prefix and git meets \
                     that base first: git never uses this rule",
                    String::from_utf8_lossy(winner.entry.subsection().unwrap_or_default()),
                    if winner.entry.name() == b"insteadof" {
                        "insteadOf"
                    } else {
                        "pushInsteadOf"
                    },
                    String::from_utf8_lossy(winner.path),
                    winner.entry.line()
                ),
            ));
        }
    }
    // Commands that are not installed: only the value git uses (the last
    // one), unless an environment variable takes precedence.
    {
        let mut last: Vec<(&'static lint::CommandKey, include::Located<'_>)> = Vec::new();
        let mut required: Vec<(Vec<u8>, bool)> = Vec::new();
        let mut signing_key = false;
        for loc in loaded.entries() {
            let key = loc.entry.key();
            if let (b"filter", Some(driver), b"required") = (
                loc.entry.section(),
                loc.entry.subsection(),
                loc.entry.name(),
            ) {
                let on = gitconfig::value::boolean(loc.entry.value()).unwrap_or(false);
                required.retain(|(d, _)| d != driver);
                required.push((driver.to_vec(), on));
            }
            if key == b"user.signingkey" {
                signing_key = loc.entry.value().is_some_and(|v| !v.is_empty());
            }
            let Some(k) = lint::command_key(key) else {
                continue;
            };
            // git takes the first core.gitProxy that matches the host, and
            // each may name another host: every one counts.
            // git keeps one openpgp program: the last of gpg.program and
            // gpg.openpgp.program.
            if k.name != "core.gitProxy" {
                last.retain(|(_, l)| openpgp_one(l.entry.key()) != openpgp_one(key));
            }
            last.push((k, loc));
        }
        for (k, loc) in last {
            // git runs gpg.ssh.defaultKeyCommand only without a signing key.
            if k.name == "gpg.ssh.defaultKeyCommand" && signing_key {
                continue;
            }
            if k.env.is_some_and(|v| std::env::var_os(v).is_some()) {
                continue;
            }
            if k.needs_required {
                let driver = loc.entry.subsection().unwrap_or_default();
                if !required.iter().any(|(d, on)| d == driver && *on) {
                    continue;
                }
            }
            let Some(value) = loc.entry.value() else {
                continue;
            };
            let pager = k.name == "core.pager" || k.name == "pager.*";
            if pager
                && (value.is_empty()
                    || value == b"cat"
                    || (k.name == "pager.*" && gitconfig::value::boolean(Some(value)).is_ok()))
            {
                continue;
            }
            // A value git does not run as written is LiteralProgram's.
            if lint::literal_program(loc.entry.key(), value).is_some() {
                continue;
            }
            let words;
            let (program, shell) = match k.launch {
                lint::Launch::Shell => match lint::command_program(value) {
                    Some(p) => p,
                    None => continue,
                },
                lint::Launch::Program { .. } => match lint::program_value(k, value) {
                    Some(p) => (p, false),
                    None => continue,
                },
                lint::Launch::Words => {
                    words = lint::split_cmdline(value).unwrap_or_default();
                    match words.first().filter(|w| !w.is_empty()) {
                        Some(w) => (&w[..], false),
                        None => continue,
                    }
                }
            };
            if command_found(program, &mut env) {
                continue;
            }
            let effect = if shell { k.shell_effect } else { k.effect };
            // The key as git's documentation spells it, where it has no `*`.
            let key = match k.name.contains('*') {
                true => String::from_utf8_lossy(loc.entry.key()).into_owned(),
                false => k.name.to_string(),
            };
            path_notes.push((
                loc.path.to_vec(),
                loc.entry.span().start,
                format!(
                    "MissingCommand: {key} runs {}, which is not installed (not on PATH): {effect}",
                    String::from_utf8_lossy(program)
                ),
            ));
        }
    }
    // Signing that cannot work: commit.gpgSign or tag.gpgSign is on, and
    // the format's own program (no key names another) is not installed, or
    // ssh signing has no key (research/gitconfig/signing).
    {
        let mut last: Vec<(&[u8], include::Located<'_>)> = Vec::new();
        for loc in loaded.entries() {
            let key = openpgp_one(loc.entry.key());
            if matches!(
                key,
                b"commit.gpgsign"
                    | b"tag.gpgsign"
                    | b"gpg.format"
                    | b"gpg.program"
                    | b"gpg.ssh.program"
                    | b"gpg.x509.program"
                    | b"user.signingkey"
                    | b"gpg.ssh.defaultkeycommand"
            ) {
                last.retain(|(k, _)| *k != key);
                last.push((key, loc));
            }
        }
        let get = |k: &[u8]| last.iter().find(|(x, _)| *x == k).map(|(_, l)| l);
        let format = get(b"gpg.format")
            .map(|l| {
                let v = l.entry.value().unwrap_or_default();
                v.split(|&b| b == 0).next().unwrap_or_default()
            })
            .unwrap_or(b"openpgp");
        let (program_key, program) = match format {
            b"openpgp" => (&b"gpg.program"[..], "gpg"),
            b"x509" => (&b"gpg.x509.program"[..], "gpgsm"),
            b"ssh" => (&b"gpg.ssh.program"[..], "ssh-keygen"),
            _ => (&b""[..], ""), // BadValue
        };
        let switches = [
            (
                &b"commit.gpgsign"[..],
                "commit.gpgSign",
                "every git commit dies",
            ),
            (
                &b"tag.gpgsign"[..],
                "tag.gpgSign",
                "making a tag dies, even git tag NAME (tag.gpgSign makes every new tag annotated \
                 and signed)",
            ),
        ];
        let named = if get(b"gpg.format").is_some() {
            ""
        } else {
            ", the default"
        };
        for (key, name, effect) in switches {
            let Some(loc) = get(key) else {
                continue;
            };
            if !gitconfig::value::boolean(loc.entry.value()).unwrap_or(false) || program.is_empty()
            {
                continue;
            }
            let format = String::from_utf8_lossy(format);
            if get(program_key).is_none() && !command_found(program.as_bytes(), &mut env) {
                path_notes.push((
                    loc.path.to_vec(),
                    loc.entry.span().start,
                    format!(
                        "MissingCommand: {name} = true signs with {program} (gpg.format = \
                         {format}{named}), which is not installed (not on PATH): {effect} \
                         (\"cannot run {program}\")"
                    ),
                ));
            }
            if format == "ssh"
                && get(b"user.signingkey").is_none()
                && get(b"gpg.ssh.defaultkeycommand").is_none()
            {
                path_notes.push((
                    loc.path.to_vec(),
                    loc.entry.span().start,
                    format!(
                        "NoSigningKey: {name} = true with gpg.format = ssh, and neither \
                         user.signingKey nor gpg.ssh.defaultKeyCommand is set: {effect} \
                         (\"either user.signingkey or gpg.ssh.defaultKeyCommand needs to be \
                         configured\")"
                    ),
                ));
            }
        }
    }
    // merge.tool and diff.tool: a name git does not know (and no
    // mergetool.<name>.cmd), or a known tool whose program is not
    // installed (research/gitconfig/tools). git difftool falls back to
    // merge.tool, and to mergetool.<name>.cmd and .path.
    {
        let mut last = std::collections::BTreeMap::<Vec<u8>, include::Located<'_>>::new();
        for loc in loaded.entries() {
            let e = loc.entry;
            let tracked = match (e.section(), e.subsection(), e.name()) {
                (b"merge" | b"diff", None, b"tool") => true,
                (b"mergetool" | b"difftool", Some(_), b"cmd" | b"path") => true,
                _ => false,
            };
            if tracked {
                last.insert(e.key().to_vec(), loc);
            }
        }
        let get = |k: &[u8]| last.get(k);
        let value = |k: &[u8]| {
            get(k)
                .and_then(|l| l.entry.value())
                .filter(|v| !v.is_empty())
        };
        let key = |section: &str, name: &[u8], var: &str| {
            let mut k = format!("{section}.").into_bytes();
            k.extend_from_slice(name);
            k.extend_from_slice(format!(".{var}").as_bytes());
            k
        };
        // What goes wrong in each command, for the entry that names the tool.
        #[derive(PartialEq)]
        enum Trouble {
            /// git does not know the name: it says so and guesses a tool.
            Unknown,
            /// Known from this release on only.
            Newer(&'static str),
            /// The program is not installed: git dies.
            Missing(String),
        }
        let mut found: Vec<(&include::Located<'_>, Trouble, Vec<&str>)> = Vec::new();
        for diff in [false, true] {
            let chosen = if diff {
                get(b"diff.tool").or_else(|| get(b"merge.tool"))
            } else {
                get(b"merge.tool")
            };
            let Some(loc) = chosen else {
                continue;
            };
            let Some(name) = loc.entry.value().filter(|v| !v.is_empty()) else {
                continue;
            };
            let what = if diff {
                "git difftool"
            } else {
                "git mergetool"
            };
            let cmd = value(&key("mergetool", name, "cmd")).is_some()
                || diff && value(&key("difftool", name, "cmd")).is_some();
            if cmd {
                continue; // MissingCommand checks the command.
            }
            let trouble =
                match lint::merge_tool(name).filter(|t| if diff { t.diff } else { t.merge }) {
                    None => Trouble::Unknown,
                    Some(tool) => {
                        let mode = if diff { "difftool" } else { "mergetool" };
                        let path = value(&key(mode, name, "path")).or_else(|| {
                            diff.then(|| value(&key("mergetool", name, "path")))
                                .flatten()
                        });
                        let programs: Vec<&[u8]> = match path {
                            Some(p) => vec![p],
                            None => tool
                                .programs_for(diff)
                                .iter()
                                .map(|p| p.as_bytes())
                                .collect(),
                        };
                        if !programs.iter().any(|p| command_found(p, &mut env)) {
                            // git names the last program it tried.
                            Trouble::Missing(
                                String::from_utf8_lossy(programs[programs.len() - 1]).into(),
                            )
                        } else if let Some(since) = tool.since {
                            Trouble::Newer(since)
                        } else {
                            continue;
                        }
                    }
                };
            match found
                .iter_mut()
                .find(|(l, t, _)| std::ptr::eq(*l, loc) && *t == trouble)
            {
                Some((_, _, whats)) => whats.push(what),
                None => found.push((loc, trouble, vec![what])),
            }
        }
        for (loc, trouble, whats) in found {
            let k = String::from_utf8_lossy(loc.entry.key()).into_owned();
            let name = loc.entry.value().unwrap_or_default();
            let shown = String::from_utf8_lossy(name).into_owned();
            let set = |what: &str| {
                if what == "git difftool" {
                    "diff.tool"
                } else {
                    "merge.tool"
                }
            };
            let says = whats
                .iter()
                .map(|w| {
                    format!(
                        "{w} says \"git config option {} set to unknown tool: {shown}\"",
                        set(w)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let text = match trouble {
                Trouble::Unknown => {
                    let who = whats.join(" and ");
                    let (why, hint) = match (lint::merge_tool(name), lint::suggest_tool(name)) {
                        (Some(t), _) if t.diff => (
                            format!("{who} cannot use {shown}"),
                            format!("; {shown} works only with git difftool (diff.tool)"),
                        ),
                        (Some(_), _) => (
                            format!("{who} cannot use {shown}"),
                            format!("; {shown} works only with git mergetool (merge.tool)"),
                        ),
                        (None, Some(t)) => (
                            "git knows no such tool".into(),
                            format!("; did you mean '{t}'?"),
                        ),
                        (None, None) => (
                            "git knows no such tool".into(),
                            format!("; or set mergetool.{shown}.cmd"),
                        ),
                    };
                    format!(
                        "UnknownTool: {k} = {shown}: {why} and no mergetool.{shown}.cmd is set: \
                         {says}, then uses the first tool it finds instead (vimdiff, emerge, ...) \
                         or stops{hint}"
                    )
                }
                Trouble::Newer(since) => format!(
                    "UnknownTool: {k} = {shown}: git before {since} does not know {shown}: there \
                     {says}, then uses the first tool it finds instead or stops; set \
                     mergetool.{shown}.cmd for older releases"
                ),
                Trouble::Missing(program) => {
                    let msgs = whats
                        .iter()
                        .map(|w| {
                            let mode = if *w == "git difftool" {
                                "diff"
                            } else {
                                "merge"
                            };
                            format!("\"The {mode} tool {shown} is not available as '{program}'\"")
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    let die = if whats.len() > 1 { "die" } else { "dies" };
                    format!(
                        "MissingCommand: {k} = {shown} runs {program}, which is not installed \
                         (not on PATH): {} {die} ({msgs})",
                        whats.join(" and ")
                    )
                }
            };
            path_notes.push((loc.path.to_vec(), loc.entry.span().start, text));
        }
    }
    // Credential helpers that are not installed: git says so each time it
    // asks one for a password (and on store and erase), then goes on.
    for loc in loaded.entries() {
        let e = loc.entry;
        let Some(helper) = e.value().filter(|v| !v.is_empty()) else {
            continue;
        };
        if e.section() != b"credential" || e.name() != b"helper" {
            continue;
        }
        if let Some(why) = helper_missing(helper, &mut env) {
            path_notes.push((
                loc.path.to_vec(),
                e.span().start,
                format!(
                    "MissingHelper: {} runs '{}', which is not installed: each time git asks it \
                     for a password {why}, and goes on with the next helper",
                    String::from_utf8_lossy(e.key()),
                    String::from_utf8_lossy(&gitconfig::credential::helper_command(helper, "get"))
                ),
            ));
        }
    }
    let (mut shown, mut hidden, mut status) = (0usize, 0usize, 0u8);
    let mut report = Report {
        format,
        out: stdout,
    };
    for &path in &files {
        let name = String::from_utf8_lossy(path);
        let Fetch::Found(input) = env.fetch(path) else {
            continue;
        };
        match lint::lint(&input) {
            Ok(findings) => {
                let cfg = gitconfig::parse(&input).ok();
                // (line, kind, severity, text): lint's findings, and
                // aliases named after a program git finds before them.
                let mut lines: Vec<(usize, String, Severity, String)> = Vec::new();
                let ctx = Context::new(&input, cfg.as_ref());
                for f in findings {
                    if !all && f.hazard.severity() == Severity::Portability {
                        hidden += 1;
                        continue;
                    }
                    let text = explain(&ctx, &f);
                    let kind = format!("{:?}", f.hazard);
                    let text = format!("{kind}: {text}");
                    lines.push((f.line, kind, f.hazard.severity(), text));
                }
                for e in cfg.iter().flat_map(|c| c.entries()) {
                    let (b"alias", None) = (e.section(), e.subsection()) else {
                        continue;
                    };
                    if lint::builtin_command(e.name()).is_some() {
                        continue;
                    }
                    if let Some(prog) = git_program(e.name()) {
                        let line = ctx.line_of(e.span().start);
                        lines.push((
                            line,
                            "ShadowedAlias".into(),
                            doctor_severity("ShadowedAlias"),
                            format!(
                                "ShadowedAlias: 'git {}' runs {} and never this alias",
                                String::from_utf8_lossy(e.name()),
                                prog.display()
                            ),
                        ));
                    }
                }
                for (_, at, note) in path_notes.iter().filter(|(f, _, _)| f == path) {
                    let kind = note.split_once(": ").map_or("", |(k, _)| k);
                    lines.push((
                        ctx.line_of(*at),
                        kind.into(),
                        doctor_severity(kind),
                        note.clone(),
                    ));
                }
                lines.sort_by_key(|&(line, ..)| line);
                for (line, kind, severity, text) in lines {
                    shown += 1;
                    report.finding(&name, Some(line), &kind, severity, &text);
                }
            }
            Err(e) => {
                shown += 1;
                status = 2;
                report.finding(
                    &name,
                    Some(e.line()),
                    "GitRefuses",
                    Severity::Breaks,
                    &format!(
                        "git cannot parse this line ({:?}): every git command dies",
                        e.reason()
                    ),
                );
            }
        }
    }
    let mut skipped: Vec<(&[u8], usize, &[u8])> = Vec::new();
    for m in loaded.missing() {
        if !skipped.contains(&m) {
            skipped.push(m);
        }
    }
    for (from, line, target) in skipped {
        // Often on purpose (an optional ~/.gitconfig.local): a note.
        if !all {
            hidden += 1;
            continue;
        }
        shown += 1;
        report.finding(
            &String::from_utf8_lossy(from),
            Some(line),
            "MissingInclude",
            doctor_severity("MissingInclude"),
            &format!(
                "MissingInclude: git skips {} without a word: it does not exist",
                String::from_utf8_lossy(target)
            ),
        );
    }
    if let Err(e) = loaded.result() {
        // A file git cannot parse was reported above, with its line.
        if !matches!(e.kind, include::LoadErrorKind::Syntax(_)) {
            shown += 1;
            status = 2;
            report.finding(
                &String::from_utf8_lossy(&e.file),
                (e.line > 0).then_some(e.line),
                "GitRefuses",
                Severity::Breaks,
                &format!("every git command dies here: {e}"),
            );
        }
    }
    if status == 0 && shown > 0 {
        status = 1;
    }
    let _ = report.out.flush();
    let mut note = format!(
        "doctor: {} file{} read, {shown} finding{}",
        files.len(),
        if files.len() == 1 { "" } else { "s" },
        if shown == 1 { "" } else { "s" },
    );
    if hidden > 0 {
        note += &format!(
            ", {hidden} more note{} (--all)",
            if hidden == 1 { "" } else { "s" }
        );
    }
    eprintln!("{note}");
    ExitCode::from(status)
}
