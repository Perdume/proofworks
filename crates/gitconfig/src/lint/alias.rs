//! What `git <alias>` does with an alias's value before it runs anything
//! (`handle_alias`, `split_cmdline` and `handle_options` in git.c and
//! alias.c), measured on git 2.43 and 2.52.0 (research/gitconfig/aliasdefs).

use alloc::vec::Vec;

/// Why `git <alias>` fails, or does something else than run a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AliasFailure {
    /// The value does not split (`fatal: bad alias.x string: unclosed
    /// quote`, or `cmdline ends with \`).
    BadString(&'static str),
    /// It starts with a global option that changes the environment
    /// (`--no-pager`, `-P`, `--git-dir=...`, `--bare`, `-C dir`, ...):
    /// `fatal: alias 'x' changes environment variables`. `-p`, `-c k=v`,
    /// `--config-env` and `--exec-path=...` are allowed.
    ChangesEnvironment(Vec<u8>),
    /// It starts with an option git does not know: `unknown option: -x`
    /// and the usage, exit 129. On git 2.43 that includes
    /// `--no-lazy-fetch` and `--no-advice`, which newer git refuses as
    /// [`AliasFailure::ChangesEnvironment`].
    UnknownOption(Vec<u8>),
    /// An option at its end lacks its argument (`-c expects a
    /// configuration string`), exit 129.
    MissingArgument(&'static str),
    /// Only options: `fatal: empty alias for x`.
    Empty,
    /// It runs itself (`x = x --flag`): `fatal: recursive alias: x`.
    Recursive,
    /// Its expansion comes back to an alias already expanded (`x = y`,
    /// `y = x`): `fatal: alias loop detected`. The names, in order.
    Loop(Vec<Vec<u8>>),
    /// What it runs can never be a command: the empty string (an empty
    /// value, or a value starting with a quoted space), a name with a space
    /// in it, or `--help`, `-h`, `--version`, `-v`: `expansion of alias 'x'
    /// failed; '' is not a git command`, exit 1.
    NotACommand(Vec<u8>),
    /// It starts with an option that prints something and exits
    /// (`--exec-path`, `--html-path`, `--man-path`, `--info-path`,
    /// `--list-cmds=...`): git prints that, exits 0, and runs nothing else.
    Query(Vec<u8>),
    /// `!` alone: there is no shell command to run (`fatal: while
    /// expanding alias 'x': ''`).
    EmptyShell,
}

/// Where in an alias chain git stops, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AliasRun {
    /// The alias whose value fails (the one run, or one it expands to),
    /// as git names it.
    pub alias: Vec<u8>,
    /// Why.
    pub failure: AliasFailure,
}

impl AliasRun {
    /// git's exit status.
    pub fn exit_code(&self) -> i32 {
        match self.failure {
            AliasFailure::UnknownOption(_) | AliasFailure::MissingArgument(_) => 129,
            AliasFailure::NotACommand(_) => 1,
            AliasFailure::Query(_) => 0,
            _ => 128,
        }
    }

    /// The first line git prints to stderr (`first` is the alias the user
    /// ran); empty for [`AliasFailure::Query`].
    pub fn message(&self, first: &[u8]) -> alloc::string::String {
        use alloc::format;
        use alloc::string::String;
        let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let name = s(&self.alias);
        match &self.failure {
            AliasFailure::BadString(why) => format!("fatal: bad alias.{name} string: {why}"),
            AliasFailure::ChangesEnvironment(_) => {
                format!("fatal: alias '{name}' changes environment variables.")
            }
            AliasFailure::UnknownOption(o) => format!("unknown option: {}", s(o)),
            AliasFailure::MissingArgument(m) => String::from(*m),
            AliasFailure::Empty => format!("fatal: empty alias for {name}"),
            AliasFailure::Recursive => format!("fatal: recursive alias: {name}"),
            AliasFailure::Loop(names) => format!(
                "fatal: alias loop detected: expansion of '{}' does not terminate:",
                s(&names[0])
            ),
            AliasFailure::NotACommand(w) => format!(
                "expansion of alias '{}' failed; '{}' is not a git command",
                s(first),
                s(w)
            ),
            AliasFailure::Query(_) => String::new(),
            AliasFailure::EmptyShell => format!("fatal: while expanding alias '{name}': ''"),
        }
    }
}

