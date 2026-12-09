//! Which files `scan` reads: the files named on the command line, and under
//! a named directory the files of the working tree as git sees it.
//!
//! That is every committed file, and every other file that git does not
//! ignore. Ignore rules are git's own, decided by the workspace's
//! `ignorespec` engine: `.gitignore` files on the way down, and inside a
//! repository also `.git/info/exclude` and the user's excludes file. What is
//! committed comes from the repository's index, read here. A pattern in
//! `.gitignore` therefore cannot hide a committed file from the scan, as it
//! cannot hide it from git.
//!
//! `.git` itself is never entered. Symbolic links are neither followed nor
//! read: a link can point outside the tree, at a device, or back at its own
//! parent. A directory with a `.git` of its own (a submodule, a clone) is
//! walked by its own rules.

use ignorespec::fs::Repo;
use ignorespec::Ignore;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Directories nested deeper than this are reported, not entered.
const MAX_DEPTH: usize = 128;

/// A file to read.
#[derive(Debug)]
pub struct Found {
    /// Where it is.
    pub path: PathBuf,
    /// How to show it: the argument it was found under, then the names below
    /// it, separated by `/`.
    pub shown: String,
    /// It was named on the command line (not found in a directory).
    pub named: bool,
    /// Its size in bytes.
    pub size: u64,
}

/// What a walk found.
#[derive(Debug, Default)]
pub struct Walk {
    /// The files, in the order of the arguments; under a directory in
    /// bytewise order of their paths.
    pub files: Vec<Found>,
    /// Paths that could not be listed, with the reason.
    pub errors: Vec<(String, io::Error)>,
    /// What the walk could not take into account, in sentences.
    pub warnings: Vec<String>,
}

/// What a walk leaves out of a directory. A file that is named is always
/// kept.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    /// Leave out the files git ignores (and does not track).
    pub honor_ignore: bool,
    /// Leave out what these `.gitignore`-style patterns match. They are
    /// anchored at each directory that is named.
    pub exclude: &'a [String],
    /// The directory that a relative root is relative to, when it is not
    /// the current one. A file is still shown by the root it was found
    /// under.
    pub base: Option<&'a Path>,
}

/// The files under `roots`.
pub fn collect(roots: &[&str], options: Options) -> Walk {
    let mut walk = Walk::default();
    let exclude = (!options.exclude.is_empty()).then(|| {
        let mut patterns = Ignore::new();
        patterns.add_dir_list(b"", "--exclude", options.exclude.join("\n").as_bytes());
        patterns
    });
    for root in roots {
        let path = options.base.map_or_else(|| PathBuf::from(root), |base| base.join(root));
        let path = path.as_path();
        match fs::metadata(path) {
            Err(error) => walk.errors.push((root.to_string(), error)),
            Ok(meta) if meta.is_dir() => {
                let shown = if matches!(*root, "." | "./" | ".\\") { "" } else { root };
                let (mut tree, mut relative) = (None, Vec::new());
                if options.honor_ignore {
                    match tree_at(path, root, &mut walk.warnings) {
                        Ok((rules, below_top)) => (tree, relative) = (Some(rules), below_top),
                        Err(error) => {
                            walk.errors.push((root.to_string(), error));
                            continue;
                        }
                    }
                }
                let mut walker = Walker { exclude: exclude.as_ref(), honor_ignore: options.honor_ignore, walk: &mut walk };
                walker.descend(path, shown, tree.as_mut(), &mut relative, &mut Vec::new(), false, 0);
            }
            Ok(meta) => walk.files.push(Found { path: path.to_owned(), shown: root.to_string(), named: true, size: meta.len() }),
        }
    }
    walk
}

/// What git ignores and what it tracks in one working tree.
struct Tree {
    rules: Ignore,
    /// The paths in the index, relative to the top, sorted.
    tracked: Vec<Vec<u8>>,
}

impl Tree {
    /// The path is committed (or staged): git never ignores it.
    fn tracks(&self, path: &[u8]) -> bool {
        self.tracked.binary_search_by(|probe| probe.as_slice().cmp(path)).is_ok()
    }

    /// Something below this directory is committed.
    fn tracks_below(&self, dir: &[u8]) -> bool {
        let mut prefix = dir.to_vec();
        prefix.push(b'/');
        let start = self.tracked.partition_point(|probe| probe.as_slice() < prefix.as_slice());
        self.tracked.get(start).is_some_and(|path| path.starts_with(&prefix))
    }
}

