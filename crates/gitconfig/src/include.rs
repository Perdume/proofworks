//! `include.path` and `includeIf.<condition>.path`, resolved like git.
//!
//! A port of the include machinery in git's `config.c`
//! (`git_config_include`, `handle_path_include`, `include_by_gitdir`,
//! `include_by_branch`, `include_by_remote_url`) and of `interpolate_path`
//! from `path.c`. Everything that touches the outside world (files, `$HOME`,
//! the repository) goes through the [`Env`] trait, so the resolver itself is
//! `no_std`; [`StdEnv`] (feature `std`) is the implementation that behaves
//! like the `git` process.
//!
//! What git does, and so what [`load`] does:
//!
//! - Every entry is delivered first, then acted on. `include.path` (any
//!   case: `[Include] PATH`) reads the named file right there, so its
//!   entries come after the `include.path` entry and before the next one.
//! - The path goes through `interpolate_path`: a leading `~/` or `~` is
//!   `$HOME`, `~user/` is that user's home, `%(prefix)/` is git's install
//!   prefix. A relative result is taken relative to the directory of the
//!   *including file as it was named* (no normalization), not to the
//!   current directory.
//! - A missing file is skipped silently. A directory, a valueless
//!   `include.path`, or a `~user` that does not exist stop everything with
//!   `bad config line N` pointing at the include entry.
//! - Nesting deeper than 10 files stops with "exceeded maximum include
//!   depth" (this is also what a cycle runs into).
//! - `includeIf.<cond>.path` is followed only when the condition holds:
//!   `gitdir:` / `gitdir/i:` (wildmatch against the repository's `.git`
//!   directory, first its real path, then its absolute path), `onbranch:`
//!   (the branch `HEAD` points to) and `hasconfig:remote.*.url:` (any
//!   `remote.<name>.url` in the whole configuration, including entries
//!   that come later). Unknown conditions are false.
//! - A `remote.*.url` inside a file that a `hasconfig:` condition included
//!   (directly or not) is fatal as soon as any `hasconfig:` condition is
//!   evaluated.

use alloc::vec::Vec;

use crate::key::split3;
use crate::wildmatch::{CASEFOLD, PATHNAME, wildmatch};
use crate::{Config, Dialect, Entry, Fail, parse_with};

/// git's `MAX_INCLUDE_DEPTH`.
pub const MAX_DEPTH: usize = 10;

/// The result of looking up a file to include.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetch {
    /// The file's bytes.
    Found(Vec<u8>),
    /// It does not exist (`ENOENT` or `ENOTDIR`): git skips it silently.
    Missing,
    /// It is a directory: git warns and stops with `bad config line`.
    Directory,
    /// Any other access error: git dies with "unable to access".
    Inaccessible,
}

/// The two strings `gitdir:` conditions are matched against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitDir {
    /// `strbuf_realpath(git_dir)`: symbolic links resolved.
    pub real: Vec<u8>,
    /// `strbuf_add_absolute_path(git_dir)`: `$PWD` (when it names the
    /// current directory) or the current directory, then the git dir as
    /// git holds it (usually `.git`), symbolic links kept.
    pub absolute: Vec<u8>,
}

/// The outside world, as git's include code sees it.
pub trait Env {
    /// Read a file. Relative paths are relative to git's current directory.
    fn fetch(&mut self, path: &[u8]) -> Fetch;
    /// `$HOME`, if set.
    fn home(&mut self) -> Option<Vec<u8>>;
    /// The home directory of a user (`getpwnam`), for `~user/`.
    fn user_home(&mut self, user: &[u8]) -> Option<Vec<u8>>;
    /// git's install prefix, for `%(prefix)/` (`/usr` for distribution
    /// builds).
    fn prefix(&mut self) -> Vec<u8>;
    /// git's `strbuf_realpath(path, die_on_error)`. `None` means git would
    /// die with "Invalid path".
    fn real_path(&mut self, path: &[u8]) -> Option<Vec<u8>>;
    /// The repository's git directory, or `None` outside a repository.
    fn git_dir(&mut self) -> Option<GitDir>;
    /// The branch `HEAD` points to (`refs/heads/` removed), or `None` when
    /// `HEAD` is detached or there is no repository.
    fn head_branch(&mut self) -> Option<Vec<u8>>;
}