/// git's `isspace` (sane-ctype.h): space, tab, newline, carriage return.
fn space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

/// `split_cmdline`: words split at unquoted whitespace (each run of it ends
/// a word, so leading whitespace makes an empty first word), quotes removed,
/// a backslash outside single quotes escaping the next byte.
pub fn split_cmdline(value: &[u8]) -> Result<Vec<Vec<u8>>, &'static str> {
    let mut words = alloc::vec![Vec::new()];
    let mut quoted = 0u8;
    let mut i = 0;
    while i < value.len() {
        let c = value[i];
        if quoted == 0 && space(c) {
            i += 1;
            while i < value.len() && space(value[i]) {
                i += 1;
            }
            words.push(Vec::new());
        } else if quoted == 0 && (c == b'\'' || c == b'"') {
            quoted = c;
            i += 1;
        } else if c == quoted {
            quoted = 0;
            i += 1;
        } else {
            let mut c = c;
            if c == b'\\' && quoted != b'\'' {
                i += 1;
                match value.get(i) {
                    Some(&n) => c = n,
                    None => return Err("cmdline ends with \\"),
                }
            }
            words.last_mut().unwrap().push(c);
            i += 1;
        }
    }
    if quoted != 0 {
        return Err("unclosed quote");
    }
    Ok(words)
}

/// What `handle_options` does with the global options at the start of an
/// alias: the words left, or why it stops.
fn options(words: &[Vec<u8>], older: bool) -> Result<usize, AliasFailure> {
    const CHANGES: &[&[u8]] = &[
        b"-P",
        b"--no-pager",
        b"--no-replace-objects",
        b"--bare",
        b"--literal-pathspecs",
        b"--no-literal-pathspecs",
        b"--glob-pathspecs",
        b"--noglob-pathspecs",
        b"--icase-pathspecs",
        b"--no-optional-locks",
    ];
    const NEWER: &[&[u8]] = &[b"--no-lazy-fetch", b"--no-advice"];
    const QUERY: &[&[u8]] = &[
        b"--exec-path",
        b"--html-path",
        b"--man-path",
        b"--info-path",
    ];
    // Options with an argument: the message when it is missing, and
    // whether the option changes the environment.
    const WITH_ARG: &[(&[u8], &str, bool)] = &[
        (
            b"--git-dir",
            "no directory given for '--git-dir' option",
            true,
        ),
        (b"--namespace", "no namespace given for --namespace", true),
        (
            b"--work-tree",
            "no directory given for '--work-tree' option",
            true,
        ),
        (b"-c", "-c expects a configuration string", false),
        (
            b"--config-env",
            "no config key given for --config-env",
            false,
        ),
        (b"-C", "no directory given for '-C' option", true),
        (
            b"--attr-source",
            "no attribute source given for --attr-source",
            true,
        ),
    ];
    const EQUALS: &[(&[u8], bool)] = &[
        (b"--git-dir=", true),
        (b"--namespace=", true),
        (b"--work-tree=", true),
        (b"--attr-source=", true),
        (b"--config-env=", false),
        (b"--exec-path=", false),
    ];
    let mut i = 0;
    let mut changed: Option<Vec<u8>> = None;
    while i < words.len() {
        let w = &words[i][..];
        if w.first() != Some(&b'-') || matches!(w, b"--help" | b"-h" | b"--version" | b"-v") {
            break;
        }
        if matches!(w, b"-p" | b"--paginate") {
        } else if CHANGES.contains(&w) || !older && NEWER.contains(&w) {
            changed.get_or_insert_with(|| w.to_vec());
        } else if QUERY.contains(&w) || w.starts_with(b"--list-cmds=") {
            return Err(AliasFailure::Query(w.to_vec()));
        } else if w == b"--shallow-file" {
            i += 1;
            changed.get_or_insert_with(|| w.to_vec());
        } else if let Some(&(_, missing, env)) = WITH_ARG.iter().find(|(o, _, _)| *o == w) {
            let Some(arg) = words.get(i + 1) else {
                return Err(AliasFailure::MissingArgument(missing));
            };
            // `-C ''` stays where it is.
            if env && !(w == b"-C" && arg.is_empty()) {
                changed.get_or_insert_with(|| w.to_vec());
            }
            i += 1;
        } else if let Some(&(_, env)) = EQUALS.iter().find(|(o, _)| w.starts_with(o)) {
            if env {
                changed.get_or_insert_with(|| w.to_vec());
            }
        } else {
            return Err(AliasFailure::UnknownOption(w.to_vec()));
        }
        i += 1;
    }
    match changed {
        Some(o) => Err(AliasFailure::ChangesEnvironment(o)),
        None => Ok(i),
    }
}

