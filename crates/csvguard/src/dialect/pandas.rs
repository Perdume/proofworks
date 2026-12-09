//! pandas 3.0 `read_csv(path, header=None, dtype=str, keep_default_na=False,
//! na_filter=False)`: the C tokenizer of `pandas/_libs/src/parser/tokenizer.c`
//! (`tokenize_bytes`, `end_line`, `parser_handle_eof`) with the defaults `read_csv` passes
//! (delimiter `,`, line terminator `\n` with `\r` as a carriage return, quote `"`,
//! doublequote, no escape, no comment, `skip_blank_lines=True`), driven the way
//! `TextReader` drives it: one row first (`_tokenize_rows(1)`, which fixes the table width),
//! then `buffer_lines - 1`, then `buffer_lines` rows per call, over data chunks of 262,144
//! characters.
//!
//! The quirks that matter: a leading BOM is dropped; a value is cut at its first NUL; blank lines and lines of only spaces
//! and tabs are skipped; a row with more fields than the first is an error and a row with
//! fewer is padded with empty strings; a line that starts with blanks after a line ended
//! by a lone `\r` sends the tokenizer back to the start of the call, which loops until
//! until its buffers overflow ("Buffer overflow caught") or, when padding short rows keeps
//! growing them, until the call's row limit: the five bytes `,\n\r a` read as 262,145 rows.
//! The buffer sizes are therefore modelled too (`make_stream_space`, `push_char`,
//! `end_field`, `end_line`, `parser_consume_rows`).
//!
//! Inputs of more than 262,144 characters or more rows than one call reads are modelled
//! as described, but the oracle corpus only checks smaller ones.

use super::{Reading, string};
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum St {
    StartRecord,
    StartField,
    InField,
    InQuotedField,
    QuoteInQuotedField,
    EatCrnl,
    EatCrnlNop,
    WhitespaceLine,
}

#[derive(Debug)]
enum Fail {
    Fields,
    EofInString,
    Overflow,
}

struct T<'a> {
    data: &'a [u8],
    /// Byte offsets where the data chunks end (the last is `data.len()`).
    chunk_ends: Vec<usize>,
    chunk: usize,
    pos: usize,
    state: St,
    lines: Vec<Vec<Vec<u8>>>,
    /// Lines handed to Python so far (`parser_consume_rows`); `end_line` compares with the
    /// previous line only while it is still buffered.
    consumed: usize,
    line: Vec<Vec<u8>>,
    field: Vec<u8>,
    file_lines: u64,
    finished: bool,
    // The tokenizer's buffers: their sizes decide when a runaway loop stops.
    stream_len: usize,
    stream_cap: usize,
    words_len: usize,
    words_cap: usize,
    lines_cap: usize,
    /// Stream offset after the last word of every completed, unconsumed line.
    line_marks: Vec<usize>,
}

const MAX_WORDS_CAP: usize = 3; // STREAM_INIT_SIZE / 10; only parser_trim_buffers raises it

/// A token as Python sees it: the tokenizer's words are C strings, so a value ends at its
/// first NUL.
fn c_string(f: &[u8]) -> String {
    string(&f[..f.iter().position(|&b| b == 0).unwrap_or(f.len())])
}

/// Where a 262,144-character data chunk ends.
fn chunk_ends(text: &str) -> Vec<usize> {
    const CHUNK: usize = 256 * 1024;
    let mut ends = Vec::new();
    let mut n = 0;
    for (i, _) in text.char_indices() {
        if n == CHUNK {
            ends.push(i);
            n = 0;
        }
        n += 1;
    }
    ends.push(text.len());
    ends
}

