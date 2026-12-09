//! Go 1.24 `encoding/csv`: `readLine` and `readRecord` of `reader.go` with the default
//! `Reader` (Comma `,`, no Comment, `FieldsPerRecord = 0`, `LazyQuotes = false`,
//! `TrimLeadingSpace = false`), records read one by one with `Read` until the first error.
//!
//! The quirks that matter: every line's trailing `\r\n` becomes `\n` *before* parsing, so a
//! CRLF inside a quoted field reads as LF; a `\r` just before the end of the input is
//! dropped; a lone `\r` is not a line break; empty lines are skipped; and the first record
//! fixes the number of fields every later record must have.

use super::{Reading, string};
use alloc::string::String;
use alloc::vec::Vec;

struct R<'a> {
    data: &'a [u8],
    pos: usize,
    fields_per_record: usize,
    first: bool,
}

const EOF: bool = true;

impl R<'_> {
    /// One line including its `\n` (normalized from `\r\n`); `EOF` once nothing is left.
    fn read_line(&mut self) -> (Vec<u8>, bool) {
        let rest = &self.data[self.pos..];
        if rest.is_empty() {
            return (Vec::new(), EOF);
        }
        let (mut line, found_nl) = match rest.iter().position(|&b| b == b'\n') {
            Some(i) => (rest[..=i].to_vec(), true),
            None => (rest.to_vec(), false),
        };
        self.pos += line.len();
        if !found_nl && line.last() == Some(&b'\r') {
            line.pop();
        }
        let n = line.len();
        if n >= 2 && line[n - 2] == b'\r' && line[n - 1] == b'\n' {
            line[n - 2] = b'\n';
            line.pop();
        }
        (line, !EOF)
    }

    fn length_nl(b: &[u8]) -> usize {
        usize::from(b.last() == Some(&b'\n'))
    }

    /// `Ok(None)` at the end, `Err(kind)` on an error.
    fn read_record(&mut self) -> Result<Option<Vec<String>>, &'static str> {
        let mut line;
        loop {
            let (l, eof) = self.read_line();
            if eof {
                return Ok(None);
            }
            if l.len() == Self::length_nl(&l) {
                continue; // skip empty lines
            }
            line = l;
            break;
        }
        let mut buf: Vec<u8> = Vec::new();
        let mut ends: Vec<usize> = Vec::new();
        let mut l: &[u8] = &line;
        // Lines read for a multi-line quoted field are owned here.
        let mut owned: Vec<u8>;
        'field: loop {
            if l.is_empty() || l[0] != b'"' {
                let (field, rest) = match l.iter().position(|&b| b == b',') {
                    Some(i) => (&l[..i], Some(&l[i + 1..])),
                    None => (&l[..l.len() - Self::length_nl(l)], None),
                };
                if field.contains(&b'"') {
                    return Err("bare-quote");
                }
                buf.extend_from_slice(field);
                ends.push(buf.len());
                match rest {
                    Some(r) => {
                        l = r;
                        continue 'field;
                    }
                    None => break 'field,
                }
            }
            // Quoted field.
            l = &l[1..];
            loop {
                if let Some(i) = l.iter().position(|&b| b == b'"') {
                    buf.extend_from_slice(&l[..i]);
                    l = &l[i + 1..];
                    match l.first() {
                        Some(b'"') => {
                            buf.push(b'"');
                            l = &l[1..];
                        }
                        Some(b',') => {
                            l = &l[1..];
                            ends.push(buf.len());
                            continue 'field;
                        }
                        _ if Self::length_nl(l) == l.len() => {
                            ends.push(buf.len());
                            break 'field;
                        }
                        _ => return Err("quote"),
                    }
                } else if !l.is_empty() {
                    buf.extend_from_slice(l);
                    let (next, _eof) = self.read_line();
                    owned = next;
                    l = &owned;
                } else {
                    return Err("quote");
                }
            }
        }
        let mut fields = Vec::with_capacity(ends.len());
        let mut prev = 0;
        for &e in &ends {
            fields.push(string(&buf[prev..e]));
            prev = e;
        }
        if self.first {
            self.first = false;
            self.fields_per_record = fields.len();
        } else if fields.len() != self.fields_per_record {
            return Err("field-count");
        }
        Ok(Some(fields))
    }
}

pub(crate) fn read(text: &str) -> Reading {
    let mut r = R { data: text.as_bytes(), pos: 0, fields_per_record: 0, first: true };
    let mut rows = Vec::new();
    loop {
        match r.read_record() {
            Ok(Some(f)) => rows.push(f.into_iter().map(Some).collect()),
            Ok(None) => return Reading { rows, error: None },
            Err(e) => return Reading { rows, error: Some(e.into()) },
        }
    }
}