/// What `git <name>` does, given `lookup` (an alias's value by name,
/// compared case-insensitively, the last one; `None` if there is no such
/// alias): `None` when git gets to run a built-in command, a shell alias,
/// or a command it may find on `$PATH`, else where and why it stops.
/// `older` gives git 2.43's options.
///
/// ```
/// use gitconfig::lint::{AliasFailure, alias_run};
/// let aliases = [("lg", "--no-pager log --oneline"), ("co", "checkout"), ("a", "b"), ("b", "a")];
/// let lookup = |n: &[u8]| {
///     aliases.iter().find(|(k, _)| k.as_bytes().eq_ignore_ascii_case(n)).map(|(_, v)| v.as_bytes())
/// };
/// let r = alias_run(lookup, b"lg", false).unwrap();
/// assert_eq!(r.failure, AliasFailure::ChangesEnvironment(b"--no-pager".to_vec()));
/// assert_eq!(alias_run(lookup, b"co", false), None);
/// let r = alias_run(lookup, b"a", false).unwrap();
/// assert_eq!(r.message(b"a"), "fatal: alias loop detected: expansion of 'a' does not terminate:");
/// ```
pub fn alias_run<'a>(
    lookup: impl Fn(&[u8]) -> Option<&'a [u8]>,
    name: &[u8],
    older: bool,
) -> Option<AliasRun> {
    let mut expanded: Vec<Vec<u8>> = Vec::new();
    let mut cmd = name.to_vec();
    loop {
        let value = lookup(&cmd)?;
        let fail = |failure| {
            Some(AliasRun {
                alias: cmd.clone(),
                failure,
            })
        };
        if let Some(shell) = value.strip_prefix(b"!") {
            return if shell.is_empty() {
                fail(AliasFailure::EmptyShell)
            } else {
                None
            };
        }
        let words = match split_cmdline(value) {
            Ok(w) => w,
            Err(why) => return fail(AliasFailure::BadString(why)),
        };
        let skip = match options(&words, older) {
            Ok(n) => n,
            Err(f) => return fail(f),
        };
        let Some(next) = words.get(skip) else {
            return fail(AliasFailure::Empty);
        };
        if *next == cmd {
            return fail(AliasFailure::Recursive);
        }
        expanded.push(cmd.clone());
        if expanded.contains(next) {
            return Some(AliasRun {
                alias: cmd,
                failure: AliasFailure::Loop(expanded),
            });
        }
        if next.is_empty()
            || next.iter().any(|&c| space(c))
            || matches!(&next[..], b"--help" | b"-h" | b"--version" | b"-v")
        {
            return Some(AliasRun {
                alias: cmd,
                failure: AliasFailure::NotACommand(next.clone()),
            });
        }
        if super::builtin_command(next).is_some() {
            return None;
        }
        cmd = next.clone();
    }
}
