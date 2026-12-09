//! Parse errors with byte offsets and line/column positions.

use core::fmt;

use crate::Feature;

/// Why a document was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The input is not well-formed UTF-8.
    InvalidUtf8,
    /// A control character (other than tab) outside a place that allows it,
    /// or a carriage return that is not part of CRLF.
    ControlCharacter,
    /// A character that cannot start or continue what is being parsed.
    Unexpected,
    /// The document ended inside a construct.
    UnexpectedEof,
    /// Something other than a newline, comment or end of file after a
    /// key/value pair or a table header.
    ExpectedNewline,
    /// A string was not closed on its line.
    UnterminatedString,
    /// An unknown escape, a bad hex digit, or an escape that is not a Unicode
    /// scalar value.
    InvalidEscape,
    /// A malformed integer or float literal.
    InvalidNumber,
    /// An integer outside [-2^63, 2^63-1]. The spec requires an error rather
    /// than a lossy value.
    IntegerOutOfRange,
    /// A malformed date/time literal or an impossible date/time.
    InvalidDatetime,
    /// A key defined twice in the same table.
    DuplicateKey,
    /// A table header for a table that is already defined (by a header, by
    /// dotted keys, or as an inline table), or for a key that holds a value.
    TableRedefined,
    /// A dotted key or header that reaches into a value that is not an
    /// extensible table (a string, an inline table, a static array, or a table
    /// defined elsewhere).
    NotExtensible,
    /// Tables, arrays and dotted-key parts nested deeper than
    /// [`MAX_NESTING`](crate::MAX_NESTING) levels. The spec sets no limit;
    /// this one keeps adversarial input from exhausting the stack.
    TooDeep,
    /// The construct exists only in a later TOML version than the one the
    /// parse was pinned to.
    RequiresVersion(Feature),
    /// A self-check failed (a tomlguard bug; please report the input).
    Internal,
}

/// A parse error: what went wrong and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    /// Byte offset into the input.
    pub offset: usize,
    /// 1-based line.
    pub line: u32,
    /// 1-based column, in Unicode scalar values.
    pub column: u32,
}

impl Error {
    pub(crate) fn at(kind: ErrorKind, src: &[u8], offset: usize) -> Error {
        let offset = offset.min(src.len());
        let (line, column) = line_col(src, offset);
        Error { kind, offset, line, column }
    }
}

/// 1-based line and column (in characters) of a byte offset.
pub fn line_col(src: &[u8], offset: usize) -> (u32, u32) {
    let offset = offset.min(src.len());
    let before = &src[..offset];
    let line = 1 + before.iter().filter(|&&b| b == b'\n').count() as u32;
    let start = before.iter().rposition(|&b| b == b'\n').map_or(0, |p| p + 1);
    // Count characters: every byte that is not a UTF-8 continuation byte.
    let column = 1 + src[start..offset].iter().filter(|&&b| (b & 0xC0) != 0x80).count() as u32;
    (line, column)
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorKind::InvalidUtf8 => f.write_str("input is not valid UTF-8"),
            ErrorKind::ControlCharacter => f.write_str("control character not allowed here"),
            ErrorKind::Unexpected => f.write_str("unexpected character"),
            ErrorKind::UnexpectedEof => f.write_str("unexpected end of document"),
            ErrorKind::ExpectedNewline => f.write_str("expected a newline or comment after this"),
            ErrorKind::UnterminatedString => f.write_str("unterminated string"),
            ErrorKind::InvalidEscape => f.write_str("invalid escape sequence"),
            ErrorKind::InvalidNumber => f.write_str("invalid number"),
            ErrorKind::IntegerOutOfRange => f.write_str("integer does not fit in 64 bits (TOML requires an error)"),
            ErrorKind::InvalidDatetime => f.write_str("invalid date or time"),
            ErrorKind::DuplicateKey => f.write_str("key defined twice"),
            ErrorKind::TableRedefined => f.write_str("table defined twice"),
            ErrorKind::NotExtensible => f.write_str("cannot add keys to this value or table here"),
            ErrorKind::TooDeep => write!(f, "nested deeper than {} levels (tables, arrays and dotted-key parts)", crate::MAX_NESTING),
            ErrorKind::RequiresVersion(feat) => {
                write!(f, "{} requires TOML {}", feat.describe(), feat.since())
            }
            ErrorKind::Internal => f.write_str("internal self-check failed (tomlguard bug)"),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.kind)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}
