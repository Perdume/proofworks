//! [`StdEnv`]: the [`Env`] of a git process, from the real file system.

use std::path::{Path, PathBuf};
use std::vec::Vec;

use super::{Env, Fetch, GitDir, Scope};

#[cfg(unix)]
fn os(p: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(p))
}

#[cfg(not(unix))]
fn os(p: &[u8]) -> PathBuf {
    PathBuf::from(std::string::String::from_utf8_lossy(p).into_owned())
}

#[cfg(unix)]
fn bytes(p: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn bytes(p: &Path) -> Vec<u8> {
    p.to_string_lossy().as_bytes().to_vec()
}

#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => {
            (x.dev() != 0 || x.ino() != 0) && x.dev() == y.dev() && x.ino() == y.ino()
        }
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// The environment of a `git` process: files from the file system, `$HOME`,
/// `$PWD`, `/etc/passwd`, and a repository found the way git finds it.
///
/// ```no_run
/// use gitconfig::include::{StdEnv, Options, load};
/// let mut env = StdEnv::from_process().unwrap();
/// let home = std::env::var("HOME").unwrap();
/// let global = format!("{home}/.gitconfig");
/// let cfg = load(&mut env, &[global.as_bytes(), b".git/config"], Options::default());
/// println!("{}", String::from_utf8_lossy(&cfg.list(false, true)));
/// ```
#[derive(Clone, Debug)]
pub struct StdEnv {
    /// Physical current directory (what `getcwd` returns).
    cwd: PathBuf,
    pwd: Option<Vec<u8>>,
    home: Option<Vec<u8>>,
    prefix: Vec<u8>,
    passwd: PathBuf,
    /// The git dir as git holds it, and the directory git runs in after
    /// setup (the work tree top when it moved there).
    git: Option<(Vec<u8>, PathBuf)>,
}

impl StdEnv {
    /// An environment rooted at `cwd`, with no `$PWD`, no `$HOME` and no
    /// repository. Relative paths are read from `cwd`.
    pub fn new(cwd: impl AsRef<Path>) -> std::io::Result<StdEnv> {
        Ok(StdEnv {
            cwd: std::fs::canonicalize(cwd)?,
            pwd: None,
            home: None,
            prefix: b"/usr".to_vec(),
            passwd: PathBuf::from("/etc/passwd"),
            git: None,
        })
    }

    /// The current process: its directory, `$PWD`, `$HOME`, and the
    /// repository from `$GIT_DIR` or found from the current directory.
    pub fn from_process() -> std::io::Result<StdEnv> {
        let env_bytes = |k: &str| std::env::var_os(k).map(|v| bytes(Path::new(&v)));
        let mut e = StdEnv::new(std::env::current_dir()?)?
            .with_pwd(env_bytes("PWD").as_deref())
            .with_home(env_bytes("HOME").as_deref());
        e = match env_bytes("GIT_DIR") {
            Some(d) => e.with_git_dir(&d),
            None => e.discover(),
        };
        Ok(e)
    }

    /// Where git looks for the value of a key it reads as a path
    /// (`git_config_pathname`, such as `core.excludesFile`): `~/`, `~user/`
    /// and `%(prefix)/` expanded, and a relative path taken from the
    /// directory git runs in (the top of the work tree in a repository,
    /// else the current directory). `None` when git cannot expand the path
    /// (`~/` without `$HOME`, a user it does not know): git dies there.
    /// Strip git 2.52's `:(optional)` prefix first.
    pub fn config_path(&mut self, value: &[u8]) -> Option<PathBuf> {
        let expanded = if let Some(rest) = value.strip_prefix(b"%(prefix)/") {
            if rest.first() == Some(&b'/') {
                rest.to_vec()
            } else {
                let mut p = self.prefix.clone();
                p.push(b'/');
                p.extend_from_slice(rest);
                p
            }
        } else if value.first() == Some(&b'~') {
            let slash = value.iter().position(|&c| c == b'/').unwrap_or(value.len());
            let user = &value[1..slash];
            let mut out = if user.is_empty() {
                self.home.clone()?
            } else {
                Env::user_home(self, user)?
            };
            out.extend_from_slice(&value[slash..]);
            out
        } else {
            value.to_vec()
        };
        let p = os(&expanded);
        Some(if p.is_absolute() {
            p
        } else {
            match &self.git {
                Some((_, run_dir)) => run_dir.join(p),
                None => self.cwd.join(p),
            }
        })
    }

