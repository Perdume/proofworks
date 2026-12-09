//! The full exclude stack of a repository: per-directory `.gitignore`
//! files, `.git/info/exclude`, `core.excludesFile`, and extra lists given
//! by the caller, with git's priorities and its rule that nothing inside an
//! excluded directory is looked at (`prep_exclude`, `last_matching_pattern`).

use crate::pattern::{Dialect, Mode, Pattern, PatternList};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// A pattern that matched, and the list it came from.
#[derive(Clone, Copy, Debug)]
pub struct Match<'a> {
    pub list: &'a PatternList,
    pub index: usize,
}

impl<'a> Match<'a> {
    pub fn pattern(&self) -> &'a Pattern {
        &self.list.patterns()[self.index]
    }
    /// `source:line:pattern`, the first three fields of `git check-ignore -v`.
    pub fn source(&self) -> &'a str {
        &self.list.source
    }
    pub fn line(&self) -> u32 {
        self.pattern().line
    }
}

/// What git decides for one path.
#[derive(Clone, Copy, Debug)]
pub struct Decision<'a> {
    /// The pattern `git check-ignore -v` reports, if any. It may be negative
    /// (`!...`), in which case the path is not ignored.
    pub matched: Option<Match<'a>>,
    /// When the verdict comes from an excluded ancestor directory, the
    /// length of that directory's path within the queried path.
    pub excluded_dir: Option<usize>,
}

impl Decision<'_> {
    pub fn is_ignored(&self) -> bool {
        matches!(self.matched, Some(m) if !m.pattern().negative())
    }
}

/// Every pattern that matched one path during an [`Ignore::explain`] walk.
#[derive(Clone, Debug)]
pub struct Level<'a> {
    /// Length of the checked prefix of the path (a directory, or the whole path).
    pub len: usize,
    pub is_dir: bool,
    /// All matching patterns, in git's priority order: the first one decides.
    pub matches: Vec<Match<'a>>,
}

/// The reasoning behind a [`Decision`].
#[derive(Clone, Debug)]
pub struct Explanation<'a> {
    pub decision: Decision<'a>,
    /// Each prefix git checked, from the top, with everything that matched it.
    pub levels: Vec<Level<'a>>,
    /// When an ancestor directory is excluded: patterns that would match the
    /// path itself but that git never applies, because it does not look
    /// inside an excluded directory. Includes lists inside that directory,
    /// which git never reads.
    pub unreachable: Vec<Match<'a>>,
}

/// All ignore rules of one working tree.
///
/// Paths are relative to the top of the tree, use `/` as separator and
/// have no leading or trailing slash, no empty, `.` or `..` component.
#[derive(Clone, Debug, Default)]
pub struct Ignore {
    mode: Mode,
    extra: Vec<PatternList>,
    dirs: BTreeMap<Vec<u8>, PatternList>,
    /// `dir_hash` of every key of `dirs` below the top, sorted: most
    /// directories have no list, and this answers that without a map lookup.
    dir_hashes: Vec<u64>,
    info_exclude: Option<PatternList>,
    excludes_file: Option<PatternList>,
}

impl Ignore {
    pub fn new() -> Self {
        Self::default()
    }

    /// git's `core.ignoreCase`: ASCII-only case folding.
    pub fn set_ignore_case(&mut self, on: bool) -> &mut Self {
        self.mode.ignore_case = on;
        self
    }

    pub fn ignore_case(&self) -> bool {
        self.mode.ignore_case
    }

