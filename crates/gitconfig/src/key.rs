//! Variable names given by the caller: `section[.subsection].name`.
//!
//! Port of git's `git_config_parse_key`. The section and the name are
//! case-insensitive and are lower-cased; the subsection (everything between
//! the first and the last dot) is case-sensitive and kept as is.

use alloc::vec::Vec;

use crate::parse::{is_alpha, is_keychar};

/// A canonical variable name, as git prints it in `git config --list`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    canonical: Vec<u8>,
    /// Length of `section[.subsection]` (the position of the last dot).
    baselen: usize,
}

/// Why a variable name was refused. The numbers are git's exit codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyError {
    /// No dot, or only a leading dot: `key does not contain a section`
    /// (exit code 2).
    NoSection,
    /// Ends with a dot: `key does not contain variable name` (exit code 2).
    NoName,
    /// A byte other than ASCII letters, digits and `-` in the section or the
    /// name, or a name that does not start with a letter: `invalid key`
    /// (exit code 1).
    Invalid,
    /// A line feed in the subsection: `invalid key (newline)` (exit code 1).
    Newline,
}

impl KeyError {
    /// The exit code `git config` uses for this error.
    pub fn exit_code(self) -> i32 {
        match self {
            KeyError::NoSection | KeyError::NoName => 2,
            KeyError::Invalid | KeyError::Newline => 1,
        }
    }
}

impl core::fmt::Display for KeyError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            KeyError::NoSection => "key does not contain a section",
            KeyError::NoName => "key does not contain variable name",
            KeyError::Invalid => "invalid key",
            KeyError::Newline => "invalid key (newline)",
        })
    }
}

impl Key {
    /// Validate and canonicalize a variable name (`git_config_parse_key`).
    ///
    /// ```
    /// let k = gitconfig::Key::parse("Remote.Origin.URL").unwrap();
    /// assert_eq!(k.as_bytes(), b"remote.Origin.url");
    /// assert_eq!(k.section(), b"remote");
    /// assert_eq!(k.subsection(), Some(&b"Origin"[..]));
    /// assert_eq!(k.name(), b"url");
    /// ```
    pub fn parse(key: impl AsRef<[u8]>) -> Result<Key, KeyError> {
        let key = key.as_ref();
        // argv strings cannot hold NUL; refuse instead of truncating.
        if key.contains(&0) {
            return Err(KeyError::Invalid);
        }
        let last_dot = match key.iter().rposition(|&c| c == b'.') {
            None | Some(0) => return Err(KeyError::NoSection),
            Some(i) => i,
        };
        if last_dot + 1 == key.len() {
            return Err(KeyError::NoName);
        }
        let baselen = last_dot;
        let mut out = Vec::with_capacity(key.len());
        let mut dot = false;
        for (i, &c0) in key.iter().enumerate() {
            let mut c = c0;
            if c == b'.' {
                dot = true;
            }
            if !dot || i > baselen {
                if !is_keychar(c) || (i == baselen + 1 && !is_alpha(c)) {
                    return Err(KeyError::Invalid);
                }
                c = c.to_ascii_lowercase();
            } else if c == b'\n' {
                return Err(KeyError::Newline);
            }
            out.push(c);
        }
        Ok(Key {
            canonical: out,
            baselen,
        })
    }

    /// The canonical name.
    pub fn as_bytes(&self) -> &[u8] {
        &self.canonical
    }

    /// `section` or `section.subsection` (without the final dot).
    pub fn base(&self) -> &[u8] {
        &self.canonical[..self.baselen]
    }

    /// The section, lower-cased.
    pub fn section(&self) -> &[u8] {
        split3(&self.canonical).0
    }

    /// The subsection, if any, with its case kept.
    pub fn subsection(&self) -> Option<&[u8]> {
        split3(&self.canonical).1
    }

    /// The variable name, lower-cased.
    pub fn name(&self) -> &[u8] {
        split3(&self.canonical).2
    }

    pub(crate) fn baselen(&self) -> usize {
        self.baselen
    }
}

/// Split a canonical `section[.subsection].name` at the first and the last
/// dot. A name without a dot (possible only for variables before the first
/// section header) has an empty section.
pub(crate) fn split3(k: &[u8]) -> (&[u8], Option<&[u8]>, &[u8]) {
    let first = k.iter().position(|&c| c == b'.');
    let last = k.iter().rposition(|&c| c == b'.');
    match (first, last) {
        (Some(f), Some(l)) if f == l => (&k[..f], None, &k[f + 1..]),
        (Some(f), Some(l)) => (&k[..f], Some(&k[f + 1..l]), &k[l + 1..]),
        _ => (&k[..0], None, k),
    }
}