    /// Set `$PWD` (used for the absolute form of the git dir).
    pub fn with_pwd(mut self, pwd: Option<&[u8]>) -> StdEnv {
        self.pwd = pwd.map(<[u8]>::to_vec);
        self
    }

    /// Set `$HOME`.
    pub fn with_home(mut self, home: Option<&[u8]>) -> StdEnv {
        self.home = home.map(<[u8]>::to_vec);
        self
    }

    /// Set git's install prefix for `%(prefix)/` (default `/usr`).
    pub fn with_prefix(mut self, prefix: &[u8]) -> StdEnv {
        self.prefix = prefix.to_vec();
        self
    }

    /// Use this file instead of `/etc/passwd` for `~user/`.
    pub fn with_passwd(mut self, path: impl AsRef<Path>) -> StdEnv {
        self.passwd = path.as_ref().to_path_buf();
        self
    }

    /// Use this git dir (relative to the current directory, as in
    /// `$GIT_DIR`). A `gitdir:` file is followed.
    pub fn with_git_dir(mut self, git_dir: &[u8]) -> StdEnv {
        let p = self.resolve(git_dir);
        let held = if p.is_file() {
            match read_gitfile(&p) {
                Some(t) => t,
                None => git_dir.to_vec(),
            }
        } else {
            git_dir.to_vec()
        };
        self.git = Some((held, self.cwd.clone()));
        self
    }

    /// Find the repository from the current directory, as git does: the
    /// first directory upwards with a `.git` (directory or `gitdir:` file),
    /// or that is itself a bare repository, not going up into
    /// `$GIT_CEILING_DIRECTORIES`.
    pub fn discover(self) -> StdEnv {
        let ceilings: Vec<PathBuf> = std::env::var_os("GIT_CEILING_DIRECTORIES")
            .map(|v| {
                std::env::split_paths(&v)
                    .filter(|p| p.is_absolute())
                    .collect()
            })
            .unwrap_or_default();
        self.discover_below(&ceilings)
    }

    /// [`discover`](Self::discover) with explicit ceiling directories.
    pub fn discover_below(mut self, ceilings: &[PathBuf]) -> StdEnv {
        let mut dir = self.cwd.clone();
        loop {
            let dotgit = dir.join(".git");
            if dotgit.is_file() {
                if let Some(t) = read_gitfile(&dotgit) {
                    self.git = Some((t, dir));
                    return self;
                }
            } else if is_git_directory(&dotgit) {
                self.git = Some((b".git".to_vec(), dir));
                return self;
            }
            if is_git_directory(&dir) {
                let held = if dir == self.cwd {
                    b".".to_vec()
                } else {
                    bytes(&dir)
                };
                self.git = Some((held, dir));
                return self;
            }
            let Some(parent) = dir.parent() else {
                return self;
            };
            if ceilings
                .iter()
                .filter_map(|c| std::fs::canonicalize(c).ok())
                .any(|c| c == parent)
            {
                return self;
            }
            dir = parent.to_path_buf();
        }
    }