    /// Follow the rules of an older git release (see [`Dialect`]).
    pub fn set_dialect(&mut self, d: Dialect) -> &mut Self {
        self.mode.dialect = d;
        self
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Contents of `<dir>/.gitignore`; `dir` is "" for the top.
    pub fn add_gitignore(&mut self, dir: &[u8], contents: &[u8]) -> &mut Self {
        let dir = trim_slashes(dir);
        let source = if dir.is_empty() {
            alloc::string::String::from(".gitignore")
        } else {
            let mut s = alloc::string::String::from_utf8_lossy(dir).into_owned();
            s.push_str("/.gitignore");
            s
        };
        self.insert_dir(dir, PatternList::parse(&source, dir, contents));
        self
    }

    /// Like [`add_gitignore`](Self::add_gitignore) with a custom source name
    /// (for per-directory files not called `.gitignore`, e.g. `.ignore`).
    pub fn add_dir_list(&mut self, dir: &[u8], source: &str, contents: &[u8]) -> &mut Self {
        let dir = trim_slashes(dir);
        self.insert_dir(dir, PatternList::parse(source, dir, contents));
        self
    }

    fn insert_dir(&mut self, dir: &[u8], list: PatternList) {
        if self.dirs.insert(dir.to_vec(), list).is_none() && !dir.is_empty() {
            let h = dir_hash(dir);
            let k = self.dir_hashes.partition_point(|&x| x < h);
            self.dir_hashes.insert(k, h);
        }
    }

    /// Contents of `$GIT_DIR/info/exclude`.
    pub fn set_info_exclude(&mut self, contents: &[u8]) -> &mut Self {
        self.info_exclude = Some(PatternList::parse(".git/info/exclude", b"", contents));
        self
    }

    /// Contents of the file named by `core.excludesFile`; `source` is the
    /// name to report (git reports the configured path).
    pub fn set_excludes_file(&mut self, source: &str, contents: &[u8]) -> &mut Self {
        self.excludes_file = Some(PatternList::parse(source, b"", contents));
        self
    }

    /// Patterns that take priority over every file, like
    /// `git ls-files --exclude=<pattern>`. Later calls win over earlier ones.
    pub fn add_extra(&mut self, source: &str, contents: &[u8]) -> &mut Self {
        self.extra.push(PatternList::parse(source, b"", contents));
        self
    }

    /// Forget the per-directory list of `dir` (walkers pop it on the way up).
    pub fn remove_dir_list(&mut self, dir: &[u8]) -> Option<PatternList> {
        let dir = trim_slashes(dir);
        let old = self.dirs.remove(dir);
        if old.is_some() && !dir.is_empty() {
            if let Ok(k) = self.dir_hashes.binary_search(&dir_hash(dir)) {
                self.dir_hashes.remove(k);
            }
        }
        old
    }

    /// The per-directory list for `dir`, if any.
    pub fn dir_list(&self, dir: &[u8]) -> Option<&PatternList> {
        self.dirs.get(trim_slashes(dir))
    }

    /// Every list, in no particular order.
    pub fn lists(&self) -> impl Iterator<Item = &PatternList> {
        self.extra
            .iter()
            .chain(self.dirs.values())
            .chain(self.info_exclude.iter())
            .chain(self.excludes_file.iter())
    }

    /// Is `path` ignored? Same answer as `git check-ignore` / `git status`
    /// for an untracked path.
    pub fn is_ignored(&self, path: &[u8], is_dir: bool) -> bool {
        self.decide(path, is_dir).is_ignored()
    }

    /// The verdict and the pattern behind it, as `git check-ignore -v -n`.
    pub fn decide(&self, path: &[u8], is_dir: bool) -> Decision<'_> {
        let mut active = Active::new();
        if let Some(l) = self.dirs.get(&b""[..]) {
            active.push(l);
        }
        let nested = !self.dir_hashes.is_empty();
        let mut h = DIR_HASH_INIT;
        let mut bn = 0;
        for k in 0..path.len() {
            if path[k] != b'/' {
                h = dir_hash_step(h, path[k]);
                continue;
            }
            let anc = &path[..k];
            if let Some(m) = self.first_match(anc, bn, true, active.as_slice()) {
                if !m.pattern().negative() {
                    return Decision {
                        matched: Some(m),
                        excluded_dir: Some(k),
                    };
                }
            }
            if nested && self.dir_hashes.binary_search(&h).is_ok() {
                if let Some(l) = self.dirs.get(anc) {
                    active.push(l);
                }
            }
            h = dir_hash_step(h, b'/');
            bn = k + 1;
        }
        Decision {
            matched: self.first_match(path, bn, is_dir, active.as_slice()),
            excluded_dir: None,
        }
    }

