//! Does this glob match this path? The answer each tool gives.
//!
//! The same pattern means different things to different tools: `**/*.js`
//! matches `a.js` for minimatch and picomatch but `*` skips dot files in
//! one and not in another, gitignore anchors a pattern that contains a
//! slash, bash has no `!` negation, picomatch passes regex groups through.
//! `globdiff` answers per tool, with the tool's own rules: the npm
//! libraries are ported from their JavaScript sources (and the regular
//! expressions they build run on a JavaScript-compatible engine,
//! [`jsre`]), bash, git and EditorConfig come from the workspace's
//! conformance-tested ports (`ignorespec`, `ecfg`), Python's `fnmatch`,
//! `pathlib` and `glob`, Go's `path` / `path/filepath` and BuildKit's
//! `.dockerignore` handling are ported from CPython, the Go standard library
//! and moby/patternmatcher + fsutil. Each dialect is checked against the
//! real program on a recorded corpus (`tests/corpus.rs`); the GitHub Actions
//! filters and CODEOWNERS against github.com itself (`tests/github.rs`).
//!
//! ```
//! use globdiff::{compare, matches, Dialect, Options};
//! let o = Options::default();
//! assert_eq!(matches(Dialect::Picomatch4, "**/*.js", "a.js", &o), Ok(true));
//! assert_eq!(matches(Dialect::Gitignore, "/*.js", "src/a.js", &o), Ok(false));
//! // bash: `**/*.js` also matches a file in the starting directory
//! assert_eq!(matches(Dialect::Bash, "**/*.js", "a.js", &o), Ok(true));
//! // minimatch 9/10 throw on this pattern (an invalid escape in a `u` RegExp)
//! assert!(matches(Dialect::Minimatch10, "[[:alpha:]]#", "a#", &o).is_err());
//! assert_eq!(matches(Dialect::Minimatch11, "[[:alpha:]]#", "a#", &o), Ok(true));
//! // Python's fnmatch and Go's path.Match have no `**`: `**/` needs a `/`
//! assert_eq!(matches(Dialect::Fnmatch, "**/*.js", "a.js", &o), Ok(false));
//! assert_eq!(matches(Dialect::GoPath, "**/*.js", "a.js", &o), Ok(false));
//! // PurePath.match matches from the right; full_match takes the whole path
//! assert_eq!(matches(Dialect::Pathlib313, "*.py", "src/a.py", &o), Ok(true));
//! assert_eq!(matches(Dialect::FullMatch, "*.py", "src/a.py", &o), Ok(false));
//! // .dockerignore: a file inside an excluded directory is left out
//! assert_eq!(matches(Dialect::Dockerignore, "build", "build/a.o", &o), Ok(true));
//! // GitHub Actions `paths:`: `**/` may match nothing before the name
//! assert_eq!(matches(Dialect::GithubActions, "**/README.md", "xREADME.md", &o), Ok(true));
//! let paths = ["sub-project/**".to_string(), "!sub-project/docs/**".to_string()];
//! assert_eq!(globdiff::dialect::gha::triggers(&paths, false, &["sub-project/docs/a.md"]), Ok(false));
//! let all = compare("*.JS", "a.js", &Options { nocase: true, ..o });
//! assert!(all.iter().all(|(d, r)| *r == Ok(true) || !globdiff::dialect::row(*d).options.contains(&"nocase")));
//! ```
//!
//! `no_std` + `alloc`, no dependencies outside this workspace,
//! `forbid(unsafe_code)`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod dialect;
mod js;
pub mod jsre;
mod list;

pub use dialect::{ListRule, TABLE};
pub use list::{Decision, PatternList};

use alloc::string::String;
use alloc::vec::Vec;