/// What git does with a `remote.<name>.url` that has no value when it
/// collects URLs for `hasconfig:remote.*.url:`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ValuelessUrl {
    /// Ignore it: git's fix (after 2.52).
    #[default]
    Skip,
    /// Report [`LoadErrorKind::ValuelessRemoteUrl`]: git 2.36 to 2.52
    /// crash here (NULL passed to `strdup`).
    Fail,
}

/// Options for [`load`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// Parsing rules for every file read.
    pub dialect: Dialect,
    /// See [`ValuelessUrl`].
    pub valueless_url: ValuelessUrl,
}

impl Options {
    /// Options that match a given git release: the dialect, and the
    /// valueless URL crash for releases up to 2.52.
    pub fn git(dialect: Dialect, crashes_on_valueless_url: bool) -> Options {
        Options {
            dialect,
            valueless_url: if crashes_on_valueless_url {
                ValuelessUrl::Fail
            } else {
                ValuelessUrl::Skip
            },
        }
    }
}

/// Why loading stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadErrorKind {
    /// A file git cannot parse (`bad config line N in file F`), `file` and
    /// `line` naming the bad line.
    Syntax(Fail),
    /// `include.path` (or a true `includeIf.*.path`) without a value
    /// (`bad config line` at the entry).
    MissingValue,
    /// `~user/` for an unknown user, or `~` with `$HOME` unset
    /// (`could not expand include path`, then `bad config line`).
    CannotExpand,
    /// The included path is a directory (`bad config line`).
    Directory,
    /// The included path exists but cannot be read (git dies "unable to
    /// access").
    Inaccessible,
    /// More than [`MAX_DEPTH`] nested includes (git dies).
    TooDeep,
    /// A `remote.*.url` in a file included by `hasconfig:remote.*.url:`
    /// (git dies).
    RemoteUrlInHasconfig,
    /// A path git had to resolve (`$HOME` for `gitdir:~/`, or the config
    /// file for `gitdir:./`) does not resolve (git dies "Invalid path").
    InvalidPath,
    /// A valueless `remote.*.url` met while collecting URLs, with
    /// [`ValuelessUrl::Fail`] (git 2.36 to 2.52 segfault).
    ValuelessRemoteUrl,
    /// A top-level file that is a directory or unreadable.
    Unreadable,
}

/// Where and why loading stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    /// What happened.
    pub kind: LoadErrorKind,
    /// The file git names: the file with the bad line, or the file holding
    /// the entry that caused the error.
    pub file: Vec<u8>,
    /// The line in `file` (0 when there is none).
    pub line: usize,
    /// The path being included or resolved, when there is one.
    pub target: Vec<u8>,
}

impl LoadError {
    /// True for the errors git reports as `bad config line N in file F`.
    pub fn is_bad_config_line(&self) -> bool {
        matches!(
            self.kind,
            LoadErrorKind::Syntax(_)
                | LoadErrorKind::MissingValue
                | LoadErrorKind::CannotExpand
                | LoadErrorKind::Directory
        )
    }

    /// The exit status of `git config` (128 for `die`, 139 for the crash).
    pub fn exit_code(&self) -> i32 {
        match self.kind {
            LoadErrorKind::ValuelessRemoteUrl => 139,
            _ => 128,
        }
    }
}

impl core::fmt::Display for LoadError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let file = alloc::string::String::from_utf8_lossy(&self.file);
        let target = alloc::string::String::from_utf8_lossy(&self.target);
        match self.kind {
            _ if self.is_bad_config_line() => {
                write!(f, "bad config line {} in file {}", self.line, file)
            }
            LoadErrorKind::Inaccessible => write!(f, "unable to access '{target}'"),
            LoadErrorKind::TooDeep => write!(
                f,
                "exceeded maximum include depth ({MAX_DEPTH}) while including {target} from {file}"
            ),
            LoadErrorKind::RemoteUrlInHasconfig => write!(
                f,
                "remote URLs cannot be configured in file directly or indirectly included by \
                 includeIf.hasconfig:remote.*.url ({file} line {})",
                self.line
            ),
            LoadErrorKind::InvalidPath => write!(f, "Invalid path '{target}'"),
            LoadErrorKind::ValuelessRemoteUrl => write!(
                f,
                "remote URL without a value at {file} line {} (git 2.36-2.52 crash here)",
                self.line
            ),
            _ => write!(f, "unable to read config file '{file}'"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for LoadError {}

/// An entry and the file it came from.
#[derive(Clone, Copy, Debug)]
pub struct Located<'a> {
    /// The file's path as git names it (`--show-origin`).
    pub path: &'a [u8],
    /// The entry; its span and line refer to that file.
    pub entry: &'a Entry,
    /// Which of the files given to [`load`] it comes from, by index:
    /// that file itself, or a file it includes.
    pub root: usize,
    /// Whether the file is an included one, not the top-level file.
    pub included: bool,
}

/// Which of git's config files a file is (`git config --show-scope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scope {
    /// `/etc/gitconfig` or `$GIT_CONFIG_SYSTEM`.
    System,
    /// `~/.gitconfig`, `~/.config/git/config` or `$GIT_CONFIG_GLOBAL`.
    Global,
    /// The repository's `config`.
    Local,
    /// A worktree's `config.worktree`.
    Worktree,
}