/// The rules in force inside `dir`, and the path of `dir` below the top of
/// its working tree (empty when it is the top). `shown` names the directory
/// in a warning.
fn tree_at(dir: &Path, shown: &str, warnings: &mut Vec<String>) -> io::Result<(Tree, Vec<u8>)> {
    if let Ok(repo) = Repo::discover(dir) {
        let canonical = fs::canonicalize(dir)?;
        let mut relative = Vec::new();
        if let Ok(below) = canonical.strip_prefix(&repo.top) {
            for part in below.components() {
                if !relative.is_empty() {
                    relative.push(b'/');
                }
                relative.extend_from_slice(&name_bytes(part.as_os_str()));
            }
        }
        let rules = if relative.is_empty() {
            repo.base.clone()
        } else {
            // The .gitignore files of every directory from the top down to `dir`.
            let mut inside = relative.clone();
            inside.extend_from_slice(b"/-");
            repo.load_for(&inside)?
        };
        // A directory that git ignores is, when it is named, a tree of its own.
        if relative.is_empty() || !rules.is_ignored(&relative, true) {
            let mut tracked = Vec::new();
            let unread = |why: &dyn core::fmt::Display| format!("{shown}: the git index was not read ({why}); committed files that a .gitignore pattern matches are not checked");
            match repo.git_dir.as_ref().map(|git_dir| fs::read(git_dir.join("index"))) {
                Some(Ok(index)) => match index_paths(&index, if repo.config.sha256 { 32 } else { 20 }) {
                    Ok(paths) => tracked = paths,
                    Err(why) => warnings.push(unread(&why)),
                },
                // Nothing is committed or staged yet.
                Some(Err(error)) if error.kind() == io::ErrorKind::NotFound => {}
                Some(Err(error)) => warnings.push(unread(&error)),
                None => {}
            }
            return Ok((Tree { rules, tracked }, relative));
        }
    }
    Ok((Tree { rules: Repo::plain(dir)?.base, tracked: Vec::new() }, Vec::new()))
}

/// The paths in a git index file (format versions 2, 3 and 4), sorted.
/// `hash_len` is 20 for a SHA-1 repository and 32 for a SHA-256 one. `Err`
/// says why the file cannot be used; a split index, which lists only part
/// of the paths, is one such reason.
pub fn index_paths(index: &[u8], hash_len: usize) -> Result<Vec<Vec<u8>>, &'static str> {
    const TRUNCATED: &str = "it ends in the middle of an entry";
    let word = |at: usize| index.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if index.get(..4) != Some(b"DIRC") {
        return Err("it is not an index file");
    }
    let version = word(4).ok_or(TRUNCATED)?;
    if !(2..=4).contains(&version) {
        return Err("its format version is not 2, 3 or 4");
    }
    let count = word(8).ok_or(TRUNCATED)?;
    let mut paths: Vec<Vec<u8>> = Vec::new();
    let mut previous: Vec<u8> = Vec::new();
    let mut at = 12;
    for _ in 0..count {
        // 40 bytes of file status, the object id, 16 bits of flags.
        let flags_at = at + 40 + hash_len;
        let flags = index.get(flags_at..flags_at + 2).map(|b| u16::from_be_bytes([b[0], b[1]])).ok_or(TRUNCATED)?;
        let extended = version >= 3 && flags & 0x4000 != 0;
        let mut name_at = flags_at + if extended { 4 } else { 2 };
        if version == 4 {
            // How many bytes of the previous path to drop, then the bytes to
            // add, up to a NUL.
            let mut byte = *index.get(name_at).ok_or(TRUNCATED)?;
            name_at += 1;
            let mut drop = usize::from(byte & 0x7f);
            while byte & 0x80 != 0 {
                byte = *index.get(name_at).ok_or(TRUNCATED)?;
                name_at += 1;
                drop = drop.checked_add(1).and_then(|n| n.checked_mul(128)).ok_or("a path length in it is out of range")? + usize::from(byte & 0x7f);
            }
            let rest = index.get(name_at..).ok_or(TRUNCATED)?;
            let length = rest.iter().position(|&b| b == 0).ok_or(TRUNCATED)?;
            previous.truncate(previous.len().checked_sub(drop).ok_or("a path length in it is out of range")?);
            previous.extend_from_slice(&rest[..length]);
            paths.push(previous.clone());
            at = name_at + length + 1;
        } else {
            let rest = index.get(name_at..).ok_or(TRUNCATED)?;
            let length = match usize::from(flags & 0x0fff) {
                0x0fff => rest.iter().position(|&b| b == 0).ok_or(TRUNCATED)?,
                length => length,
            };
            paths.push(rest.get(..length).ok_or(TRUNCATED)?.to_vec());
            // One to eight NUL bytes bring the entry to a multiple of eight.
            at += (name_at + length - at + 8) & !7;
        }
    }
    // Extensions: a signature, a size, the data. Then the checksum.
    let end = index.len().saturating_sub(hash_len);
    while at + 8 <= end {
        let size = word(at + 4).ok_or(TRUNCATED)? as usize;
        let data = index.get(at + 8..(at + 8).saturating_add(size)).ok_or(TRUNCATED)?;
        // "link": the entries above only change those of a shared index
        // file, unless the id of that file is all zeros.
        if &index[at..at + 4] == b"link" && data.iter().take(hash_len).any(|&b| b != 0) {
            return Err("it is a split index");
        }
        at += 8 + size;
    }
    paths.sort();
    Ok(paths)
}