/// A tool's reading of glob patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dialect {
    /// minimatch 9.0.9 (bundled with npm 10).
    Minimatch9,
    /// minimatch 10.2.6 (latest 10.x).
    Minimatch10,
    /// minimatch 11.0.12.
    Minimatch11,
    /// picomatch 4.0.7.
    Picomatch4,
    /// picomatch 4.0.3 (bundled with npm 10).
    Picomatch403,
    /// picomatch 2.3.2 (micromatch 4; fast-glob 3 with [`Options::posix`]).
    Picomatch2,
    /// bash 5.3 pathname expansion with `globstar` and `extglob` on
    /// (extglob operators are reported as [`PatternError::Unsupported`]).
    Bash,
    /// One `.gitignore` line (git 2.56).
    Gitignore,
    /// An EditorConfig section name.
    EditorConfig,
    /// Python `fnmatch.fnmatchcase` (CPython 3.11 to 3.15).
    Fnmatch,
    /// Python `PurePosixPath.match`, CPython 3.11 and earlier.
    Pathlib311,
    /// Python `PurePosixPath.match`, CPython 3.12.
    Pathlib312,
    /// Python `PurePosixPath.match`, CPython 3.13 to 3.15.
    Pathlib313,
    /// Python `PurePosixPath.full_match` (CPython 3.13 to 3.15).
    FullMatch,
    /// Python `glob.glob(recursive=True)` (CPython 3.11 to 3.15).
    PyGlob,
    /// Go `path.Match`.
    GoPath,
    /// Go `path/filepath.Match` (Unix).
    GoFilepath,
    /// One `.dockerignore` line as BuildKit reads it (moby/patternmatcher
    /// 0.6.1, tonistiigi/fsutil).
    Dockerignore,
    /// A GitHub Actions `paths`/`branches`/`tags` filter pattern (recorded
    /// on github.com, 2026-12).
    GithubActions,
    /// A CODEOWNERS pattern (GitHub's reading).
    Codeowners,
}

impl Dialect {
    /// Every dialect, in display order.
    pub fn all() -> impl Iterator<Item = Dialect> {
        TABLE.iter().map(|r| r.dialect)
    }

    /// The identifier the CLI and JSON output use (`picomatch4`, ...).
    pub fn id(self) -> &'static str {
        dialect::row(self).id
    }

    /// Library and version, or tool.
    pub fn name(self) -> &'static str {
        dialect::row(self).name
    }

    /// The dialect with this [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<Dialect> {
        TABLE.iter().find(|r| r.id == id).map(|r| r.dialect)
    }
}

/// Options that change matching. Each dialect reads the ones its tool has
/// (see [`dialect::Row::options`]) and ignores the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// minimatch/picomatch `dot`, bash `dotglob`: wildcards match names
    /// that start with `.`.
    pub dot: bool,
    /// minimatch/picomatch `nocase`, bash `nocaseglob`, git
    /// `core.ignoreCase`.
    pub nocase: bool,
    /// minimatch `matchBase`, picomatch `matchBase`/`basename`: a pattern
    /// without `/` is matched against the last path segment.
    pub match_base: bool,
    /// picomatch `posix: true` (fast-glob and tinyglobby pass it): `[!a]`
    /// means "not a". With picomatch's default it is the JavaScript class
    /// `[!a]`, "`!` or `a`" (FINDINGS.md). Only the picomatch dialects read
    /// it.
    pub posix: bool,
    /// The path is a directory (gitignore `dir/` patterns, bash `*/`). A
    /// path given with a trailing `/` is a directory too.
    pub is_dir: bool,
}

/// Why there is no yes/no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatternError {
    /// The tool itself rejects the pattern or the path (the library throws,
    /// git cannot represent the path); the message says how.
    Rejected(String),
    /// globdiff does not model this case (named in the message), so it
    /// does not guess.
    Unsupported(String),
}

impl core::fmt::Display for PatternError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            PatternError::Rejected(m) => write!(f, "rejected: {m}"),
            PatternError::Unsupported(m) => write!(f, "unsupported: {m}"),
        }
    }
}

/// Does `pattern` match `path` for this dialect?
pub fn matches(dialect: Dialect, pattern: &str, path: &str, options: &Options) -> Result<bool, PatternError> {
    (dialect::row(dialect).matches)(pattern, path, options)
}

/// [`matches`] for every dialect, in display order.
pub fn compare(pattern: &str, path: &str, options: &Options) -> Vec<(Dialect, Result<bool, PatternError>)> {
    TABLE.iter().map(|r| (r.dialect, (r.matches)(pattern, path, options))).collect()
}
