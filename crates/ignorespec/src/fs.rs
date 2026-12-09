//! Loading the ignore rules of a real working tree (feature `std`).
//!
//! [`Repo::discover`] finds the top of the working tree the way git does
//! (a `.git` directory, or a `.git` file holding `gitdir: ...`), reads
//! `core.excludesFile` and `core.ignoreCase` from the git config files, and
//! loads `$GIT_DIR/info/exclude`. [`Repo::load_for`] reads the `.gitignore`
//! files on the way to a path; [`Repo::walk`] lists the working tree like
//! `git ls-files -o --exclude-standard`, never entering an excluded
//! directory unless asked to.
//!
//! Without a `.git`, [`Repo::plain`] treats a directory as the top and uses
//! its `.gitignore` files only: what tools that honor `.gitignore` outside
//! git repositories do.

use crate::stack::{Decision, Ignore};
use std::borrow::ToOwned;
use std::env;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::string::String;
use std::vec::Vec;

#[cfg(unix)]
fn os_bytes(s: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    s.as_bytes().to_vec()
}
#[cfg(not(unix))]
fn os_bytes(s: &OsStr) -> Vec<u8> {
    s.to_string_lossy().replace('\\', "/").into_bytes()
}
#[cfg(unix)]
fn bytes_os(b: &[u8]) -> &OsStr {
    use std::os::unix::ffi::OsStrExt;
    OsStr::from_bytes(b)
}
#[cfg(not(unix))]
fn bytes_os(b: &[u8]) -> &OsStr {
    OsStr::new(std::str::from_utf8(b).unwrap_or(""))
}

/// The settings git reads for exclusion.
#[derive(Clone, Debug, Default)]
pub struct GitConfig {
    pub excludes_file: Option<PathBuf>,
    pub ignore_case: Option<bool>,
    /// `core.quotePath` (default true).
    pub quote_path: Option<bool>,
    /// `extensions.objectFormat = sha256`.
    pub sha256: bool,
}

/// A working tree and where its ignore rules live.
#[derive(Clone, Debug)]
pub struct Repo {
    /// Top of the working tree.
    pub top: PathBuf,
    /// `$GIT_DIR` (None for [`Repo::plain`]).
    pub git_dir: Option<PathBuf>,
    /// `$GIT_COMMON_DIR`, where `info/exclude` and `config` live.
    pub common_dir: Option<PathBuf>,
    pub config: GitConfig,
    /// The base [`Ignore`]: info/exclude, excludes file, case mode, and the
    /// top-level `.gitignore`.
    pub base: Ignore,
    /// Name of the per-directory file (`.gitignore`).
    pub per_dir: String,
}

fn read_opt(p: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(p) {
        Ok(b) => Ok(Some(b)),
        Err(e)
            if e.kind() == io::ErrorKind::NotFound || e.kind() == io::ErrorKind::NotADirectory =>
        {
            Ok(None)
        }
        Err(e) if e.kind() == io::ErrorKind::IsADirectory => Ok(None),
        Err(e) => Err(e),
    }
}