    /// The files a git command run here reads, in git's order
    /// (`do_git_config_sequence`), for [`load`](super::load), which skips
    /// the missing ones as git does:
    ///
    /// 1. the system file: `$GIT_CONFIG_SYSTEM`, else `/etc/gitconfig`
    ///    (`<prefix>/etc/gitconfig` when the prefix is not `/usr`); none
    ///    when `$GIT_CONFIG_NOSYSTEM` is true;
    /// 2. the global files: `$GIT_CONFIG_GLOBAL` alone, else
    ///    `$XDG_CONFIG_HOME/git/config` (`~/.config/git/config` when that
    ///    is unset or empty) and then `~/.gitconfig`;
    /// 3. the repository's `config`, in its common directory
    ///    (`$GIT_COMMON_DIR`, or the `commondir` file of a linked worktree);
    /// 4. the worktree's `config.worktree`, when the repository's `config`
    ///    sets `extensions.worktreeConfig`.
    ///
    /// `var` looks up an environment variable (`std::env::var_os` for the
    /// current process). The error is git's for a `$GIT_CONFIG_NOSYSTEM`
    /// that is not a boolean.
    pub fn config_files(
        &mut self,
        var: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> std::io::Result<Vec<Vec<u8>>> {
        Ok(self
            .config_scopes(var)?
            .into_iter()
            .map(|(_, p)| p)
            .collect())
    }

    /// [`config_files`](Self::config_files), each with its scope: which
    /// file it is decides which settings git reads from it (a repository's
    /// `config` cannot set `safe.directory`; only it can set
    /// `core.worktree`; see [`lint::scoped_key`](crate::lint::scoped_key)).
    pub fn config_scopes(
        &mut self,
        mut var: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> std::io::Result<Vec<(Scope, Vec<u8>)>> {
        let mut out = Vec::new();
        let no_system = match var("GIT_CONFIG_NOSYSTEM") {
            None => false,
            Some(v) => crate::value::boolean(Some(&v)).map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    std::format!(
                        "bad boolean environment value '{}' for 'GIT_CONFIG_NOSYSTEM'",
                        std::string::String::from_utf8_lossy(&v)
                    ),
                )
            })?,
        };
        if !no_system {
            out.push((
                Scope::System,
                match var("GIT_CONFIG_SYSTEM") {
                    Some(v) => v,
                    None if self.prefix == b"/usr" => b"/etc/gitconfig".to_vec(),
                    None => {
                        let mut p = self.prefix.clone();
                        p.extend_from_slice(b"/etc/gitconfig");
                        p
                    }
                },
            ));
        }
        match var("GIT_CONFIG_GLOBAL") {
            Some(v) => out.push((Scope::Global, v)),
            None => {
                let home = self.home.clone();
                match var("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
                    Some(mut x) => {
                        x.extend_from_slice(b"/git/config");
                        out.push((Scope::Global, x));
                    }
                    None => {
                        if let Some(mut h) = home.clone() {
                            h.extend_from_slice(b"/.config/git/config");
                            out.push((Scope::Global, h));
                        }
                    }
                }
                if let Some(mut h) = home {
                    h.extend_from_slice(b"/.gitconfig");
                    out.push((Scope::Global, h));
                }
            }
        }
        let Some((held, base)) = &self.git else {
            return Ok(out);
        };
        let git_dir = match &held[..] {
            b"." => base.clone(),
            h if os(h).is_absolute() => os(h),
            h => base.join(os(h)),
        };
        let common = match var("GIT_COMMON_DIR") {
            Some(c) => self.resolve(&c),
            None => match std::fs::read(git_dir.join("commondir")) {
                Ok(mut t) => {
                    while matches!(t.last(), Some(b'\n' | b'\r')) {
                        t.pop();
                    }
                    let p = os(&t);
                    let p = if p.is_absolute() { p } else { git_dir.join(p) };
                    std::fs::canonicalize(&p).unwrap_or(p)
                }
                Err(_) => git_dir.clone(),
            },
        };
        let config = common.join("config");
        let worktree_config = std::fs::read(&config).ok().is_some_and(|b| {
            crate::parse_with(&b, crate::Dialect::default())
                .ok()
                .and_then(|c| c.get_bool("extensions.worktreeconfig"))
                .is_some_and(|r| r == Ok(true))
        });
        out.push((Scope::Local, bytes(&config)));
        if worktree_config {
            out.push((Scope::Worktree, bytes(&git_dir.join("config.worktree"))));
        }
        Ok(out)
    }

    fn resolve(&self, p: &[u8]) -> PathBuf {
        let path = os(p);
        if path.is_absolute() {
            path
        } else {
            self.cwd.join(path)
        }
    }

    fn git_path(&self, rel: &str) -> Option<PathBuf> {
        let (held, base) = self.git.as_ref()?;
        let p = os(held);
        let d = if p.is_absolute() { p } else { base.join(p) };
        Some(d.join(rel))
    }
}

fn read_gitfile(p: &Path) -> Option<Vec<u8>> {
    let text = std::fs::read(p).ok()?;
    let rest = text.strip_prefix(b"gitdir: ")?;
    let end = rest
        .iter()
        .rposition(|c| !matches!(c, b'\n' | b'\r' | b' ' | b'\t'))
        .map_or(0, |i| i + 1);
    let target = os(&rest[..end]);
    let full = if target.is_absolute() {
        target
    } else {
        p.parent()?.join(target)
    };
    real_path(&bytes(&full), Path::new("/"))
}

