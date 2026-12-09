//! compose-go `tree.Path`: a dotted path of mapping keys (`*` matches any key, `[]` any
//! list item). Kept as the same string Go builds, quirks included: a `.` inside a key is
//! stored as `👻` (except in the first part, which `NewPath` joins unescaped), and
//! [`Path::display`] turns it back into a dot.

use alloc::string::String;
use alloc::vec::Vec;

const GHOST: &str = "\u{1F47B}";

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Path(pub String);

impl Path {
    pub fn root() -> Path {
        Path(String::new())
    }

    /// `tree.NewPath(items...)`: joined with dots, nothing escaped.
    pub fn new(items: &[&str]) -> Path {
        let mut s = String::new();
        for (i, it) in items.iter().enumerate() {
            if i > 0 {
                s.push('.');
            }
            s.push_str(it);
        }
        Path(s)
    }

    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// `Path.Next(part)`.
    pub fn next(&self, part: &str) -> Path {
        if self.0.is_empty() {
            return Path(String::from(part));
        }
        let mut s = String::with_capacity(self.0.len() + part.len() + 1);
        s.push_str(&self.0);
        s.push('.');
        if part.contains('.') {
            s.push_str(&part.replace('.', GHOST));
        } else {
            s.push_str(part);
        }
        Path(s)
    }

    pub fn parts(&self) -> Vec<&str> {
        self.0.split('.').collect()
    }

    /// `Path.Matches(pattern)`: same number of parts, each equal or `*`.
    pub fn matches(&self, pattern: &str) -> bool {
        let mut a = self.0.split('.');
        let mut b = pattern.split('.');
        loop {
            match (a.next(), b.next()) {
                (None, None) => return true,
                (Some(x), Some(y)) => {
                    if y != "*" && x != y {
                        return false;
                    }
                }
                _ => return false,
            }
        }
    }

    /// Like [`Path::matches`] for a pattern given as parts.
    pub fn matches_any(&self, patterns: &[&str]) -> bool {
        patterns.iter().any(|p| self.matches(p))
    }

    /// `Path.Last()`.
    pub fn last(&self) -> &str {
        self.0.rsplit('.').next().unwrap_or("")
    }

    /// `Path.String()`: the escaped dots shown as dots.
    pub fn display(&self) -> String {
        self.0.replace(GHOST, ".")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `tree.Matcher.MayContain`: `path` is a strict ancestor of a path that matches `pattern`.
pub fn may_contain(pattern: &str, path: &Path) -> bool {
    let pat: Vec<&str> = pattern.split('.').collect();
    let parts = path.parts();
    pat.len() > parts.len() && parts.iter().zip(&pat).all(|(x, y)| *y == "*" || x == y)
}
