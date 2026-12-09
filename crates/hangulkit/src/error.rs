//! The one error type. Its message is es-hangul's, word for word, where es-hangul throws.

use alloc::string::String;
use core::fmt;

/// What went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// `combineCharacter` got something that is not an initial, medial or final.
    InvalidJamo,
    /// `binaryAssembleCharacters`: the source is not one syllable or jamo.
    InvalidSource,
    /// `binaryAssembleCharacters`: the next character is not one jamo.
    InvalidNext,
    /// `assemble` of nothing (JavaScript's "Reduce of empty array with no initial value").
    EmptyInput,
    /// A number outside the range a function reads (`days` 1..=30, `susa` 1..=100,
    /// `amountToHangul` 80 digits).
    OutOfRange,
    /// Not a number (`NaN`), or not a positive integer where one is needed (`seosusa`).
    InvalidNumber,
    /// A number whose JavaScript spelling uses an exponent (`1e+21`, `1e-7`). es-hangul reads
    /// those digit by digit and returns text with `undefined` in it; hangulkit refuses instead.
    Unsupported,
    /// A josa pair that is not one of es-hangul's fourteen.
    UnknownJosa,
}

/// An error with es-hangul's message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Error {
    kind: ErrorKind,
    message: String,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Error { kind, message: message.into() }
    }

    /// What went wrong.
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// The message es-hangul's `Error` carries for the same input.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}