/// What git did with one `include.path` or `includeIf.<condition>.path`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncludeOutcome {
    /// It read the file (loading may still have stopped inside it, or in
    /// a file it includes).
    Read,
    /// The file does not exist: git skips it without a word.
    Missing,
    /// The condition is false: git did not look for the file.
    ConditionFalse,
    /// Loading stopped at this entry ([`Loaded::result`] says why): no
    /// value, a path git cannot expand, a directory, an unreadable file,
    /// or one include too many.
    Failed,
}

/// One `include.path` or `includeIf.<condition>.path` entry git met while
/// loading, in the order git met them (an entry in an included file comes
/// after the entry that included that file). Entries git met only while
/// collecting URLs for a `hasconfig:` condition are not listed, nor an
/// entry whose condition stopped loading while git evaluated it (`gitdir:./`
/// in a file whose path does not resolve, a `remote.*.url` in a file a
/// `hasconfig:` condition included): [`Loaded::result`] names that one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Include {
    /// The file holding the entry, as git names it.
    pub file: Vec<u8>,
    /// The entry's line in `file`.
    pub line: usize,
    /// The condition of `includeIf.<condition>.path` as written (the
    /// subsection, such as `gitdir:~/work/`); `None` for `include.path`.
    pub condition: Option<Vec<u8>>,
    /// Whether the condition holds (always true for `include.path`).
    pub held: bool,
    /// The pattern git matched for a `gitdir:`, `gitdir/i:`, `onbranch:` or
    /// `hasconfig:remote.*.url:` condition, as git builds it: `~/` and
    /// `./` expanded, `**/` put in front of a relative `gitdir:` pattern,
    /// `**` after a trailing `/`. `None` for `include.path`, an unknown
    /// condition, and a `gitdir:` or `onbranch:` condition git did not
    /// match because there is no repository (or `HEAD` is detached).
    pub pattern: Option<Vec<u8>>,
    /// The path git looked for, after `interpolate_path` and relative to
    /// the including file's directory; `None` when the condition is false
    /// or git stopped before it had a path.
    pub target: Option<Vec<u8>>,
    /// What git did.
    pub outcome: IncludeOutcome,
}

/// The configuration with includes resolved.
#[derive(Clone, Debug)]
pub struct Loaded {
    files: Vec<Vec<u8>>,
    /// For each file: the index of its top-level file, and whether it is
    /// included.
    origins: Vec<(usize, bool)>,
    entries: Vec<(usize, Entry)>,
    missing: Vec<(Vec<u8>, usize, Vec<u8>)>,
    includes: Vec<Include>,
    result: Result<(), LoadError>,
    dialect: Dialect,
}

impl Loaded {
    /// Every entry git delivered, in order, with its file. On error, the
    /// entries before the error (what `git config --list` had printed).
    pub fn entries(&self) -> impl Iterator<Item = Located<'_>> + '_ {
        self.entries.iter().map(move |(f, e)| Located {
            path: &self.files[*f],
            entry: e,
            root: self.origins[*f].0,
            included: self.origins[*f].1,
        })
    }

    /// Every file read, in the order git opened them (a file included twice
    /// is listed twice).
    pub fn files(&self) -> &[Vec<u8>] {
        &self.files
    }