#[cfg(unix)]
fn name_bytes(name: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    name.as_bytes().to_vec()
}

#[cfg(not(unix))]
fn name_bytes(name: &OsStr) -> Vec<u8> {
    name.to_string_lossy().into_owned().into_bytes()
}

fn join(shown: &str, name: &str) -> String {
    if shown.is_empty() {
        name.to_string()
    } else if shown.ends_with(['/', '\\']) {
        format!("{shown}{name}")
    } else {
        format!("{shown}/{name}")
    }
}

/// `path` with one more name at its end; returns the length to cut back to.
fn push(path: &mut Vec<u8>, name: &[u8]) -> usize {
    let length = path.len();
    if length > 0 {
        path.push(b'/');
    }
    path.extend_from_slice(name);
    length
}

struct Walker<'a> {
    exclude: Option<&'a Ignore>,
    honor_ignore: bool,
    walk: &'a mut Walk,
}

impl Walker<'_> {
    /// List `dir`. `relative` is its path below the top of its working tree
    /// (for `tree`), `below` its path below the directory that was named
    /// (for `--exclude`). `ignored`: git ignores this directory, so only
    /// what is committed below it counts.
    #[allow(clippy::too_many_arguments)]
    fn descend(&mut self, dir: &Path, shown: &str, mut tree: Option<&mut Tree>, relative: &mut Vec<u8>, below: &mut Vec<u8>, ignored: bool, depth: usize) {
        let here = || if shown.is_empty() { ".".to_string() } else { shown.to_string() };
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) => {
                self.walk.errors.push((here(), error));
                return;
            }
        };
        let mut names: Vec<(Vec<u8>, std::ffi::OsString, bool, u64)> = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    self.walk.errors.push((here(), error));
                    continue;
                }
            };
            let name = entry.file_name();
            if name.to_string_lossy().eq_ignore_ascii_case(".git") {
                continue;
            }
            // The type of the entry itself: a symbolic link is neither.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                names.push((name_bytes(&name), name, true, 0));
            } else if kind.is_file() {
                let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
                names.push((name_bytes(&name), name, false, size));
            }
        }
        names.sort();
        for (bytes, name, is_dir, size) in names {
            let (relative_length, below_length) = (push(relative, &bytes), push(below, &bytes));
            self.entry(dir, shown, tree.as_deref_mut(), relative, below, ignored, depth, &name, is_dir, size);
            relative.truncate(relative_length);
            below.truncate(below_length);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn entry(&mut self, dir: &Path, shown: &str, mut tree: Option<&mut Tree>, relative: &mut Vec<u8>, below: &mut Vec<u8>, ignored: bool, depth: usize, name: &OsStr, is_dir: bool, size: u64) {
        if self.exclude.is_some_and(|patterns| patterns.is_ignored(below, is_dir)) {
            return;
        }
        let ignored = ignored || tree.as_deref().is_some_and(|tree| tree.rules.is_ignored(relative, is_dir));
        let path = dir.join(name);
        let shown = join(shown, &name.to_string_lossy());
        if !is_dir {
            if !ignored || tree.as_deref().is_some_and(|tree| tree.tracks(relative)) {
                self.walk.files.push(Found { path, shown, named: false, size });
            }
            return;
        }
        if ignored && !tree.as_deref().is_some_and(|tree| tree.tracks(relative) || tree.tracks_below(relative)) {
            return;
        }
        if depth >= MAX_DEPTH {
            self.walk.errors.push((shown, io::Error::other(format!("directories nested deeper than {MAX_DEPTH} levels are not entered"))));
            return;
        }
        // A repository inside the tree has rules and an index of its own.
        if self.honor_ignore && fs::symlink_metadata(path.join(".git")).is_ok_and(|meta| meta.is_dir() || meta.is_file()) {
            match tree_at(&path, &shown, &mut self.walk.warnings) {
                Ok((mut nested, mut top)) => self.descend(&path, &shown, Some(&mut nested), &mut top, below, false, depth + 1),
                Err(error) => self.walk.errors.push((shown, error)),
            }
            return;
        }
        if ignored {
            // git reads no .gitignore in a directory it ignores.
            self.descend(&path, &shown, tree, relative, below, true, depth + 1);
            return;
        }
        // This directory's own .gitignore applies below it (a link there is not read, as in git).
        let mut added = false;
        if let Some(tree) = tree.as_deref_mut() {
            let file = path.join(".gitignore");
            if fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_file()) {
                if let Ok(content) = fs::read(&file) {
                    tree.rules.add_gitignore(relative, &content);
                    added = true;
                }
            }
        }
        self.descend(&path, &shown, tree.as_deref_mut(), relative, below, false, depth + 1);
        if added {
            if let Some(tree) = tree {
                tree.rules.remove_dir_list(relative);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version 2 index with these paths, the way git writes one.
    fn index_v2(paths: &[&str]) -> Vec<u8> {
        let mut index = b"DIRC".to_vec();
        index.extend_from_slice(&2u32.to_be_bytes());
        index.extend_from_slice(&(paths.len() as u32).to_be_bytes());
        for path in paths {
            let start = index.len();
            index.extend_from_slice(&[0; 60]);
            index.extend_from_slice(&(path.len().min(0x0fff) as u16).to_be_bytes());
            index.extend_from_slice(path.as_bytes());
            index.push(0);
            while (index.len() - start) % 8 != 0 {
                index.push(0);
            }
        }
        index.extend_from_slice(&[0; 20]);
        index
    }

    #[test]
    fn index_entries_of_every_length() {
        // Every padding length, and a name longer than the 12-bit length field.
        let long = "d/".repeat(2100) + "file";
        let mut paths: Vec<String> = (1..=17).map(|n| "p".repeat(n)).collect();
        paths.push(long);
        paths.sort();
        let names: Vec<&str> = paths.iter().map(String::as_str).collect();
        let read = index_paths(&index_v2(&names), 20).unwrap();
        assert_eq!(read, paths.iter().map(|p| p.as_bytes().to_vec()).collect::<Vec<_>>());
    }

    #[test]
    fn a_broken_index_is_refused_not_guessed() {
        let index = index_v2(&["a.env", "dir/b.json"]);
        assert_eq!(index_paths(b"", 20), Err("it is not an index file"));
        assert_eq!(index_paths(b"DIRC\0\0\0\x05\0\0\0\0", 20), Err("its format version is not 2, 3 or 4"));
        // Cut anywhere inside the entries: an error, never a shorter list.
        for end in 12..index.len() - 20 - 8 {
            assert!(index_paths(&index[..end], 20).is_err(), "{end}");
        }
        // A count that promises more than the file holds.
        let mut more = index.clone();
        more[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(index_paths(&more, 20).is_err());
        // A split index lists only what changed.
        let mut split = index_v2(&["a.env"]);
        split.truncate(split.len() - 20);
        split.extend_from_slice(b"link");
        split.extend_from_slice(&20u32.to_be_bytes());
        split.extend_from_slice(&[7; 20]);
        split.extend_from_slice(&[0; 20]);
        assert_eq!(index_paths(&split, 20), Err("it is a split index"));
        // The same extension with no shared file is a whole index.
        let at = split.len() - 40;
        split[at..at + 20].fill(0);
        assert_eq!(index_paths(&split, 20).unwrap(), [b"a.env".to_vec()]);
    }

    #[test]
    fn tracked_paths_are_found_by_name_and_by_directory() {
        let tree = Tree { rules: Ignore::new(), tracked: index_paths(&index_v2(&["a-b/x", "a.c", "a/deep/x", "ab"]), 20).unwrap() };
        assert!(tree.tracks(b"a.c") && tree.tracks(b"a/deep/x") && !tree.tracks(b"a") && !tree.tracks(b"a/deep"));
        assert!(tree.tracks_below(b"a") && tree.tracks_below(b"a/deep") && tree.tracks_below(b"a-b"));
        assert!(!tree.tracks_below(b"a.c") && !tree.tracks_below(b"ab") && !tree.tracks_below(b"b") && !tree.tracks_below(b""));
    }
}
