//! Ordered pattern lists: a `.gitignore` file, or an array of globs.

use crate::dialect::{self, ListRule};
use crate::{Dialect, Options, PatternError};
use alloc::string::String;
use alloc::vec::Vec;

/// A list of patterns read the way the dialect reads a file or an array
/// of them (see [`ListRule`]).
#[derive(Clone, Debug)]
pub struct PatternList {
    dialect: Dialect,
    patterns: Vec<String>,
}

/// The verdict for one path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    /// Selected: ignored (gitignore), included by the filter (GitHub
    /// Actions; for `paths-ignore`, ignored), owned (CODEOWNERS) or matched
    /// (the others).
    pub selected: bool,
    /// The pattern that decided (index into the list), if any. For
    /// gitignore and GitHub Actions it may be a `!` pattern, and for
    /// CODEOWNERS a line without owners, which leave the path selected =
    /// false.
    pub by: Option<usize>,
    /// gitignore: the verdict comes from this ancestor directory (byte
    /// length of the directory within the path), which git never looks
    /// inside.
    pub via_parent: Option<usize>,
}

impl PatternList {
    pub fn new<S: AsRef<str>>(dialect: Dialect, patterns: &[S]) -> PatternList {
        PatternList { dialect, patterns: patterns.iter().map(|p| String::from(p.as_ref())).collect() }
    }

    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    pub fn patterns(&self) -> &[String] {
        &self.patterns
    }

    /// The verdict for `path`.
    pub fn decide(&self, path: &str, options: &Options) -> Result<Decision, PatternError> {
        match dialect::row(self.dialect).list {
            ListRule::LastMatchWins => match self.dialect {
                Dialect::Gitignore => dialect::gitignore::decide(&self.patterns, path, options),
                Dialect::Dockerignore => dialect::dockerignore::decide(&self.patterns, path, options),
                Dialect::GithubActions => dialect::gha::decide(&self.patterns, path, options),
                Dialect::Codeowners => dialect::codeowners::decide(&self.patterns, path, options),
                d => Err(PatternError::Unsupported(alloc::format!("no list reader for {}", d.id()))),
            },
            ListRule::AnyMatches => {
                for (k, p) in self.patterns.iter().enumerate() {
                    if crate::matches(self.dialect, p, path, options)? {
                        return Ok(Decision { selected: true, by: Some(k), via_parent: None });
                    }
                }
                Ok(Decision { selected: false, by: None, via_parent: None })
            }
        }
    }
}