    /// Includes git skipped because the file does not exist, which it does
    /// without a word: the including file, the line of the `path` entry,
    /// and the path git looked for. An include met twice is listed twice.
    pub fn missing(&self) -> impl Iterator<Item = (&[u8], usize, &[u8])> + '_ {
        self.missing
            .iter()
            .map(|(f, l, p)| (f.as_slice(), *l, p.as_slice()))
    }

    /// Every `include.path` and `includeIf.<condition>.path` git met, in
    /// order, with whether its condition held and what git did with it.
    pub fn includes(&self) -> &[Include] {
        &self.includes
    }

    /// Whether loading completed.
    pub fn result(&self) -> Result<(), &LoadError> {
        self.result.as_ref().map(|_| ())
    }

    /// The merged entries as a [`Config`], for lookups (`get`, `get_bool`,
    /// ...). Spans in it refer to each entry's own file.
    pub fn config(&self) -> Config {
        Config {
            entries: self.entries.iter().map(|(_, e)| e.clone()).collect(),
            dialect: self.dialect,
        }
    }

    /// `git config --includes --list` output, with `--show-origin` when
    /// `origin` is true, `-z` form when `nul` is true.
    pub fn list(&self, nul: bool, origin: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for (f, e) in &self.entries {
            if origin {
                out.extend_from_slice(b"file:");
                if nul {
                    out.extend_from_slice(&self.files[*f]);
                    out.push(0);
                } else {
                    quote_c_style(&self.files[*f], &mut out);
                    out.push(b'\t');
                }
            }
            crate::push_listed(&mut out, e, nul);
        }
        out
    }
}

/// git's `quote_c_style` with `core.quotePath=true`: the name as is when it
/// needs no quoting, else in double quotes with C escapes and octal for
/// control and non-ASCII bytes.
pub fn quote_c_style(name: &[u8], out: &mut Vec<u8>) {
    fn esc(c: u8) -> Option<u8> {
        Some(match c {
            0x07 => b'a',
            0x08 => b'b',
            b'\t' => b't',
            b'\n' => b'n',
            0x0b => b'v',
            0x0c => b'f',
            b'\r' => b'r',
            b'"' => b'"',
            b'\\' => b'\\',
            _ => return None,
        })
    }
    let plain = |c: u8| (0x20..0x7f).contains(&c) && c != b'"' && c != b'\\';
    if name.iter().all(|&c| plain(c)) {
        out.extend_from_slice(name);
        return;
    }
    out.push(b'"');
    for &c in name {
        if plain(c) {
            out.push(c);
        } else if let Some(e) = esc(c) {
            out.push(b'\\');
            out.push(e);
        } else {
            out.push(b'\\');
            out.push(b'0' + (c >> 6));
            out.push(b'0' + ((c >> 3) & 7));
            out.push(b'0' + (c & 7));
        }
    }
    out.push(b'"');
}

/// Read `files` in order (git's system, global, local, ... sequence; or the
/// one file of `git config --file`) and follow their includes.
///
/// Top-level files that are missing are skipped, as git skips a missing
/// `~/.gitconfig`. (`git config --file F` instead dies when `F` is
/// missing.) A top-level file that is a directory or unreadable stops with
/// [`LoadErrorKind::Unreadable`].
pub fn load<E: Env + ?Sized>(env: &mut E, files: &[&[u8]], opts: Options) -> Loaded {
    let mut w = Walk {
        env,
        opts,
        roots: files,
        root: 0,
        files: Vec::new(),
        origins: Vec::new(),
        entries: Vec::new(),
        missing: Vec::new(),
        includes: Vec::new(),
        urls: None,
        collecting: Vec::new(),
    };
    let mut pass = Pass {
        depth: 0,
        unconditional: false,
    };
    let result = w.roots(&mut pass, Sink::Main);
    Loaded {
        files: w.files,
        origins: w.origins,
        entries: w.entries,
        missing: w.missing,
        includes: w.includes,
        result,
        dialect: opts.dialect,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sink {
    /// The caller's callback: keep the entry.
    Main,
    /// `add_remote_url`, while collecting URLs for `hasconfig:`.
    AddUrls,
    /// `forbid_remote_url`, inside a `hasconfig:` include while collecting.
    Forbid,
}

/// One `config_with_options` call: its own include depth, and whether
/// `hasconfig:` conditions are taken as true (`unconditional_remote_url`).
struct Pass {
    depth: usize,
    unconditional: bool,
}

struct Walk<'a, E: Env + ?Sized> {
    env: &'a mut E,
    opts: Options,
    roots: &'a [&'a [u8]],
    /// The top-level file being read.
    root: usize,
    files: Vec<Vec<u8>>,
    origins: Vec<(usize, bool)>,
    entries: Vec<(usize, Entry)>,
    missing: Vec<(Vec<u8>, usize, Vec<u8>)>,
    includes: Vec<Include>,
    urls: Option<Vec<Vec<u8>>>,
    collecting: Vec<Vec<u8>>,
}

