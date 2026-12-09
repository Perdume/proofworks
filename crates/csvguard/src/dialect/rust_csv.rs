//! The Rust `csv` crate 1.3 on csv-core 0.1: the NFA of `csv_core::Reader`
//! (`transition_nfa` / `transition_final_nfa`) with the default builder (delimiter `,`,
//! quote `"`, double quotes, no escape, terminator `CRLF` meaning "`\r` or `\n`", no comment),
//! a leading UTF-8 BOM stripped, and `flexible(false)`: every record must have as many fields
//! as the first (`UnequalLengths`). Empty lines are skipped (a run of `\r`/`\n` at the start
//! of a record is discarded), and a quote in the middle of a field is ordinary data.

use super::{Reading, string};
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq)]
enum St {
    StartRecord,
    StartField,
    InField,
    InQuotedField,
    InDoubleEscapedQuote,
}

pub(crate) fn read(text: &str) -> Reading {
    let mut b = text.as_bytes();
    if b.starts_with(b"\xEF\xBB\xBF") {
        b = &b[3..];
    }
    let mut rows = Vec::new();
    let mut first_len: Option<usize> = None;
    let mut record: Vec<Vec<u8>> = Vec::new();
    let mut field: Vec<u8> = Vec::new();
    let mut st = St::StartRecord;
    let is_term = |c: u8| c == b'\r' || c == b'\n';

    // Returns false on an UnequalLengths error.
    let mut emit = |record: &mut Vec<Vec<u8>>, rows: &mut Vec<_>| -> bool {
        let n = record.len();
        match first_len {
            None => first_len = Some(n),
            Some(e) if e != n => return false,
            _ => {}
        }
        rows.push(record.drain(..).map(|f| Some(string(&f))).collect());
        true
    };

    for &c in b {
        if st == St::StartRecord {
            if is_term(c) {
                continue;
            }
            st = St::StartField;
        }
        match st {
            St::StartField => {
                if c == b'"' {
                    st = St::InQuotedField;
                } else if c == b',' {
                    record.push(core::mem::take(&mut field));
                } else if is_term(c) {
                    record.push(core::mem::take(&mut field));
                    if !emit(&mut record, &mut rows) {
                        return Reading { rows, error: Some("unequal-lengths".into()) };
                    }
                    st = St::StartRecord;
                } else {
                    field.push(c);
                    st = St::InField;
                }
            }
            St::InField => {
                if c == b',' {
                    record.push(core::mem::take(&mut field));
                    st = St::StartField;
                } else if is_term(c) {
                    record.push(core::mem::take(&mut field));
                    if !emit(&mut record, &mut rows) {
                        return Reading { rows, error: Some("unequal-lengths".into()) };
                    }
                    st = St::StartRecord;
                } else {
                    field.push(c);
                }
            }
            St::InQuotedField => {
                if c == b'"' {
                    st = St::InDoubleEscapedQuote;
                } else {
                    field.push(c);
                }
            }
            St::InDoubleEscapedQuote => {
                if c == b'"' {
                    field.push(c);
                    st = St::InQuotedField;
                } else if c == b',' {
                    record.push(core::mem::take(&mut field));
                    st = St::StartField;
                } else if is_term(c) {
                    record.push(core::mem::take(&mut field));
                    if !emit(&mut record, &mut rows) {
                        return Reading { rows, error: Some("unequal-lengths".into()) };
                    }
                    st = St::StartRecord;
                } else {
                    field.push(c);
                    st = St::InField;
                }
            }
            St::StartRecord => unreachable!(),
        }
    }
    if st != St::StartRecord {
        record.push(field);
        if !emit(&mut record, &mut rows) {
            return Reading { rows, error: Some("unequal-lengths".into()) };
        }
    }
    Reading { rows, error: None }
}