impl T<'_> {
    /// `make_stream_space(nbytes)`: grow the stream, word and line buffers.
    fn make_space(&mut self, n: usize) {
        let grow = |len: usize, cap: &mut usize, space: usize| {
            while len + space >= *cap {
                *cap = if *cap == 0 { 2 } else { *cap << 1 };
            }
        };
        grow(self.stream_len, &mut self.stream_cap, 2 * n);
        let length =
            if self.words_len + n < MAX_WORDS_CAP { MAX_WORDS_CAP - n - 1 } else { self.words_len };
        grow(length, &mut self.words_cap, n);
        let buffered = self.lines.len() - self.consumed;
        grow(buffered + 1, &mut self.lines_cap, n);
    }

    /// `PUSH_CHAR`.
    fn push(&mut self, c: u8) -> Result<(), Fail> {
        if self.stream_len >= self.stream_cap {
            return Err(Fail::Overflow);
        }
        self.stream_len += 1;
        self.field.push(c);
        Ok(())
    }

    /// `end_field`: its NUL is silently dropped when the stream is full.
    fn end_field(&mut self) -> Result<(), Fail> {
        if self.words_len >= self.words_cap {
            return Err(Fail::Overflow);
        }
        if self.stream_len < self.stream_cap {
            self.stream_len += 1;
        }
        self.words_len += 1;
        self.line.push(core::mem::take(&mut self.field));
        Ok(())
    }

    fn end_line(&mut self) -> Result<(), Fail> {
        let fields = self.line.len();
        let buffered = self.lines.len() - self.consumed;
        if buffered > 0 {
            let ex = self.lines.last().map_or(0, |l| l.len());
            if fields > ex {
                return Err(Fail::Fields);
            }
            if fields < ex {
                self.make_space(ex - fields);
                while self.line.len() < ex {
                    // end_field's own overflow is ignored here (as in end_line).
                    let _ = self.end_field();
                }
            }
        }
        self.file_lines += 1;
        self.lines.push(core::mem::take(&mut self.line));
        self.line_marks.push(self.stream_len);
        if self.lines.len() - self.consumed >= self.lines_cap {
            return Err(Fail::Overflow);
        }
        Ok(())
    }

    /// `parser_consume_rows` for every buffered line.
    fn consume(&mut self) {
        let n = self.lines.len() - self.consumed;
        if n == 0 {
            return;
        }
        let words: usize = self.lines[self.consumed..].iter().map(|l| l.len()).sum();
        let chars = self.line_marks.last().copied().unwrap_or(0).min(self.stream_len);
        self.stream_len -= chars;
        self.words_len -= words;
        self.consumed = self.lines.len();
        self.line_marks.clear();
    }

    /// `tokenize_bytes` over the current data chunk. Returns at the end of the chunk or
    /// when `limit` lines have been completed since `start_lines`.
    fn tokenize_bytes(&mut self, limit: usize, start_lines: usize) -> Result<(), Fail> {
        let end = self.chunk_ends[self.chunk];
        self.make_space(end - self.pos);
        if self.file_lines == 0 && self.data[self.pos..end].starts_with(b"\xEF\xBB\xBF") {
            self.pos += 3;
        }
        let datapos = self.pos;
        let mut i = self.pos;
        let at_limit = |t: &T| t.lines.len() == start_lines + limit;
        while i < end {
            let c = self.data[i];
            let mut next = i + 1;
            match self.state {
                St::WhitespaceLine => {
                    if c == b'\n' {
                        self.file_lines += 1;
                        self.state = St::StartRecord;
                    } else if c == b'\r' {
                        self.file_lines += 1;
                        self.state = St::EatCrnlNop;
                    } else if c == b' ' || c == b'\t' {
                    } else {
                        // Back to the first byte after the last '\n' at or after `datapos`.
                        let target = match self.data[datapos..=i].iter().rposition(|&b| b == b'\n') {
                            Some(j) => datapos + j + 1,
                            None => datapos,
                        };
                        next = target;
                        self.state = St::StartField;
                    }
                }
                St::StartRecord => {
                    if c == b'\n' {
                        self.file_lines += 1; // skip_blank_lines
                    } else if c == b'\r' {
                        self.file_lines += 1;
                        self.state = St::EatCrnlNop;
                    } else if c == b' ' || c == b'\t' {
                        self.state = St::WhitespaceLine;
                    } else {
                        self.state = St::StartField;
                        continue; // fall through to START_FIELD with the same character
                    }
                }
                St::StartField => {
                    if c == b'\n' {
                        self.end_field()?;
                        self.end_line()?;
                        self.state = St::StartRecord;
                        if at_limit(self) {
                            self.pos = next;
                            return Ok(());
                        }
                    } else if c == b'\r' {
                        self.end_field()?;
                        self.state = St::EatCrnl;
                    } else if c == b'"' {
                        self.state = St::InQuotedField;
                    } else if c == b',' {
                        self.end_field()?;
                    } else {
                        self.push(c)?;
                        self.state = St::InField;
                    }
                }
                St::InField => {
                    if c == b'\n' {
                        self.end_field()?;
                        self.end_line()?;
                        self.state = St::StartRecord;
                        if at_limit(self) {
                            self.pos = next;
                            return Ok(());
                        }
                    } else if c == b'\r' {
                        self.end_field()?;
                        self.state = St::EatCrnl;
                    } else if c == b',' {
                        self.end_field()?;
                        self.state = St::StartField;
                    } else {
                        self.push(c)?;
                    }
                }
                St::InQuotedField => {
                    if c == b'"' {
                        self.state = St::QuoteInQuotedField;
                    } else {
                        self.push(c)?;
                    }
                }
                St::QuoteInQuotedField => {
                    if c == b'"' {
                        self.push(c)?;
                        self.state = St::InQuotedField;
                    } else if c == b',' {
                        self.end_field()?;
                        self.state = St::StartField;
                    } else if c == b'\n' {
                        self.end_field()?;
                        self.end_line()?;
                        self.state = St::StartRecord;
                        if at_limit(self) {
                            self.pos = next;
                            return Ok(());
                        }
                    } else if c == b'\r' {
                        self.end_field()?;
                        self.state = St::EatCrnl;
                    } else {
                        self.push(c)?;
                        self.state = St::InField;
                    }
                }
                St::EatCrnl => {
                    if c == b'\n' {
                        self.end_line()?;
                        self.state = St::StartRecord;
                        if at_limit(self) {
                            self.pos = next;
                            return Ok(());
                        }
                    } else if c == b',' {
                        self.end_line()?;
                        self.end_field()?;
                        self.state = St::StartField;
                        if at_limit(self) {
                            self.pos = next;
                            return Ok(());
                        }
                    } else {
                        self.end_line()?;
                        self.state = St::StartRecord;
                        next = i; // read this character again
                        if at_limit(self) {
                            self.pos = next;
                            return Ok(());
                        }
                    }
                }
                St::EatCrnlNop => {
                    self.state = St::StartRecord;
                    if c != b'\n' && c != b',' {
                        next = i;
                    }
                }
            }
            i = next;
        }
        self.pos = end;
        Ok(())
    }

    /// `parser_handle_eof`.
    fn handle_eof(&mut self) -> Result<(), Fail> {
        match self.state {
            St::StartRecord | St::WhitespaceLine | St::EatCrnlNop => return Ok(()),
            St::InQuotedField => return Err(Fail::EofInString),
            St::InField | St::StartField | St::QuoteInQuotedField => self.end_field()?,
            St::EatCrnl => {}
        }
        self.end_line()
    }

    /// `_tokenize_helper(nrows)`.
    fn tokenize_rows(&mut self, nrows: usize) -> Result<(), Fail> {
        if self.finished {
            return Ok(());
        }
        let start_lines = self.lines.len();
        loop {
            if self.lines.len() - start_lines >= nrows {
                return Ok(());
            }
            if self.pos == self.chunk_ends[self.chunk] {
                if self.chunk + 1 == self.chunk_ends.len() {
                    self.finished = true;
                    return self.handle_eof();
                }
                self.chunk += 1;
            }
            self.tokenize_bytes(nrows, start_lines)?;
        }
    }
}

