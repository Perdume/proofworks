//! Node.js `csv-parse` 6.1, `parse(text)` from `csv-parse/sync` with no options: the
//! `parse` loop of `lib/api/index.js` with its defaults (no BOM handling, delimiter `,`,
//! quote and escape `"`, record delimiter discovered automatically, no trimming, no
//! relaxing, empty lines not skipped, column count fixed by the first record).
//!
//! A quote followed by a NUL byte closes a quoted field (the check is `!nextChr`, and 0 is
//! falsy); the NUL is then part of the field.
//!
//! The record delimiter is the first `\r\n`, `\n` or `\r` (tried in that order) seen
//! outside quotes, or right after a closing quote; after that the other line breaks are
//! ordinary characters. The synchronous API throws on the first error, so a failed read
//! returns no rows.

use super::{Reading, string};
use alloc::string::String;
use alloc::vec::Vec;

struct S<'a> {
    buf: &'a [u8],
    rd: Option<&'static [u8]>,
}

impl S<'_> {
    /// `__autoDiscoverRecordDelimiter`: sets the delimiter if one starts at `pos`.
    fn discover(&mut self, pos: usize) -> usize {
        for rd in [&b"\r\n"[..], b"\n", b"\r"] {
            if self.buf.get(pos..pos + rd.len()) == Some(rd) {
                self.rd = Some(rd);
                return rd.len();
            }
        }
        0
    }

    /// `__isRecordDelimiter` once a delimiter is known.
    fn is_rd(&self, pos: usize) -> usize {
        match self.rd {
            Some(rd) if self.buf.get(pos..pos + rd.len()) == Some(rd) => rd.len(),
            _ => 0,
        }
    }
}

pub(crate) fn read(text: &str) -> Reading {
    let buf = text.as_bytes();
    let mut s = S { buf, rd: None };
    let mut rows: Vec<Vec<Option<String>>> = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field: Vec<u8> = Vec::new();
    let mut quoting = false;
    let mut was_quoting = false;
    let mut escaping = false;
    let mut expected: Option<usize> = None;
    let fail = |code: &str| Reading { rows: Vec::new(), error: Some(code.into()) };

    let mut pos = 0;
    while pos < buf.len() {
        if !quoting && s.rd.is_none() {
            s.discover(pos);
        }
        let chr = buf[pos];
        if escaping {
            escaping = false;
        } else {
            if quoting && chr == b'"' && pos + 1 < buf.len() && buf[pos + 1] == b'"' {
                escaping = true;
                pos += 1;
                continue;
            }
            if chr == b'"' {
                if quoting {
                    let next = buf.get(pos + 1).copied();
                    let is_delim = next == Some(b',');
                    let is_rd = if s.rd.is_none() { s.discover(pos + 1) != 0 } else { s.is_rd(pos + 1) != 0 };
                    // `!nextChr`: a NUL byte is falsy in JavaScript, so it closes the quote
                    // as the end of the input would.
                    if next.is_none() || next == Some(0) || is_delim || is_rd {
                        quoting = false;
                        was_quoting = true;
                        pos += 1;
                        continue;
                    }
                    return fail("CSV_INVALID_CLOSING_QUOTE");
                } else if !field.is_empty() {
                    return fail("INVALID_OPENING_QUOTE");
                } else {
                    quoting = true;
                    pos += 1;
                    continue;
                }
            }
            if !quoting {
                let rdl = s.is_rd(pos);
                if rdl != 0 {
                    record.push(string(&field));
                    field.clear();
                    was_quoting = false;
                    let n = record.len();
                    match expected {
                        None => expected = Some(n),
                        Some(e) if e != n => return fail("CSV_RECORD_INCONSISTENT_FIELDS_LENGTH"),
                        _ => {}
                    }
                    rows.push(record.drain(..).map(Some).collect());
                    pos += rdl;
                    continue;
                }
                if chr == b',' {
                    record.push(string(&field));
                    field.clear();
                    was_quoting = false;
                    pos += 1;
                    continue;
                }
            }
        }
        field.push(chr);
        pos += 1;
    }
    if quoting {
        return fail("CSV_QUOTE_NOT_CLOSED");
    }
    if was_quoting || !record.is_empty() || !field.is_empty() {
        record.push(string(&field));
        let n = record.len();
        if let Some(e) = expected {
            if e != n {
                return fail("CSV_RECORD_INCONSISTENT_FIELDS_LENGTH");
            }
        }
        rows.push(record.into_iter().map(Some).collect());
    }
    Reading { rows, error: None }
}