/// git's `is_git_directory`: `objects/` and `refs/` exist and `HEAD` passes
/// `validate_headref`.
fn is_git_directory(d: &Path) -> bool {
    d.join("objects").is_dir() && d.join("refs").is_dir() && valid_head(&d.join("HEAD"))
}

/// `validate_headref`: a symbolic link into `refs/`, `ref:` + `refs/...`, or
/// an object name (40 or 64 hex digits) at the start.
fn valid_head(p: &Path) -> bool {
    if let Ok(m) = std::fs::symlink_metadata(p) {
        if m.file_type().is_symlink() {
            return std::fs::read_link(p).is_ok_and(|t| bytes(&t).starts_with(b"refs/"));
        }
    }
    let Ok(text) = std::fs::read(p) else {
        return false;
    };
    let mut buf = &text[..text.len().min(255)];
    if let Some(rest) = buf.strip_prefix(b"ref:") {
        buf = rest;
        while let [b'\t' | b'\n' | b'\r' | b' ', tail @ ..] = buf {
            buf = tail;
        }
        if buf.starts_with(b"refs/") {
            return true;
        }
        return false;
    }
    let hex = buf.iter().take_while(|c| c.is_ascii_hexdigit()).count();
    hex >= 40
}

/// git's `strbuf_realpath` (abspath.c): symbolic links resolved one
/// component at a time, `.` and `..` folded, the last component allowed to
/// be missing. `None` is git's "Invalid path" death.
pub(super) fn real_path(path: &[u8], cwd: &Path) -> Option<Vec<u8>> {
    if path.is_empty() {
        return None;
    }
    let mut remaining: Vec<u8> = path.to_vec();
    let mut resolved: Vec<u8> = Vec::new();
    if remaining[0] == b'/' {
        resolved.push(b'/');
        remaining.remove(0);
    } else {
        resolved = bytes(cwd);
    }
    let mut symlinks = 0;
    while !remaining.is_empty() {
        // get_next_component
        let start = remaining
            .iter()
            .position(|&c| c != b'/')
            .unwrap_or(remaining.len());
        let end = remaining[start..]
            .iter()
            .position(|&c| c == b'/')
            .map_or(remaining.len(), |i| start + i);
        let next = remaining[start..end].to_vec();
        remaining.drain(..end);
        if next.is_empty() || next == b"." {
            continue;
        }
        if next == b".." {
            strip_last_component(&mut resolved);
            continue;
        }
        if resolved.last() != Some(&b'/') {
            resolved.push(b'/');
        }
        resolved.extend_from_slice(&next);
        match std::fs::symlink_metadata(os(&resolved)) {
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound || !remaining.is_empty() {
                    return None;
                }
            }
            Ok(m) if m.file_type().is_symlink() => {
                symlinks += 1;
                if symlinks > 33 {
                    return None;
                }
                let target = bytes(&std::fs::read_link(os(&resolved)).ok()?);
                let mut sym = target;
                if sym.first() == Some(&b'/') {
                    resolved.clear();
                    resolved.push(b'/');
                    sym.remove(0);
                } else {
                    strip_last_component(&mut resolved);
                }
                if !remaining.is_empty() {
                    sym.push(b'/');
                    sym.extend_from_slice(&remaining);
                }
                remaining = sym;
            }
            Ok(_) => {}
        }
    }
    Some(resolved)
}

fn strip_last_component(p: &mut Vec<u8>) {
    let offset = usize::from(p.first() == Some(&b'/'));
    let mut len = p.len();
    while offset < len && p[len - 1] != b'/' {
        len -= 1;
    }
    while offset < len && p[len - 1] == b'/' {
        len -= 1;
    }
    p.truncate(len);
}

/// git's `check_refname_format(name, REFNAME_ALLOW_ONELEVEL)`.
pub(super) fn refname_ok(name: &[u8]) -> bool {
    if name.is_empty() || name == b"@" {
        return false;
    }
    for comp in name.split(|&c| c == b'/') {
        if comp.is_empty() || comp[0] == b'.' || comp.ends_with(b".lock") {
            return false;
        }
        let mut last = 0u8;
        for &c in comp {
            if c < 0x20
                || c == 0x7f
                || matches!(c, b' ' | b'~' | b'^' | b':' | b'?' | b'*' | b'[' | b'\\')
                || (last == b'.' && c == b'.')
                || (last == b'@' && c == b'{')
            {
                return false;
            }
            last = c;
        }
    }
    name.last() != Some(&b'.')
}