pub(crate) fn read(text: &str) -> Reading {
    let mut t = T {
        data: text.as_bytes(),
        chunk_ends: chunk_ends(text),
        chunk: 0,
        pos: 0,
        state: St::StartRecord,
        lines: Vec::new(),
        consumed: 0,
        line: Vec::new(),
        field: Vec::new(),
        file_lines: 0,
        finished: false,
        stream_len: 0,
        stream_cap: 32,
        words_len: 0,
        words_cap: MAX_WORDS_CAP,
        lines_cap: MAX_WORDS_CAP,
        line_marks: Vec::new(),
    };
    let fail = |f: Fail| {
        let e = match f {
            Fail::Fields => "fields",
            Fail::EofInString => "eof-in-string",
            Fail::Overflow => "overflow",
        };
        Reading { rows: Vec::new(), error: Some(e.into()) }
    };
    // _get_header: one row fixes the table width.
    if let Err(f) = t.tokenize_rows(1) {
        return fail(f);
    }
    let width = match t.lines.first() {
        Some(l) => l.len(),
        None => return Reading { rows: Vec::new(), error: Some("empty".into()) },
    };
    let heuristic = (1usize << 20) / width;
    let mut buffer_lines = 1usize;
    while buffer_lines * 2 < heuristic {
        buffer_lines *= 2;
    }
    // read_low_memory: _read_rows(buffer_lines) until no rows are left.
    loop {
        let buffered = t.lines.len() - t.consumed;
        if buffered < buffer_lines {
            if let Err(f) = t.tokenize_rows(buffer_lines - buffered) {
                return fail(f);
            }
        }
        if t.lines.len() == t.consumed {
            break;
        }
        t.consume();
    }
    // _convert_column_data: `width` columns; a missing field reads as "", an extra one is
    // dropped (end_line only compares lines that are buffered together).
    let rows = t
        .lines
        .into_iter()
        .map(|l| (0..width).map(|i| Some(l.get(i).map_or_else(String::new, |f| c_string(f)))).collect())
        .collect();
    Reading { rows, error: None }
}