/// Read a per-directory ignore file; git does not follow a symbolic link here.
fn read_nofollow(p: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_file() => read_opt(p),
        Ok(_) => Ok(None),
        Err(e)
            if e.kind() == io::ErrorKind::NotFound || e.kind() == io::ErrorKind::NotADirectory =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn home() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

fn expand_tilde(v: &str) -> PathBuf {
    if let Some(rest) = v.strip_prefix("~/") {
        if let Some(h) = home() {
            return h.join(rest);
        }
    } else if v == "~" {
        if let Some(h) = home() {
            return h;
        }
    }
    PathBuf::from(v)
}

/// git's boolean syntax.
fn parse_bool(v: Option<&str>) -> Option<bool> {
    match v.map(|s| s.to_ascii_lowercase()) {
        None => Some(true),
        Some(s) => match s.as_str() {
            "true" | "yes" | "on" | "1" => Some(true),
            "false" | "no" | "off" | "0" | "" => Some(false),
            _ => s.parse::<i64>().ok().map(|n| n != 0),
        },
    }
}

/// A small reader for git's config syntax: sections, subsections, quoted
/// values, escapes, comments, line continuations, and `[include] path`.
/// `includeIf` is not evaluated.
pub fn parse_config(text: &str, origin: Option<&Path>, out: &mut GitConfig, depth: u32) {
    let mut section = String::new();
    let mut chars = text.chars().peekable();
    loop {
        // skip whitespace and blank lines
        while matches!(chars.peek(), Some(c) if c.is_whitespace()) {
            chars.next();
        }
        let Some(&c) = chars.peek() else { break };
        if c == '#' || c == ';' {
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            continue;
        }
        if c == '[' {
            chars.next();
            let mut name = String::new();
            let mut sub: Option<String> = None;
            while let Some(c) = chars.next() {
                match c {
                    ']' => break,
                    '"' => {
                        let mut s = String::new();
                        while let Some(c) = chars.next() {
                            match c {
                                '\\' => {
                                    if let Some(n) = chars.next() {
                                        s.push(n);
                                    }
                                }
                                '"' => break,
                                c => s.push(c),
                            }
                        }
                        sub = Some(s);
                    }
                    c if c.is_whitespace() => {}
                    '.' if sub.is_none() => {
                        // [section.sub] old syntax: subsection lowercased
                        let mut s = String::new();
                        while let Some(&c) = chars.peek() {
                            if c == ']' {
                                break;
                            }
                            s.push(c.to_ascii_lowercase());
                            chars.next();
                        }
                        sub = Some(s);
                    }
                    c => name.push(c.to_ascii_lowercase()),
                }
            }
            section = match sub {
                Some(s) => std::format!("{name}.{s}"),
                None => name,
            };
            continue;
        }
        // key [= value]
        let mut key = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_ascii_alphanumeric() || c == '-' {
                key.push(c.to_ascii_lowercase());
                chars.next();
            } else {
                break;
            }
        }
        if key.is_empty() {
            // garbage: skip the line
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            continue;
        }
        while matches!(chars.peek(), Some(' ' | '\t')) {
            chars.next();
        }
        let value = if chars.peek() == Some(&'=') {
            chars.next();
            let mut v = String::new();
            let mut quoted = false;
            let mut pending_ws = String::new();
            let mut started = false;
            while let Some(c) = chars.next() {
                match c {
                    '\n' => break,
                    '\\' => match chars.next() {
                        Some('\n') => continue,
                        Some('\r') if chars.peek() == Some(&'\n') => {
                            chars.next();
                            continue;
                        }
                        Some(e) => {
                            v.push_str(&pending_ws);
                            pending_ws.clear();
                            started = true;
                            v.push(match e {
                                'n' => '\n',
                                't' => '\t',
                                'b' => '\u{8}',
                                o => o,
                            })
                        }
                        None => break,
                    },
                    '"' => {
                        v.push_str(&pending_ws);
                        pending_ws.clear();
                        started = true;
                        quoted = !quoted;
                    }
                    '#' | ';' if !quoted => {
                        for c in chars.by_ref() {
                            if c == '\n' {
                                break;
                            }
                        }
                        break;
                    }
                    c if (c == ' ' || c == '\t' || c == '\r') && !quoted => {
                        if started {
                            pending_ws.push(c);
                        }
                    }
                    c => {
                        v.push_str(&pending_ws);
                        pending_ws.clear();
                        started = true;
                        v.push(c);
                    }
                }
            }
            Some(v)
        } else {
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            None
        };
        match (section.as_str(), key.as_str()) {
            ("core", "excludesfile") => {
                out.excludes_file = value.as_deref().map(expand_tilde);
            }
            ("core", "ignorecase") => out.ignore_case = parse_bool(value.as_deref()),
            ("core", "quotepath") => out.quote_path = parse_bool(value.as_deref()),
            ("extensions", "objectformat") => {
                out.sha256 = value
                    .as_deref()
                    .is_some_and(|v| v.eq_ignore_ascii_case("sha256"))
            }
            ("include", "path") if depth < 10 => {
                if let Some(v) = value {
                    let mut p = expand_tilde(&v);
                    if p.is_relative() {
                        if let Some(dir) = origin.and_then(Path::parent) {
                            p = dir.join(p);
                        }
                    }
                    if let Ok(t) = std::fs::read_to_string(&p) {
                        parse_config(&t, Some(&p), out, depth + 1);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Repo {
    /// Find the working tree containing `start` (a directory).
    pub fn discover(start: &Path) -> io::Result<Repo> {
        let start = std::fs::canonicalize(start)?;
        let mut dir: &Path = &start;
        loop {
            let dotgit = dir.join(".git");
            match std::fs::symlink_metadata(&dotgit) {
                Ok(m) if m.is_dir() => return Repo::open(dir.to_owned(), dotgit),
                Ok(m) if m.is_file() => {
                    let t = std::fs::read_to_string(&dotgit)?;
                    if let Some(g) = t.lines().next().and_then(|l| l.strip_prefix("gitdir: ")) {
                        let g = PathBuf::from(g.trim_end());
                        let g = if g.is_relative() { dir.join(g) } else { g };
                        return Repo::open(dir.to_owned(), g);
                    }
                }
                _ => {}
            }
            match dir.parent() {
                Some(p) => dir = p,
                None => {
                    return Err(io::Error::new(
                        io::ErrorKind::NotFound,
                        "not a git repository (or any parent)",
                    ));
                }
            }
        }
    }

    fn open(top: PathBuf, git_dir: PathBuf) -> io::Result<Repo> {
        let common = match std::fs::read_to_string(git_dir.join("commondir")) {
            Ok(c) => {
                let c = PathBuf::from(c.trim_end());
                if c.is_relative() { git_dir.join(c) } else { c }
            }
            Err(_) => git_dir.clone(),
        };
        let mut config = GitConfig::default();
        let nosystem = env::var_os("GIT_CONFIG_NOSYSTEM")
            .is_some_and(|v| parse_bool(v.to_str()) == Some(true));
        let mut files: Vec<PathBuf> = Vec::new();
        if !nosystem {
            files.push(
                env::var_os("GIT_CONFIG_SYSTEM")
                    .map_or_else(|| PathBuf::from("/etc/gitconfig"), PathBuf::from),
            );
        }
        match env::var_os("GIT_CONFIG_GLOBAL") {
            Some(g) => files.push(PathBuf::from(g)),
            None => {
                let xdg = env::var_os("XDG_CONFIG_HOME")
                    .filter(|x| !x.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| home().map(|h| h.join(".config")));
                if let Some(x) = xdg {
                    files.push(x.join("git/config"));
                }
                if let Some(h) = home() {
                    files.push(h.join(".gitconfig"));
                }
            }
        }
        files.push(common.join("config"));
        for f in &files {
            if let Ok(t) = std::fs::read_to_string(f) {
                parse_config(&t, Some(f), &mut config, 0);
            }
        }
        let mut base = Ignore::new();
        base.set_ignore_case(config.ignore_case.unwrap_or(false));
        let excl = match &config.excludes_file {
            Some(p) => Some(if p.is_relative() {
                top.join(p)
            } else {
                p.clone()
            }),
            None => env::var_os("XDG_CONFIG_HOME")
                .filter(|x| !x.is_empty())
                .map(PathBuf::from)
                .or_else(|| home().map(|h| h.join(".config")))
                .map(|x| x.join("git/ignore")),
        };
        if let Some(p) = &excl {
            if let Some(b) = read_opt(p)? {
                let label = config.excludes_file.as_ref().map_or_else(
                    || p.to_string_lossy().into_owned(),
                    |c| c.to_string_lossy().into_owned(),
                );
                base.set_excludes_file(&label, &b);
            }
        }
        if let Some(b) = read_opt(&common.join("info/exclude"))? {
            base.set_info_exclude(&b);
        }
        let mut repo = Repo {
            top,
            git_dir: Some(git_dir),
            common_dir: Some(common),
            config,
            base,
            per_dir: ".gitignore".into(),
        };
        if let Some(b) = read_nofollow(&repo.top.join(&repo.per_dir))? {
            repo.base.add_gitignore(b"", &b);
        }
        Ok(repo)
    }

    /// A directory that is not (or need not be) a git repository: only its
    /// per-directory `.gitignore` files count.
    pub fn plain(top: &Path) -> io::Result<Repo> {
        let top = std::fs::canonicalize(top)?;
        let mut base = Ignore::new();
        if let Some(b) = read_nofollow(&top.join(".gitignore"))? {
            base.add_gitignore(b"", &b);
        }
        Ok(Repo {
            top,
            git_dir: None,
            common_dir: None,
            config: GitConfig::default(),
            base,
            per_dir: ".gitignore".into(),
        })
    }

    /// Path of `p` relative to the top, as bytes with `/` separators.
    /// `p` may be absolute or relative to `cwd`.
    pub fn relative(&self, cwd: &Path, p: &Path) -> Option<Vec<u8>> {
        let abs = if p.is_absolute() {
            p.to_owned()
        } else {
            cwd.join(p)
        };
        // normalize . and .. lexically, then resolve the existing prefix
        let mut parts: Vec<&OsStr> = Vec::new();
        let mut root = PathBuf::new();
        for c in abs.components() {
            use std::path::Component::*;
            match c {
                Prefix(_) | RootDir => root.push(c.as_os_str()),
                CurDir => {}
                ParentDir => {
                    parts.pop();
                }
                Normal(s) => parts.push(s),
            }
        }
        let mut full = root;
        for s in &parts {
            full.push(s);
        }
        let top = &self.top;
        let rel = full
            .strip_prefix(top)
            .ok()
            .map(Path::to_owned)
            .or_else(|| {
                // cwd may be reached through a symlink: canonicalize the parent
                let parent = full.parent()?;
                let canon = std::fs::canonicalize(parent).ok()?;
                let rel_parent = canon.strip_prefix(top).ok()?.to_owned();
                Some(rel_parent.join(full.file_name()?))
            })?;
        let mut out = Vec::new();
        for (i, c) in rel.components().enumerate() {
            if i > 0 {
                out.push(b'/');
            }
            out.extend_from_slice(&os_bytes(c.as_os_str()));
        }
        Some(out)
    }

    fn load_dir(&self, ig: &mut Ignore, dir: &[u8]) -> io::Result<()> {
        if dir.is_empty() {
            return Ok(());
        }
        let p = self.top.join(bytes_os(dir)).join(&self.per_dir);
        if let Some(b) = read_nofollow(&p)? {
            ig.add_gitignore(dir, &b);
        }
        Ok(())
    }

    /// The rules that apply to `rel` (a path relative to the top): the base
    /// lists plus the `.gitignore` of every directory above it.
    pub fn load_for(&self, rel: &[u8]) -> io::Result<Ignore> {
        let mut ig = self.base.clone();
        for (i, &c) in rel.iter().enumerate() {
            if c == b'/' {
                self.load_dir(&mut ig, &rel[..i])?;
            }
        }
        Ok(ig)
    }

    /// Is the path a directory (not following a final symbolic link)?
    pub fn is_dir(&self, rel: &[u8]) -> bool {
        std::fs::symlink_metadata(self.top.join(bytes_os(rel))).is_ok_and(|m| m.is_dir())
    }

    /// Walk the working tree in git's order (bytewise by path), calling
    /// `f(path, is_dir, decision)` for every file and for every directory
    /// that is not entered. Excluded directories are entered only when
    /// `into_excluded` is set (to list ignored files, like
    /// `git ls-files -o -i`); nothing inside them is read as an ignore
    /// file. Entries named `.git` are skipped, and a directory holding a
    /// `.git` (a nested repository) is reported as a directory and not
    /// entered.
    pub fn walk(
        &self,
        into_excluded: bool,
        f: &mut dyn FnMut(&[u8], bool, &Decision<'_>),
    ) -> io::Result<()> {
        let mut ig = self.base.clone();
        self.walk_dir(&mut ig, &mut Vec::new(), false, into_excluded, f)
    }

    fn walk_dir(
        &self,
        ig: &mut Ignore,
        dir: &mut Vec<u8>,
        in_excluded: bool,
        into_excluded: bool,
        f: &mut dyn FnMut(&[u8], bool, &Decision<'_>),
    ) -> io::Result<()> {
        let abs = if dir.is_empty() {
            self.top.clone()
        } else {
            self.top.join(bytes_os(dir))
        };
        let mut entries: Vec<(Vec<u8>, bool)> = Vec::new();
        for e in std::fs::read_dir(&abs)? {
            let e = e?;
            let name = os_bytes(&e.file_name());
            let skip = if ig.ignore_case() {
                name.eq_ignore_ascii_case(b".git")
            } else {
                name == b".git"
            };
            if !skip {
                entries.push((name, e.file_type()?.is_dir()));
            }
        }
        // git's order: bytewise by path, a directory sorting as "name/"
        entries.sort_by(|a, b| {
            let ka = a.0.iter().copied().chain(a.1.then_some(b'/'));
            let kb = b.0.iter().copied().chain(b.1.then_some(b'/'));
            ka.cmp(kb)
        });
        let n = dir.len();
        for (name, is_dir) in entries {
            if n > 0 {
                dir.push(b'/');
            }
            dir.extend_from_slice(&name);
            let (enter, ignored) = {
                let d = ig.decide(dir, is_dir);
                let ignored = d.is_ignored();
                let nested_repo = is_dir
                    && std::fs::symlink_metadata(self.top.join(bytes_os(dir)).join(".git")).is_ok();
                let enter = is_dir && !nested_repo && (into_excluded || !ignored);
                if !enter {
                    f(dir, is_dir, &d);
                }
                (enter, ignored)
            };
            if enter {
                if ignored || in_excluded {
                    self.walk_dir(ig, dir, true, into_excluded, f)?;
                } else {
                    let p = self.top.join(bytes_os(dir)).join(&self.per_dir);
                    let pushed = match read_nofollow(&p)? {
                        Some(b) => {
                            ig.add_gitignore(dir, &b);
                            true
                        }
                        None => false,
                    };
                    self.walk_dir(ig, dir, false, into_excluded, f)?;
                    if pushed {
                        ig.remove_dir_list(dir);
                    }
                }
            }
            dir.truncate(n);
        }
        Ok(())
    }
}
