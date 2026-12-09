//! Positions and errors.

use alloc::string::String;
use core::fmt;

/// A position in the input.
///
/// `index` is a byte offset into the UTF-8 text. `line` and `column` are
/// 0-based; [`fmt::Display`] prints them 1-based. Columns count Unicode scalar
/// values, so a tab is one column (YAML never lets a tab indent).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mark {
    pub index: usize,
    pub line: usize,
    pub column: usize,
}

impl fmt::Display for Mark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line + 1, self.column + 1)
    }
}

/// What went wrong, as a stable code. The message carries the detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The bytes are not UTF-8 / UTF-16 / UTF-32 text, or contain a character
    /// YAML does not allow (control characters, unpaired surrogates).
    Encoding,
    /// The text is not YAML 1.2 (a syntax error found while scanning or parsing).
    Syntax,
    /// A tab character is used where YAML requires spaces for indentation.
    Tab,
    /// `%YAML` / `%TAG` directive error (duplicate, unsupported major version,
    /// undefined tag handle).
    Directive,
    /// An alias names an anchor that is not defined earlier in the document.
    UnknownAnchor,
    /// A configured limit was hit ([`crate::Limits`]): nesting depth, alias
    /// expansion (the "billion laughs" pattern) or a recursive alias.
    Limit,
    /// The document cannot be represented as JSON (non-scalar key, `.inf`,
    /// recursive alias).
    NotJson,
}

impl ErrorKind {
    /// Short stable name, used by the command-line tool's `--json` output.
    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::Encoding => "encoding",
            ErrorKind::Syntax => "syntax",
            ErrorKind::Tab => "tab",
            ErrorKind::Directive => "directive",
            ErrorKind::UnknownAnchor => "unknown-anchor",
            ErrorKind::Limit => "limit",
            ErrorKind::NotJson => "not-json",
        }
    }
}

/// A parse or conversion error with its position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub mark: Mark,
    pub message: String,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, mark: Mark, message: impl Into<String>) -> Error {
        Error { kind, mark, message: message.into() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.mark, self.message)
    }
}

impl core::error::Error for Error {}

pub type Result<T> = core::result::Result<T, Error>;
