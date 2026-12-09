//! What `git <alias>` does with an alias's value before it runs anything
//! (`handle_alias`, `split_cmdline` and `handle_options` in git.c and
//! alias.c), measured on git 2.43 and 2.52.0 (research/gitconfig/aliasdefs).

use alloc::collections::{BTreeMap, BTreeSet};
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
    // The names expanded so far, in order and as a set.
    let mut expanded: Vec<Vec<u8>> = Vec::new();
    let mut seen: BTreeSet<Vec<u8>> = BTreeSet::new();
    let mut cmd = name.to_vec();
    loop {
        let next = match step(&lookup, &cmd, older) {
            Step::Stop(r) => return r,
            Step::Next(next) => next,
        };
        expanded.push(cmd.clone());
        seen.insert(cmd.clone());
        if seen.contains(&next) {
            return Some(AliasRun {
                alias: cmd,
                failure: AliasFailure::Loop(expanded),
            });
        }
        if let Some(r) = arrive(&cmd, &next) {
            return r;
        }
        cmd = next;
    }
}

/// One expansion: what `cmd`'s value runs next, or where git stops.
enum Step {
    Stop(Option<AliasRun>),
    Next(Vec<u8>),
}

fn step<'a>(lookup: &impl Fn(&[u8]) -> Option<&'a [u8]>, cmd: &[u8], older: bool) -> Step {
    let Some(value) = lookup(cmd) else {
        return Step::Stop(None);
    };
    let fail = |failure| {
        Step::Stop(Some(AliasRun {
            alias: cmd.to_vec(),
            failure,
        }))
    };
    if let Some(shell) = value.strip_prefix(b"!") {
        return if shell.is_empty() {
            fail(AliasFailure::EmptyShell)
        } else {
            Step::Stop(None)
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
    Step::Next(next.clone())
}

/// What git does with `next`, the command `cmd` expands to, once it is
/// not a loop: `Some` when it stops there (or runs a built-in command),
/// `None` when `next` may be another alias.
fn arrive(cmd: &[u8], next: &[u8]) -> Option<Option<AliasRun>> {
    if next.is_empty()
        || next.iter().any(|&c| space(c))
        || matches!(next, b"--help" | b"-h" | b"--version" | b"-v")
    {
        return Some(Some(AliasRun {
            alias: cmd.to_vec(),
            failure: AliasFailure::NotACommand(next.to_vec()),
        }));
    }
    super::builtin_command(next).is_some().then_some(None)
}

/// [`alias_run`] for many names at once, in time linear in the aliases:
/// a chain of aliases shares the outcome of the alias it ends in, which
/// is worked out once. The one difference: [`AliasFailure::Loop`] holds
/// only the name run, not every name git expanded (for a long chain into
/// a loop that list alone grows with the square of the chain), which is
/// all [`AliasRun::message`] needs.
///
/// ```
/// use gitconfig::lint::{AliasFailure, alias_run, alias_runs};
/// let aliases = [("a", "b"), ("b", "c"), ("c", "--no-pager log"), ("x", "y"), ("y", "z"), ("z", "y")];
/// let lookup = |n: &[u8]| {
///     aliases.iter().find(|(k, _)| k.as_bytes().eq_ignore_ascii_case(n)).map(|(_, v)| v.as_bytes())
/// };
/// let names: Vec<&[u8]> = aliases.iter().map(|(k, _)| k.as_bytes()).collect();
/// let runs = alias_runs(lookup, &names, false);
/// for (n, r) in names.iter().zip(&runs) {
///     let one = alias_run(lookup, n, false).unwrap();
///     let r = r.as_ref().unwrap();
///     assert_eq!((&r.alias, r.message(n)), (&one.alias, one.message(n)));
/// }
/// assert_eq!(runs[3].as_ref().unwrap().failure, AliasFailure::Loop(vec![b"x".to_vec()]));
/// ```
pub fn alias_runs<'a>(
    lookup: impl Fn(&[u8]) -> Option<&'a [u8]>,
    names: &[&[u8]],
    older: bool,
) -> Vec<Option<AliasRun>> {
    /// What a name's expansion comes to.
    #[derive(Clone)]
    enum Known {
        /// On the walk in progress.
        Walking,
        Done(Option<AliasRun>),
        /// It ends in a loop that git closes at this alias (the one
        /// before where the walk first came back).
        Loop(Vec<u8>),
    }
    let mut known: BTreeMap<Vec<u8>, Known> = BTreeMap::new();
    let mut out = Vec::with_capacity(names.len());
    for &name in names {
        // git checks every name an alias expands to, but never the one
        // run: from an alias named after a built-in command, the walk can
        // come back to it as a loop where any other walk runs the command.
        // Such names (an alias git never runs) get a walk of their own.
        if arrive(name, name).is_some() {
            out.push(alias_run(&lookup, name, older).map(|mut r| {
                if let AliasFailure::Loop(names) = &mut r.failure {
                    names.truncate(1);
                }
                r
            }));
            continue;
        }
        let mut path: Vec<Vec<u8>> = Vec::new();
        let mut cmd = name.to_vec();
        // How the walk ends: an outcome, or a loop (closing alias) that
        // the names on the path from `entry` on go round.
        let end = loop {
            match known.get(&cmd) {
                Some(Known::Done(r)) => break Known::Done(r.clone()),
                Some(Known::Loop(closer)) => break Known::Loop(closer.clone()),
                _ => {}
            }
            let next = match step(&lookup, &cmd, older) {
                Step::Stop(r) => break Known::Done(r),
                Step::Next(next) => next,
            };
            known.insert(cmd.clone(), Known::Walking);
            path.push(cmd.clone());
            if matches!(known.get(&next), Some(Known::Walking)) {
                // A new loop: path[k..] goes round, and each name in it
                // closes at the one before it; the names before k close
                // where the walk did.
                let k = path.iter().position(|p| *p == next).unwrap_or(0);
                let last = path[path.len() - 1].clone();
                for j in k..path.len() {
                    let closer = if j == k {
                        last.clone()
                    } else {
                        path[j - 1].clone()
                    };
                    known.insert(path[j].clone(), Known::Loop(closer));
                }
                path.truncate(k);
                break Known::Loop(last);
            }
            if let Some(r) = arrive(&cmd, &next) {
                break Known::Done(r);
            }
            cmd = next;
        };
        for p in path {
            known.insert(p, end.clone());
        }
        out.push(match known.get(name).cloned().unwrap_or(end) {
            Known::Done(r) => r,
            Known::Loop(closer) => Some(AliasRun {
                alias: closer,
                failure: AliasFailure::Loop(alloc::vec![name.to_vec()]),
            }),
            Known::Walking => None,
        });
    }
    out
}

/// Which of `names` [`alias_run`] stops on, in time linear in the aliases,
/// loops included: an alias whose expansion reaches a loop stops.
pub(crate) fn alias_stops<'a>(
    lookup: impl Fn(&[u8]) -> Option<&'a [u8]>,
    names: &[&[u8]],
    older: bool,
) -> Vec<bool> {
    // Each name's outcome; `None` while it is on the walk in progress.
    let mut known: BTreeMap<Vec<u8>, Option<bool>> = BTreeMap::new();
    let mut out = Vec::with_capacity(names.len());
    for &name in names {
        // As in alias_runs: a walk of its own for a name git never runs.
        if arrive(name, name).is_some() {
            out.push(alias_run(&lookup, name, older).is_some());
            continue;
        }
        let mut path: Vec<Vec<u8>> = Vec::new();
        let mut cmd = name.to_vec();
        let stops = loop {
            match known.get(&cmd) {
                Some(Some(r)) => break *r,
                Some(None) => break true, // back on this walk: a loop
                None => {}
            }
            let next = match step(&lookup, &cmd, older) {
                Step::Stop(r) => break r.is_some(),
                Step::Next(next) => next,
            };
            known.insert(cmd.clone(), None);
            path.push(cmd.clone());
            if known.get(&next) == Some(&None) {
                break true;
            }
            if let Some(r) = arrive(&cmd, &next) {
                break r.is_some();
            }
            cmd = next;
        };
        for p in path {
            known.insert(p, Some(stops));
        }
        out.push(stops);
    }
    out
}
