//! Errors from building an announcement or a draw.

use alloc::string::String;
use core::fmt;

/// Why an input was refused. [`Error::code`] gives a stable identifier for user interfaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not UTF-8.
    Utf8 { what: &'static str, offset: usize },
    /// Nothing left after cleaning.
    Empty { what: &'static str },
    /// More than [`crate::MAX_ENTRIES`] entries.
    TooMany { what: &'static str, max: usize },
    /// A line longer than allowed (`line` 0 = a single-line field).
    TooLong { what: &'static str, line: usize, bytes: usize },
    /// A control character (`line` 0 = a single-line field).
    Control { what: &'static str, line: usize, ch: char },
    /// A record line that is not in clean form.
    NotClean { what: &'static str, line: usize },
    /// A secret character outside U+0021..U+007E.
    SecretChar { ch: char },
    /// A number outside its range (`pick` count, `groups` count, tier sizes, ...).
    Range { what: &'static str, value: u64, min: u64, max: u64 },
    /// Too many notes or tiers.
    TooManyLines { what: &'static str, max: usize },
    /// The kind needs a slot list and none was given, or the other way round.
    Slots { needed: bool },
    /// The public value format is `none`, but a value was given.
    UnexpectedBeaconValue,
    /// A public value is required (the announcement names one) but none was given.
    MissingBeaconValue,
    /// A public value without a beacon description, or the other way round.
    BeaconDescription { needed: bool },
    /// A `numbers` public value without any digit.
    BeaconNoNumbers,
    /// The roster (or slot list) given to the draw is not the one in the announcement.
    ListMismatch { what: &'static str, expected: [u8; 32], found: [u8; 32], expected_len: u32, found_len: u32 },
    /// The secret given to the draw does not match the commitment.
    CommitmentMismatch,
    /// The announcement or record text does not follow SPEC.md (line number, 1-based, and why).
    Syntax { line: usize, why: String },
}

impl Error {
    /// A stable identifier: `utf8`, `empty`, `too-many`, `too-long`, `control`, `not-clean`,
    /// `secret-char`, `range`, `too-many-lines`, `slots`, `unexpected-beacon-value`,
    /// `missing-beacon-value`, `beacon-description`, `beacon-no-numbers`, `list-mismatch`,
    /// `commitment-mismatch`, `syntax`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Utf8 { .. } => "utf8",
            Error::Empty { .. } => "empty",
            Error::TooMany { .. } => "too-many",
            Error::TooLong { .. } => "too-long",
            Error::Control { .. } => "control",
            Error::NotClean { .. } => "not-clean",
            Error::SecretChar { .. } => "secret-char",
            Error::Range { .. } => "range",
            Error::TooManyLines { .. } => "too-many-lines",
            Error::Slots { .. } => "slots",
            Error::UnexpectedBeaconValue => "unexpected-beacon-value",
            Error::MissingBeaconValue => "missing-beacon-value",
            Error::BeaconDescription { .. } => "beacon-description",
            Error::BeaconNoNumbers => "beacon-no-numbers",
            Error::ListMismatch { .. } => "list-mismatch",
            Error::CommitmentMismatch => "commitment-mismatch",
            Error::Syntax { .. } => "syntax",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Utf8 { what, offset } => write!(f, "{what}: not UTF-8 at byte {offset}"),
            Error::Empty { what } => write!(f, "{what}: empty"),
            Error::TooMany { what, max } => write!(f, "{what}: more than {max} entries"),
            Error::TooLong { what, line: 0, bytes } => write!(f, "{what}: {bytes} bytes (at most 1000)"),
            Error::TooLong { what, line, bytes } => write!(f, "{what}: line {line} has {bytes} bytes (at most 1000)"),
            Error::Control { what, line: 0, ch } => write!(f, "{what}: control character U+{:04X}", *ch as u32),
            Error::Control { what, line, ch } => {
                write!(f, "{what}: line {line} has control character U+{:04X}", *ch as u32)
            }
            Error::NotClean { what, line } => {
                write!(f, "{what}: line {line} is not in clean form (empty, extra spaces or control characters)")
            }
            Error::SecretChar { ch } => {
                write!(f, "secret: U+{:04X} is not allowed (printable ASCII without spaces only)", *ch as u32)
            }
            Error::Range { what, value, min, max } => write!(f, "{what}: {value} is not in {min}..={max}"),
            Error::TooManyLines { what, max } => write!(f, "{what}: more than {max}"),
            Error::Slots { needed: true } => write!(f, "kind assign needs a slot list"),
            Error::Slots { needed: false } => write!(f, "a slot list is only used by kind assign"),
            Error::UnexpectedBeaconValue => write!(f, "the announcement has no public value, but one was given"),
            Error::MissingBeaconValue => write!(f, "the announcement names a public value; give its value"),
            Error::BeaconDescription { needed: true } => write!(f, "say which public value will be used"),
            Error::BeaconDescription { needed: false } => write!(f, "beacon format none takes no description"),
            Error::BeaconNoNumbers => write!(f, "public value: no number in it"),
            Error::ListMismatch { what, expected, found, expected_len, found_len } => write!(
                f,
                "{what}: not the list of the announcement ({found_len} entries, sha256 {}; announced {expected_len}, {})",
                crate::hex(found),
                crate::hex(expected)
            ),
            Error::CommitmentMismatch => write!(f, "secret: its SHA-256 is not the announced commitment"),
            Error::Syntax { line, why } => write!(f, "line {line}: {why}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}
