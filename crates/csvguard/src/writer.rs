//! The writer that matches [`crate::reader`]: RFC 4180 output that reads back as the same
//! table.

use crate::reader::LineBreak;
use alloc::vec::Vec;
use core::fmt;

/// How to write a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteOptions {
    /// The line break after each record: [`LineBreak::CrLf`] (RFC 4180) or [`LineBreak::Lf`].
    pub line_break: LineBreak,
    /// End the last record with a line break too.
    pub final_line_break: bool,
    /// Quote every field, not only those that need it.
    pub quote_all: bool,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions { line_break: LineBreak::CrLf, final_line_break: true, quote_all: false }
    }
}

/// Why a table cannot be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// A record with no fields has no CSV spelling (a blank line is one empty field).
    EmptyRecord {
        /// Its index.
        record: usize,
    },
    /// The line break must be CRLF or LF.
    LineBreak,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteError::EmptyRecord { record } => write!(f, "record {record} has no fields"),
            WriteError::LineBreak => f.write_str("line break must be CRLF or LF"),
        }
    }
}

/// Whether RFC 4180 requires `value` to be quoted.
pub fn needs_quotes(value: &[u8]) -> bool {
    value.iter().any(|&b| matches!(b, b',' | b'"' | b'\r' | b'\n'))
}

/// Append `value` as one field, quoted if `quote`, with every `"` doubled.
pub fn write_field(out: &mut Vec<u8>, value: &[u8], quote: bool) {
    if !quote {
        out.extend_from_slice(value);
        return;
    }
    out.push(b'"');
    for &b in value {
        if b == b'"' {
            out.push(b'"');
        }
        out.push(b);
    }
    out.push(b'"');
}

/// Write `rows` as CSV. A field is quoted when it needs to be (or always, with
/// [`WriteOptions::quote_all`]), and so is a first value starting with U+FEFF; a record
/// that is one empty field is written `""` so it is not a blank line. [`crate::parse`] reads the output back as exactly `rows`.
pub fn write<R, F>(rows: R, opts: WriteOptions) -> Result<Vec<u8>, WriteError>
where
    R: IntoIterator,
    R::Item: IntoIterator<Item = F>,
    F: AsRef<[u8]>,
{
    if !matches!(opts.line_break, LineBreak::CrLf | LineBreak::Lf) {
        return Err(WriteError::LineBreak);
    }
    let mut out = Vec::new();
    let mut first = true;
    for (ri, row) in rows.into_iter().enumerate() {
        if !first {
            out.extend_from_slice(opts.line_break.as_bytes());
        }
        first = false;
        let start = out.len();
        let mut n = 0;
        let mut last_empty = false;
        for (fi, field) in row.into_iter().enumerate() {
            let v = field.as_ref();
            if fi > 0 {
                out.push(b',');
            }
            // A first value that starts with U+FEFF is quoted, or it would read as a BOM.
            let bom = ri == 0 && fi == 0 && v.starts_with(b"\xef\xbb\xbf");
            write_field(&mut out, v, opts.quote_all || needs_quotes(v) || bom);
            n += 1;
            last_empty = v.is_empty();
        }
        if n == 0 {
            return Err(WriteError::EmptyRecord { record: ri });
        }
        if n == 1 && last_empty && out.len() == start {
            out.extend_from_slice(b"\"\"");
        }
    }
    if !first && opts.final_line_break {
        out.extend_from_slice(opts.line_break.as_bytes());
    }
    Ok(out)
}