fn err(kind: LoadErrorKind, file: &[u8], line: usize, target: &[u8]) -> LoadError {
    LoadError {
        kind,
        file: file.to_vec(),
        line,
        target: target.to_vec(),
    }
}

fn is_remote_url(key: &[u8]) -> bool {
    let (section, sub, name) = split3(key);
    section == b"remote" && sub.is_some() && name == b"url"
}

impl<E: Env + ?Sized> Walk<'_, E> {
    fn roots(&mut self, pass: &mut Pass, sink: Sink) -> Result<(), LoadError> {
        // A `hasconfig:` condition reads all the files again, from within
        // one of them.
        let outer = self.root;
        for (i, &root) in self.roots.iter().enumerate() {
            self.root = i;
            match self.env.fetch(root) {
                Fetch::Found(bytes) => self.file(pass, root, &bytes, sink)?,
                Fetch::Missing => {}
                Fetch::Directory | Fetch::Inaccessible => {
                    return Err(err(LoadErrorKind::Unreadable, root, 0, root));
                }
            }
        }
        self.root = outer;
        Ok(())
    }

    /// `git_config_from_file` with `git_config_include` as the callback.
    fn file(
        &mut self,
        pass: &mut Pass,
        path: &[u8],
        bytes: &[u8],
        sink: Sink,
    ) -> Result<(), LoadError> {
        let (entries, fail) = match parse_with(bytes, self.opts.dialect) {
            Ok(cfg) => (cfg.entries, None),
            Err(e) => (e.before, Some(e.fail)),
        };
        let index = self.files.len();
        if sink == Sink::Main {
            self.files.push(path.to_vec());
            self.origins.push((self.root, pass.depth > 0));
        }
        for e in entries {
            let key = e.key.clone();
            let line = e.line;
            let value = e.value.clone();
            // The callback first.
            match sink {
                Sink::Main => self.entries.push((index, e)),
                Sink::AddUrls if is_remote_url(&key) => match value.clone() {
                    Some(v) => self.collecting.push(v),
                    None if self.opts.valueless_url == ValuelessUrl::Fail => {
                        return Err(err(LoadErrorKind::ValuelessRemoteUrl, path, line, b""));
                    }
                    None => {}
                },
                Sink::Forbid if is_remote_url(&key) => {
                    return Err(err(LoadErrorKind::RemoteUrlInHasconfig, path, line, b""));
                }
                _ => {}
            }
            if key == b"include.path" {
                let slot = self.record(sink, path, line, None, true, None);
                self.include(pass, sink, path, line, value.as_deref(), slot)?;
            }
            let (section, cond, name) = split3(&key);
            if let (b"includeif", Some(cond)) = (section, cond) {
                let (held, pattern) = self.condition(pass, path, line, cond)?;
                if name == b"path" {
                    let slot = self.record(sink, path, line, Some(cond), held, pattern);
                    if held {
                        let sink = if pass.unconditional {
                            Sink::Forbid
                        } else {
                            sink
                        };
                        self.include(pass, sink, path, line, value.as_deref(), slot)?;
                    }
                }
            }
        }
        match fail {
            Some(f) => Err(err(LoadErrorKind::Syntax(f), path, f.line, b"")),
            None => Ok(()),
        }
    }

    /// `handle_path_include`.
    fn include(
        &mut self,
        pass: &mut Pass,
        sink: Sink,
        from: &[u8],
        line: usize,
        value: Option<&[u8]>,
        slot: Option<usize>,
    ) -> Result<(), LoadError> {
        let Some(value) = value else {
            return Err(err(LoadErrorKind::MissingValue, from, line, b""));
        };
        let Some(expanded) = self.interpolate(value, false, from, line)? else {
            return Err(err(LoadErrorKind::CannotExpand, from, line, value));
        };
        let path = if expanded.first() == Some(&b'/') {
            expanded
        } else {
            let mut p = match from.iter().rposition(|&c| c == b'/') {
                Some(s) => from[..=s].to_vec(),
                None => Vec::new(),
            };
            p.extend_from_slice(&expanded);
            p
        };
        if let Some(i) = slot {
            self.includes[i].target = Some(path.clone());
        }
        let fetched = self.env.fetch(&path);
        match fetched {
            Fetch::Missing => {
                if sink == Sink::Main {
                    self.missing.push((from.to_vec(), line, path));
                }
                if let Some(i) = slot {
                    self.includes[i].outcome = IncludeOutcome::Missing;
                }
                return Ok(());
            }
            Fetch::Inaccessible => {
                return Err(err(LoadErrorKind::Inaccessible, from, line, &path));
            }
            _ => {}
        }
        if pass.depth + 1 > MAX_DEPTH {
            return Err(err(LoadErrorKind::TooDeep, from, line, &path));
        }
        match fetched {
            Fetch::Found(bytes) => {
                if let Some(i) = slot {
                    self.includes[i].outcome = IncludeOutcome::Read;
                }
                pass.depth += 1;
                let r = self.file(pass, &path, &bytes, sink);
                pass.depth -= 1;
                r
            }
            _ => Err(err(LoadErrorKind::Directory, from, line, &path)),
        }
    }

    /// Note an include entry met on the main pass; its index, for
    /// [`include`](Self::include) to fill in the target and outcome.
    fn record(
        &mut self,
        sink: Sink,
        file: &[u8],
        line: usize,
        condition: Option<&[u8]>,
        held: bool,
        pattern: Option<Vec<u8>>,
    ) -> Option<usize> {
        if sink != Sink::Main {
            return None;
        }
        self.includes.push(Include {
            file: file.to_vec(),
            line,
            condition: condition.map(<[u8]>::to_vec),
            held,
            pattern,
            target: None,
            outcome: if held {
                IncludeOutcome::Failed
            } else {
                IncludeOutcome::ConditionFalse
            },
        });
        Some(self.includes.len() - 1)
    }

    /// `interpolate_path`. `Ok(None)` is git's NULL (cannot expand).
    fn interpolate(
        &mut self,
        path: &[u8],
        real_home: bool,
        from: &[u8],
        line: usize,
    ) -> Result<Option<Vec<u8>>, LoadError> {
        if let Some(rest) = path.strip_prefix(b"%(prefix)/") {
            // system_path()
            if rest.first() == Some(&b'/') {
                return Ok(Some(rest.to_vec()));
            }
            let mut p = self.env.prefix();
            p.push(b'/');
            p.extend_from_slice(rest);
            return Ok(Some(p));
        }
        if path.first() != Some(&b'~') {
            return Ok(Some(path.to_vec()));
        }
        let slash = path.iter().position(|&c| c == b'/').unwrap_or(path.len());
        let user = &path[1..slash];
        let mut out = if user.is_empty() {
            let Some(home) = self.env.home() else {
                return Ok(None);
            };
            if real_home {
                match self.env.real_path(&home) {
                    Some(r) => r,
                    None => return Err(err(LoadErrorKind::InvalidPath, from, line, &home)),
                }
            } else {
                home
            }
        } else {
            match self.env.user_home(user) {
                Some(h) => h,
                None => return Ok(None),
            }
        };
        out.extend_from_slice(&path[slash..]);
        Ok(Some(out))
    }

    /// `include_condition_is_true`.
    fn condition(
        &mut self,
        pass: &mut Pass,
        from: &[u8],
        line: usize,
        cond: &[u8],
    ) -> Result<(bool, Option<Vec<u8>>), LoadError> {
        if let Some(pat) = cond.strip_prefix(b"gitdir:") {
            self.gitdir(from, line, pat, false)
        } else if let Some(pat) = cond.strip_prefix(b"gitdir/i:") {
            self.gitdir(from, line, pat, true)
        } else if let Some(pat) = cond.strip_prefix(b"onbranch:") {
            Ok(self.onbranch(pat))
        } else if let Some(pat) = cond.strip_prefix(b"hasconfig:remote.*.url:") {
            if pass.unconditional {
                return Ok((true, Some(pat.to_vec())));
            }
            if self.urls.is_none() {
                self.collect_urls()?;
            }
            let urls = self.urls.as_deref().unwrap_or_default();
            Ok((
                urls.iter().any(|u| wildmatch(pat, u, PATHNAME)),
                Some(pat.to_vec()),
            ))
        } else {
            Ok((false, None))
        }
    }

    /// `populate_remote_urls`: a whole new pass over every file, with
    /// `hasconfig:` conditions taken as true.
    fn collect_urls(&mut self) -> Result<(), LoadError> {
        let mut pass = Pass {
            depth: 0,
            unconditional: true,
        };
        self.collecting.clear();
        let r = self.roots(&mut pass, Sink::AddUrls);
        self.urls = Some(core::mem::take(&mut self.collecting));
        r
    }

    /// `include_by_gitdir`.
    fn gitdir(
        &mut self,
        from: &[u8],
        line: usize,
        cond: &[u8],
        icase: bool,
    ) -> Result<(bool, Option<Vec<u8>>), LoadError> {
        let Some(gd) = self.env.git_dir() else {
            return Ok((false, None));
        };
        // prepare_include_condition_pattern
        let mut pat = match self.interpolate(cond, true, from, line)? {
            Some(p) => p,
            None => cond.to_vec(),
        };
        let mut prefix = 0;
        if pat.len() >= 2 && pat[0] == b'.' && pat[1] == b'/' {
            let Some(real) = self.env.real_path(from) else {
                return Err(err(LoadErrorKind::InvalidPath, from, line, from));
            };
            let slash = real.iter().rposition(|&c| c == b'/').unwrap_or(0);
            let mut p = real[..slash].to_vec();
            p.extend_from_slice(&pat[1..]);
            pat = p;
            prefix = slash + 1;
        } else if pat.first() != Some(&b'/') {
            let mut p = b"**/".to_vec();
            p.extend_from_slice(&pat);
            pat = p;
        }
        if pat.last() == Some(&b'/') {
            pat.extend_from_slice(b"**");
        }
        let flags = PATHNAME | if icase { CASEFOLD } else { 0 };
        for text in [&gd.real, &gd.absolute] {
            if prefix > 0 {
                if text.len() < prefix {
                    return Ok((false, Some(pat)));
                }
                let same = if icase {
                    pat[..prefix].eq_ignore_ascii_case(&text[..prefix])
                } else {
                    pat[..prefix] == text[..prefix]
                };
                if !same {
                    return Ok((false, Some(pat)));
                }
            }
            if wildmatch(&pat[prefix..], &text[prefix..], flags) {
                return Ok((true, Some(pat)));
            }
        }
        Ok((false, Some(pat)))
    }

    /// `include_by_branch`.
    fn onbranch(&mut self, cond: &[u8]) -> (bool, Option<Vec<u8>>) {
        let Some(branch) = self.env.head_branch() else {
            return (false, None);
        };
        let mut pat = cond.to_vec();
        if pat.last() == Some(&b'/') {
            pat.extend_from_slice(b"**");
        }
        (wildmatch(&pat, &branch, PATHNAME), Some(pat))
    }
}