    /// [`decide`](Self::decide) plus every pattern that matched along the way.
    pub fn explain(&self, path: &[u8], is_dir: bool) -> Explanation<'_> {
        let mut active: Vec<&PatternList> = Vec::new();
        if let Some(l) = self.dirs.get(&b""[..]) {
            active.push(l);
        }
        let mut levels = Vec::new();
        let mut bn = 0;
        let mut decision = None;
        let mut excluded_at = None;
        for k in 0..path.len() {
            if path[k] != b'/' {
                continue;
            }
            let anc = &path[..k];
            let all = self.all_matches(anc, bn, true, &active);
            let first = all.first().copied();
            levels.push(Level {
                len: k,
                is_dir: true,
                matches: all,
            });
            if let Some(m) = first {
                if !m.pattern().negative() {
                    decision = Some(Decision {
                        matched: Some(m),
                        excluded_dir: Some(k),
                    });
                    excluded_at = Some(k);
                    break;
                }
            }
            if let Some(l) = self.dirs.get(anc) {
                active.push(l);
            }
            bn = k + 1;
        }
        let mut unreachable = Vec::new();
        let decision = match decision {
            Some(d) => {
                // What would have matched the path itself, had git looked.
                let k = excluded_at.unwrap_or(0);
                let mut more: Vec<&PatternList> = active.clone();
                for (j, &c) in path.iter().enumerate() {
                    if c == b'/' && j >= k {
                        if let Some(l) = self.dirs.get(&path[..j]) {
                            more.push(l);
                        }
                    }
                }
                let base = path.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
                unreachable = self.all_matches(path, base, is_dir, &more);
                d
            }
            None => {
                let all = self.all_matches(path, bn, is_dir, &active);
                let first = all.first().copied();
                levels.push(Level {
                    len: path.len(),
                    is_dir,
                    matches: all,
                });
                Decision {
                    matched: first,
                    excluded_dir: None,
                }
            }
        };
        Explanation {
            decision,
            levels,
            unreachable,
        }
    }

    fn ordered<'s>(
        &'s self,
        active: &[&'s PatternList],
    ) -> impl Iterator<Item = &'s PatternList> + 's {
        let active: Vec<&'s PatternList> = active.to_vec();
        self.extra
            .iter()
            .rev()
            .chain(active.into_iter().rev())
            .chain(self.info_exclude.iter())
            .chain(self.excludes_file.iter())
    }

    /// `last_matching_pattern_from_lists`.
    #[inline]
    fn first_match<'s>(
        &'s self,
        path: &[u8],
        bn: usize,
        is_dir: bool,
        active: &[&'s PatternList],
    ) -> Option<Match<'s>> {
        let ic = self.mode;
        for l in self.extra.iter().rev() {
            if let Some(i) = l.last_match(path, bn, is_dir, ic) {
                return Some(Match { list: l, index: i });
            }
        }
        for &l in active.iter().rev() {
            if let Some(i) = l.last_match(path, bn, is_dir, ic) {
                return Some(Match { list: l, index: i });
            }
        }
        for l in self.info_exclude.iter().chain(self.excludes_file.iter()) {
            if let Some(i) = l.last_match(path, bn, is_dir, ic) {
                return Some(Match { list: l, index: i });
            }
        }
        None
    }

    fn all_matches<'s>(
        &'s self,
        path: &[u8],
        bn: usize,
        is_dir: bool,
        active: &[&'s PatternList],
    ) -> Vec<Match<'s>> {
        let mut v = Vec::new();
        for l in self.ordered(active) {
            for i in (0..l.patterns().len()).rev() {
                if l.patterns()[i].matches(path, bn, is_dir, &l.base, self.mode) {
                    v.push(Match { list: l, index: i });
                }
            }
        }
        v
    }
}

const DIR_HASH_INIT: u64 = 0xcbf2_9ce4_8422_2325;

#[inline]
fn dir_hash_step(h: u64, c: u8) -> u64 {
    (h ^ u64::from(c)).wrapping_mul(0x0100_0000_01b3)
}

/// FNV-1a of a directory path, byte for byte.
fn dir_hash(dir: &[u8]) -> u64 {
    dir.iter().fold(DIR_HASH_INIT, |h, &c| dir_hash_step(h, c))
}

/// The lists that apply at one depth, top first; on the stack up to 16 deep.
struct Active<'a> {
    inline: [&'a PatternList; 16],
    len: usize,
    spill: Vec<&'a PatternList>,
}

static EMPTY: PatternList = PatternList::empty();

impl<'a> Active<'a> {
    #[inline]
    fn new() -> Self {
        Active {
            inline: [&EMPTY; 16],
            len: 0,
            spill: Vec::new(),
        }
    }
    #[inline]
    fn push(&mut self, l: &'a PatternList) {
        if self.len < self.inline.len() {
            self.inline[self.len] = l;
            self.len += 1;
        } else {
            if self.spill.is_empty() {
                self.spill.extend_from_slice(&self.inline);
            }
            self.spill.push(l);
        }
    }
    #[inline]
    fn as_slice(&self) -> &[&'a PatternList] {
        if self.spill.is_empty() {
            &self.inline[..self.len]
        } else {
            &self.spill
        }
    }
}

fn trim_slashes(mut s: &[u8]) -> &[u8] {
    while let [b'/', rest @ ..] = s {
        s = rest;
    }
    while let [rest @ .., b'/'] = s {
        s = rest;
    }
    s
}
