//! Write a table so that all eight readers read it back unchanged.
//!
//! [`format`] is a writer for the portable profile: it quotes only where it must, writes LF
//! (or CRLF) line breaks, and then runs [`check`] on its own output. It returns bytes only
//! when the check passes, so the output is read as the given table by every modelled
//! reader; a value no portable document can hold (a carriage return, a field over Python's
//! limit, ...) is an error that names the rule and the cell.
//!
//! The output is canonical: formatting the table that [`crate::parse`] reads from it gives
//! the same bytes again.

use crate::portable::{FIELD_LIMIT, Profile, Rule, Violation, check, chunk_at_bom, chunk_in_blanks};
use crate::writer::{needs_quotes, write_field};
use alloc::vec::Vec;
use core::fmt;

/// How to format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FormatOptions {
    /// Meet the strict profile: quote empty values (Ruby reads an empty unquoted field as
    /// nil) and end the last record without a line break (papaparse adds a row after it).
    pub strict: bool,
    /// End records with CRLF instead of LF.
    pub crlf: bool,
    /// Pad short rows with empty values to the width of the widest row instead of failing.
    pub pad: bool,
}

/// Why a table cannot be written portably.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// The table has no rows (pandas fails on an empty document).
    Empty,
    /// A row has no fields.
    EmptyRow {
        /// 0-based row.
        row: usize,
    },
    /// Rows of different widths (and [`FormatOptions::pad`] is off).
    Ragged {
        /// 0-based row.
        row: usize,
        /// Its width.
        got: usize,
        /// The first row's width.
        want: usize,
    },
    /// A value that no portable document can hold.
    Value {
        /// The rule the value would break.
        rule: Rule,
        /// 0-based row.
        row: usize,
        /// 0-based field.
        field: usize,
    },
    /// The output still leaves the profile (for example papaparse would guess another
    /// delimiter however the values are quoted, or a one-column table under the strict
    /// profile).
    Violations(Vec<Violation>),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatError::Empty => f.write_str("the table has no rows (E01 empty document)"),
            FormatError::EmptyRow { row } => write!(f, "row {} has no fields", row + 1),
            FormatError::Ragged { row, got, want } => {
                write!(f, "row {} has {got} fields, the first row {want} (F01; --pad fills short rows)", row + 1)
            }
            FormatError::Value { rule, row, field } => {
                write!(
                    f,
                    "row {} field {}: no portable CSV can hold this value ({} {})",
                    row + 1,
                    field + 1,
                    rule.code(),
                    rule.summary()
                )
            }
            FormatError::Violations(v) => match v.first() {
                Some(v) => {
                    write!(f, "the output would still break {} {} at line {}", v.rule.code(), v.rule.summary(), v.line)
                }
                None => f.write_str("the output would leave the profile"),
            },
        }
    }
}

/// How hard to quote.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Quoting {
    /// Only where needed.
    Minimal,
    /// Also every value holding a character papaparse may take for a delimiter.
    Delimiters,
    /// Every value that can be quoted.
    All,
}

/// Write `rows` as a CSV document that every modelled reader reads as `rows`.
pub fn format<R, F>(rows: R, opts: FormatOptions) -> Result<Vec<u8>, FormatError>
where
    R: IntoIterator,
    R::Item: IntoIterator<Item = F>,
    F: AsRef<[u8]>,
{
    let table: Vec<Vec<F>> = rows.into_iter().map(|r| r.into_iter().collect()).collect();
    if table.is_empty() {
        return Err(FormatError::Empty);
    }
    let width = table.iter().map(Vec::len).max().unwrap_or(0);
    for (i, row) in table.iter().enumerate() {
        if row.is_empty() {
            return Err(FormatError::EmptyRow { row: i });
        }
        if row.len() != table[0].len() && !opts.pad {
            return Err(FormatError::Ragged { row: i, got: row.len(), want: table[0].len() });
        }
    }
    for (i, row) in table.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            if let Some(rule) = unportable(v.as_ref()) {
                return Err(FormatError::Value { rule, row: i, field: j });
            }
            if must_quote(v.as_ref(), i, j, width, opts) && !can_quote(v.as_ref()) {
                return Err(FormatError::Value { rule: Rule::X01, row: i, field: j });
            }
        }
    }
    let profile = Profile { strict: opts.strict };
    let mut last = Vec::new();
    for quoting in [Quoting::Minimal, Quoting::Delimiters, Quoting::All] {
        let out = write(&table, width, opts, quoting);
        let found = check(&out, profile);
        if found.is_empty() {
            return Ok(out);
        }
        // Quoting more helps against papaparse's delimiter guess, and moves the text after it
        // away from where a data chunk of pandas starts.
        if found.iter().any(|v| !matches!(v.rule, Rule::P01 | Rule::S02)) {
            return Err(FormatError::Violations(found));
        }
        last = found;
    }
    Err(FormatError::Violations(last))
}

/// The rule a value breaks wherever it is written, if any.
fn unportable(v: &[u8]) -> Option<Rule> {
    let Ok(s) = core::str::from_utf8(v) else { return Some(Rule::U01) };
    if v.contains(&b'\r') {
        Some(Rule::C01)
    } else if v.len() > FIELD_LIMIT && s.chars().count() > FIELD_LIMIT {
        Some(Rule::S01)
    } else {
        None
    }
}

/// The value cannot be written unquoted here.
fn must_quote(v: &[u8], row: usize, field: usize, width: usize, opts: FormatOptions) -> bool {
    needs_quotes(v)
        || (width == 1 && v.iter().all(|&b| b == b' ' || b == b'\t'))
        || (opts.strict && v.is_empty())
        || (row == 0 && field == 0 && v.starts_with("\u{feff}".as_bytes()))
}

/// pandas would lose blanks or a U+FEFF of the value, written unquoted at byte `at`.
fn cut_by_pandas(v: &[u8], row: usize, field: usize, at: usize) -> bool {
    (field == 0 && chunk_in_blanks(v, at).is_some()) || (row == 0 && chunk_at_bom(v, at).is_some())
}

/// Quoting the value does not hand PHP's backslash escape a quote.
fn can_quote(v: &[u8]) -> bool {
    !v.ends_with(b"\\") && !v.windows(2).any(|w| w == b"\\\"")
}

fn write<F: AsRef<[u8]>>(table: &[Vec<F>], width: usize, opts: FormatOptions, quoting: Quoting) -> Vec<u8> {
    let mut out = Vec::new();
    let empty: &[u8] = b"";
    for (i, row) in table.iter().enumerate() {
        for j in 0..width {
            if j > 0 {
                out.push(b',');
            }
            let v = row.get(j).map_or(empty, |v| v.as_ref());
            let quote = must_quote(v, i, j, width, opts)
                || (can_quote(v)
                    && (cut_by_pandas(v, i, j, out.len())
                        || match quoting {
                            Quoting::Minimal => false,
                            Quoting::Delimiters => v.iter().any(|b| b"\t|;\x1e\x1f".contains(b)),
                            Quoting::All => true,
                        }));
            write_field(&mut out, v, quote);
        }
        if !(opts.strict && i + 1 == table.len()) {
            out.extend_from_slice(if opts.crlf { b"\r\n" } else { b"\n" });
        }
    }
    out
}