impl Env for StdEnv {
    fn fetch(&mut self, path: &[u8]) -> Fetch {
        if path.is_empty() {
            return Fetch::Missing;
        }
        let p = self.resolve(path);
        match std::fs::metadata(&p) {
            Err(e) => match e.kind() {
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Fetch::Missing,
                _ => Fetch::Inaccessible,
            },
            Ok(m) if m.is_dir() => Fetch::Directory,
            Ok(_) => match std::fs::read(&p) {
                Ok(b) => Fetch::Found(b),
                Err(_) => Fetch::Inaccessible,
            },
        }
    }

    fn home(&mut self) -> Option<Vec<u8>> {
        self.home.clone()
    }

    fn user_home(&mut self, user: &[u8]) -> Option<Vec<u8>> {
        let text = std::fs::read(&self.passwd).ok()?;
        text.split(|&c| c == b'\n').find_map(|line| {
            let f: Vec<&[u8]> = line.split(|&c| c == b':').collect();
            (f.len() >= 7 && f[0] == user).then(|| f[5].to_vec())
        })
    }

    fn prefix(&mut self) -> Vec<u8> {
        self.prefix.clone()
    }

    fn real_path(&mut self, path: &[u8]) -> Option<Vec<u8>> {
        real_path(path, &self.cwd)
    }

    fn git_dir(&mut self) -> Option<GitDir> {
        let (held, base) = self.git.clone()?;
        let real = real_path(&held, &base)?;
        let absolute = if held.first() == Some(&b'/') {
            held
        } else {
            let cwd = bytes(&base);
            let mut a = match &self.pwd {
                Some(pwd) if *pwd != cwd && same_file(&os(pwd), &base) => pwd.clone(),
                _ => cwd,
            };
            if a.last() != Some(&b'/') {
                a.push(b'/');
            }
            a.extend_from_slice(&held);
            a
        };
        Some(GitDir { real, absolute })
    }

    fn head_branch(&mut self) -> Option<Vec<u8>> {
        let mut name: Vec<u8> = b"HEAD".to_vec();
        let mut symref = false;
        // refs_resolve_ref_unsafe without RESOLVE_REF_READING, loose refs.
        for _ in 0..5 {
            let path = self.git_path(core::str::from_utf8(&name).ok()?)?;
            let text = match std::fs::read(&path) {
                Ok(t) => t,
                Err(_) => break,
            };
            let end = text
                .iter()
                .rposition(|c| !matches!(c, b'\n' | b'\r' | b' ' | b'\t'))
                .map_or(0, |i| i + 1);
            let Some(rest) = text[..end].strip_prefix(b"ref:") else {
                break;
            };
            let start = rest
                .iter()
                .position(|c| !matches!(c, b'\n' | b'\r' | b' ' | b'\t'))
                .unwrap_or(rest.len());
            name = rest[start..].to_vec();
            symref = true;
            if !refname_ok(&name) {
                return None;
            }
        }
        if !symref {
            return None;
        }
        name.strip_prefix(b"refs/heads/").map(<[u8]>::to_vec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;

    #[test]
    fn refnames() {
        for ok in ["main", "a/b", "a.b", "x@y", "é"] {
            assert!(refname_ok(ok.as_bytes()), "{ok}");
        }
        for bad in [
            "", "@", "a..b", "a/", "/a", "a//b", ".a", "a/.b", "a.lock", "a.", "a@{b", "a b", "a*",
            "a:b",
        ] {
            assert!(!refname_ok(bad.as_bytes()), "{bad}");
        }
    }

    #[test]
    fn real_paths() {
        let root = std::env::temp_dir().join(format!("gitconfig-rp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("a/b", root.join("l")).unwrap();
        let r = bytes(&root);
        let cat = |s: &str| [&r[..], s.as_bytes()].concat();
        assert_eq!(real_path(&cat("/a/./b/../b//"), &root), Some(cat("/a/b")));
        assert_eq!(
            real_path(&cat("/a/missing"), &root),
            Some(cat("/a/missing"))
        );
        assert_eq!(real_path(&cat("/missing/x"), &root), None);
        assert_eq!(real_path(b"a/b", &root), Some(cat("/a/b")));
        #[cfg(unix)]
        assert_eq!(real_path(&cat("/l/../b"), &root), Some(cat("/a/b")));
        assert_eq!(real_path(b"", &root), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
