//! CPython 3.13 `Modules/_csv.c`, `csv.reader` with the default `excel` dialect
//! (delimiter `,`, quotechar `"`, doublequote, no escapechar, `strict=False`,
//! `skipinitialspace=False`, `QUOTE_MINIMAL`), fed by a text file opened with
//! `newline=''`: lines end after `\r\n`, `\n` or a lone `\r`, and keep their line break.
//!
//! The state machine below is `parse_process_char` restricted to those settings; `EOL` is
//! the end-of-line marker `Reader_iternext` feeds after every line. The one error it can
//! raise is the field size limit: a field of more than 131,072 characters ("field larger
//! than field limit (131072)"). ("new-line character seen in unquoted field" needs a line
//! that continues after a `\r`, which `newline=''` never produces.)

use super::Reading;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq)]
enum St {
    StartRecord,
    StartField,
    InField,
    InQuotedField,
    QuoteInQuotedField,
    EatCrnl,
}

/// The lines a `newline=''` text file yields: each ends after `\r\n`, `\n` or `\r`.
pub(crate) fn universal_lines(text: &str) -> impl Iterator<Item = &str> {
    let b = text.as_bytes();
    let mut start = 0;
    core::iter::from_fn(move || {
        if start >= b.len() {
            return None;
        }
        let mut i = start;
        while i < b.len() {
            match b[i] {
                b'\n' => {
                    i += 1;
                    break;
                }
                b'\r' => {
                    i += 1;
                    if i < b.len() && b[i] == b'\n' {
                        i += 1;
                    }
                    break;
                }
                _ => i += 1,
            }
        }
        let line = &text[start..i];
        start = i;
        Some(line)
    })
}

/// `csv.field_size_limit()`'s default.
const FIELD_LIMIT: usize = 131_072;

struct P {
    st: St,
    fields: Vec<Option<String>>,
    field: String,
    /// Characters in `field`.
    field_len: usize,
    too_big: bool,
}

impl P {
    fn save(&mut self) {
        self.fields.push(Some(core::mem::take(&mut self.field)));
        self.field_len = 0;
    }

    /// `parse_add_char`.
    fn add(&mut self, c: char) {
        if self.field_len >= FIELD_LIMIT {
            self.too_big = true;
            return;
        }
        self.field.push(c);
        self.field_len += 1;
    }

    /// `c == None` is `EOL`.
    fn process(&mut self, c: Option<char>) {
        let nl = matches!(c, Some('\n' | '\r'));
        loop {
            match self.st {
                St::StartRecord => {
                    if c.is_none() {
                        return; // empty line: the record is []
                    }
                    if nl {
                        self.st = St::EatCrnl;
                        return;
                    }
                    self.st = St::StartField;
                    continue;
                }
                St::StartField => {
                    match c {
                        None | Some('\n' | '\r') => {
                            self.save();
                            self.st = if c.is_none() { St::StartRecord } else { St::EatCrnl };
                        }
                        Some('"') => self.st = St::InQuotedField,
                        Some(',') => self.save(),
                        Some(ch) => {
                            self.add(ch);
                            self.st = St::InField;
                        }
                    }
                    return;
                }
                St::InField => {
                    match c {
                        None | Some('\n' | '\r') => {
                            self.save();
                            self.st = if c.is_none() { St::StartRecord } else { St::EatCrnl };
                        }
                        Some(',') => {
                            self.save();
                            self.st = St::StartField;
                        }
                        Some(ch) => self.add(ch),
                    }
                    return;
                }
                St::InQuotedField => {
                    match c {
                        None => {}
                        Some('"') => self.st = St::QuoteInQuotedField,
                        Some(ch) => self.add(ch),
                    }
                    return;
                }
                St::QuoteInQuotedField => {
                    match c {
                        Some('"') => {
                            self.add('"');
                            self.st = St::InQuotedField;
                        }
                        Some(',') => {
                            self.save();
                            self.st = St::StartField;
                        }
                        None | Some('\n' | '\r') => {
                            self.save();
                            self.st = if c.is_none() { St::StartRecord } else { St::EatCrnl };
                        }
                        Some(ch) => {
                            // strict=False: keep the character, continue unquoted.
                            self.add(ch);
                            self.st = St::InField;
                        }
                    }
                    return;
                }
                St::EatCrnl => {
                    // Under newline='' only '\n' (of "\r\n") or EOL can follow.
                    if c.is_none() {
                        self.st = St::StartRecord;
                    }
                    return;
                }
            }
        }
    }
}

pub(crate) fn read(text: &str) -> Reading {
    let mut rows = Vec::new();
    let mut lines = universal_lines(text);
    let mut p = P { st: St::StartRecord, fields: Vec::new(), field: String::new(), field_len: 0, too_big: false };
    let too_big = |rows| Reading { rows, error: Some("field larger than field limit (131072)".into()) };
    'records: loop {
        p.st = St::StartRecord;
        p.fields.clear();
        p.field.clear();
        p.field_len = 0;
        loop {
            match lines.next() {
                None => {
                    if !p.field.is_empty() || p.st == St::InQuotedField {
                        p.save();
                        rows.push(core::mem::take(&mut p.fields));
                    }
                    break 'records;
                }
                Some(line) => {
                    for c in line.chars() {
                        p.process(Some(c));
                        if p.too_big {
                            return too_big(rows);
                        }
                    }
                    p.process(None);
                    if p.st == St::StartRecord {
                        break;
                    }
                }
            }
        }
        rows.push(core::mem::take(&mut p.fields));
    }
    Reading { rows, error: None }
}