#[cfg(feature = "std")]
mod std_env;
#[cfg(feature = "std")]
pub use std_env::StdEnv;

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;
    use alloc::string::ToString;
    use alloc::vec;

    #[derive(Default)]
    struct Mem {
        files: BTreeMap<Vec<u8>, Vec<u8>>,
        dirs: Vec<Vec<u8>>,
        home: Option<Vec<u8>>,
        git: Option<GitDir>,
        branch: Option<Vec<u8>>,
    }

    impl Env for Mem {
        fn fetch(&mut self, path: &[u8]) -> Fetch {
            if let Some(b) = self.files.get(path) {
                Fetch::Found(b.clone())
            } else if self.dirs.iter().any(|d| d == path) {
                Fetch::Directory
            } else {
                Fetch::Missing
            }
        }
        fn home(&mut self) -> Option<Vec<u8>> {
            self.home.clone()
        }
        fn user_home(&mut self, _: &[u8]) -> Option<Vec<u8>> {
            None
        }
        fn prefix(&mut self) -> Vec<u8> {
            b"/usr".to_vec()
        }
        fn real_path(&mut self, path: &[u8]) -> Option<Vec<u8>> {
            Some(path.to_vec())
        }
        fn git_dir(&mut self) -> Option<GitDir> {
            self.git.clone()
        }
        fn head_branch(&mut self) -> Option<Vec<u8>> {
            self.branch.clone()
        }
    }

    fn mem(files: &[(&str, &str)]) -> Mem {
        Mem {
            files: files
                .iter()
                .map(|(p, c)| (p.as_bytes().to_vec(), c.as_bytes().to_vec()))
                .collect(),
            home: Some(b"/h".to_vec()),
            git: Some(GitDir {
                real: b"/w/repo/.git".to_vec(),
                absolute: b"/link/repo/.git".to_vec(),
            }),
            branch: Some(b"topic/x".to_vec()),
            ..Mem::default()
        }
    }

    fn listed(env: &mut Mem, top: &str) -> (alloc::string::String, Option<LoadError>) {
        let l = load(env, &[top.as_bytes()], Options::default());
        let s = alloc::string::String::from_utf8(l.list(false, true)).unwrap();
        (s, l.result().err().cloned())
    }

    #[test]
    fn relative_to_including_file() {
        let mut env = mem(&[
            ("/c/top", "[a]\nx=1\n[include]\npath=sub/inner\n[a]\ny=2\n"),
            ("/c/sub/inner", "[b]\nz=3\n[include]\npath=../last\n"),
            ("/c/sub/../last", "[c]\nw\n"),
        ]);
        let (s, e) = listed(&mut env, "/c/top");
        assert_eq!(e, None);
        assert_eq!(
            s,
            "file:/c/top\ta.x=1\nfile:/c/top\tinclude.path=sub/inner\n\
             file:/c/sub/inner\tb.z=3\nfile:/c/sub/inner\tinclude.path=../last\n\
             file:/c/sub/../last\tc.w\nfile:/c/top\ta.y=2\n"
        );
    }

    #[test]
    fn conditions() {
        let mut env = mem(&[
            (
                "/c/top",
                "[includeIf \"gitdir:/link/\"]path=a\n\
                 [includeIf \"gitdir:repo\"]path=b\n\
                 [includeIf \"gitdir/i:/W/\"]path=c\n\
                 [includeIf \"onbranch:topic/\"]path=d\n\
                 [includeIf \"onbranch:topic\"]path=e\n\
                 [includeIf \"hasconfig:remote.*.url:https://*/**\"]path=f\n\
                 [remote \"o\"]url=https://example.com/r.git\n",
            ),
            ("/c/a", "[got]a\n"),
            ("/c/b", "[got]b\n"),
            ("/c/c", "[got]c\n"),
            ("/c/d", "[got]d\n"),
            ("/c/e", "[got]e\n"),
            ("/c/f", "[got]f\n"),
        ]);
        let l = load(&mut env, &[b"/c/top"], Options::default());
        assert_eq!(l.result(), Ok(()));
        let got: Vec<&[u8]> = l
            .entries()
            .filter(|e| e.entry.section() == b"got")
            .map(|e| e.entry.name())
            .collect();
        // "gitdir:repo" is "**/repo": it would need to end in "repo".
        assert_eq!(got, vec![&b"a"[..], b"c", b"d", b"f"]);
    }

    #[test]
    fn errors() {
        let mut env = mem(&[("/c/loop", "[include]path=loop\n")]);
        let (s, e) = listed(&mut env, "/c/loop");
        assert_eq!(s.lines().count(), MAX_DEPTH + 1);
        assert_eq!(e.unwrap().kind, LoadErrorKind::TooDeep);

        let mut env = mem(&[("/c/t", "[include]path\n")]);
        let e = listed(&mut env, "/c/t").1.unwrap();
        assert_eq!((e.kind, e.line), (LoadErrorKind::MissingValue, 1));

        let mut env = mem(&[("/c/t", "[x]a=1\n[include]path=d\n")]);
        env.dirs.push(b"/c/d".to_vec());
        let e = listed(&mut env, "/c/t").1.unwrap();
        assert_eq!((e.kind, e.line), (LoadErrorKind::Directory, 2));
        assert_eq!(e.to_string(), "bad config line 2 in file /c/t");

        let mut env = mem(&[
            ("/c/t", "[includeIf \"hasconfig:remote.*.url:x\"]path=i\n"),
            ("/c/i", "[remote \"o\"]url=x\n"),
        ]);
        let e = listed(&mut env, "/c/t").1.unwrap();
        assert_eq!(e.kind, LoadErrorKind::RemoteUrlInHasconfig);

        let mut env = mem(&[(
            "/c/t",
            "[remote \"o\"]url\n[includeIf \"hasconfig:remote.*.url:x\"]path=i\n",
        )]);
        assert_eq!(listed(&mut env, "/c/t").1, None);
        let l = load(&mut env, &[b"/c/t"], Options::git(Dialect::Git244, true));
        assert_eq!(l.result().unwrap_err().exit_code(), 139);
    }

    #[test]
    fn quoting() {
        let mut out = Vec::new();
        quote_c_style(b"a b", &mut out);
        quote_c_style(b"\t\"\\\x01\xc3\xa9", &mut out);
        assert_eq!(out, b"a b\"\\t\\\"\\\\\\001\\303\\251\"");
    }
}
