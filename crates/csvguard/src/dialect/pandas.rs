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
//! The loop is not walked byte by byte. The tokenizer's way from the place it went back
//! to, to the place it goes back from, is recorded once (a lap: the bytes pushed, the
//! fields and lines ended, the places where a call that has its rows returns) and then
//! replayed from the record, which leaves the same buffers, rows and errors. What reading
//! bytes again costs is counted against an allowance ([`RUNAWAY`]); a read that uses it up
//! ends with the error kind `runaway`, which is the model's limit and not something pandas
//! reports.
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
    Runaway,
}

/// What the tokenizer does to its buffers, in the order it does it. A lap of a loop is a
/// list of these.
#[derive(Clone, Copy, Debug)]
enum Ev {
    /// `PUSH_CHAR`.
    Push(u8),
    /// `end_field`.
    EndField,
    /// `end_line`.
    EndLine,
    /// So many lines of nothing (blank, or spaces and tabs) went by: the line counter moves.
    Blank(u64),
    /// A place where a call that has its rows returns: where it goes on from, and in which
    /// state.
    Limit(usize, St),
}

/// The tokenizer went back to `target` and has been walking forward since.
struct Lap {
    target: usize,
    events: Vec<Ev>,
}

/// What reading bytes again may cost before the model stops with `runaway`: 128 MiB,
/// counting [`ROW`] for a row, [`FIELD`] for a field and one for a byte of a value or a
/// step of the tokenizer over a byte it has been past. That is about the memory the rows
/// take, so the model's time and memory are bounded by the size of its input plus this.
/// Every document of the oracle corpus stays within it, so the limit changes no result
/// that was checked against pandas. pandas itself has no such limit.
const RUNAWAY: usize = 128 << 20;
/// A row in the allowance: its place in the table and the block that holds its fields.
const ROW: usize = 64;
/// A field in the allowance: a string's three words.
const FIELD: usize = 24;

struct T<'a> {
    data: &'a [u8],
    /// Byte offsets where the data chunks end (the last is `data.len()`).
    chunk_ends: Vec<usize>,
    chunk: usize,
    pos: usize,
    state: St,
    /// The lines, each field as Python sees it (see `c_string`).
    lines: Vec<Vec<Option<String>>>,
    /// Lines handed to Python so far (`parser_consume_rows`); `end_line` compares with the
    /// previous line only while it is still buffered.
    consumed: usize,
    line: Vec<Option<String>>,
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
    /// The furthest byte a step has started at: a step before it reads a byte again.
    far: usize,
    /// The step under way reads a byte again (what it produces is counted).
    again: bool,
    /// What is left of the allowance for reading bytes again.
    allowance: usize,
    /// The lap being recorded, once the tokenizer has gone back in this call.
    lap: Option<Lap>,
    /// Replay a lap from its record (always, outside the test that walks it instead).
    replay: bool,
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
        let length = if self.words_len + n < MAX_WORDS_CAP { MAX_WORDS_CAP - n - 1 } else { self.words_len };
        grow(length, &mut self.words_cap, n);
        let buffered = self.lines.len() - self.consumed;
        grow(buffered + 1, &mut self.lines_cap, n);
    }

    /// Add to the lap being recorded, if one is.
    fn note(&mut self, ev: Ev) {
        if let Some(lap) = &mut self.lap {
            match (lap.events.last_mut(), ev) {
                (Some(Ev::Blank(n)), Ev::Blank(m)) => *n += m,
                _ => lap.events.push(ev),
            }
        }
    }

    /// Take `n` from the allowance when the step under way reads a byte again.
    fn spend(&mut self, n: usize) -> Result<(), Fail> {
        if self.again {
            if self.allowance < n {
                return Err(Fail::Runaway);
            }
            self.allowance -= n;
        }
        Ok(())
    }

    /// `PUSH_CHAR`.
    fn push(&mut self, c: u8) -> Result<(), Fail> {
        self.note(Ev::Push(c));
        self.spend(1)?;
        if self.stream_len >= self.stream_cap {
            return Err(Fail::Overflow);
        }
        self.stream_len += 1;
        self.field.push(c);
        Ok(())
    }

    /// `end_field`: its NUL is silently dropped when the stream is full.
    fn end_field(&mut self) -> Result<(), Fail> {
        self.note(Ev::EndField);
        self.spend(FIELD)?;
        self.pad()
    }

    /// `end_field` as `end_line` calls it for a short row, and the body of the one above.
    fn pad(&mut self) -> Result<(), Fail> {
        if self.words_len >= self.words_cap {
            return Err(Fail::Overflow);
        }
        if self.stream_len < self.stream_cap {
            self.stream_len += 1;
        }
        self.words_len += 1;
        self.line.push(Some(c_string(&self.field)));
        self.field.clear();
        Ok(())
    }

    /// A line of nothing: the line counter moves and nothing else.
    fn blank(&mut self) {
        self.note(Ev::Blank(1));
        self.file_lines += 1;
    }

    /// Whether the call has its rows, at a place where it returns if it has: it goes on
    /// from `next` then.
    fn at_limit(&mut self, next: usize, limit: usize, start_lines: usize) -> bool {
        self.note(Ev::Limit(next, self.state));
        if self.lines.len() == start_lines + limit {
            self.pos = next;
            return true;
        }
        false
    }

    fn end_line(&mut self) -> Result<(), Fail> {
        self.note(Ev::EndLine);
        let fields = self.line.len();
        let buffered = self.lines.len() - self.consumed;
        let ex = if buffered > 0 { self.lines.last().map_or(0, |l| l.len()) } else { fields };
        // The row, and the fields a short one is filled up with.
        self.spend(ROW + FIELD * ex.saturating_sub(fields))?;
        if buffered > 0 {
            if fields > ex {
                return Err(Fail::Fields);
            }
            if fields < ex {
                self.make_space(ex - fields);
                while self.line.len() < ex {
                    // end_field's own overflow is ignored here (as in end_line).
                    let _ = self.pad();
                }
            }
        }
        self.file_lines += 1;
        // The row in a block of exactly its size: a loop makes hundreds of thousands of
        // them, and a vector that grew to hold them is twice the size on average.
        let row: Vec<Option<String>> = self.line.drain(..).collect();
        self.lines.push(row);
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
        self.lap = None;
        while i < end {
            // A step at a byte the tokenizer has been past reads that byte again.
            self.again = i < self.far;
            self.far = self.far.max(i);
            self.spend(1)?;
            let c = self.data[i];
            let mut next = i + 1;
            match self.state {
                St::WhitespaceLine => {
                    if c == b'\n' {
                        self.blank();
                        self.state = St::StartRecord;
                    } else if c == b'\r' {
                        self.blank();
                        self.state = St::EatCrnlNop;
                    } else if c == b' ' || c == b'\t' {
                    } else {
                        // Back to the first byte after the last '\n' at or after `datapos`.
                        let target = match self.data[datapos..=i].iter().rposition(|&b| b == b'\n') {
                            Some(j) => datapos + j + 1,
                            None => datapos,
                        };
                        if let Some(lap) = self.lap.take_if(|lap| self.replay && lap.target == target) {
                            // It came here from `target` and goes back to `target`: the
                            // same walk with the same end, as often as the buffers and the
                            // row limit allow. The walk is on record, so it is replayed
                            // from there and not read byte by byte.
                            return self.replay(&lap.events, limit, start_lines);
                        }
                        self.lap = Some(Lap { target, events: Vec::new() });
                        next = target;
                        self.state = St::StartField;
                    }
                }
                St::StartRecord => {
                    if c == b'\n' {
                        self.blank(); // skip_blank_lines
                    } else if c == b'\r' {
                        self.blank();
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
                        if self.at_limit(next, limit, start_lines) {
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
                        if self.at_limit(next, limit, start_lines) {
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
                        if self.at_limit(next, limit, start_lines) {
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
                        if self.at_limit(next, limit, start_lines) {
                            return Ok(());
                        }
                    } else if c == b',' {
                        self.end_line()?;
                        self.end_field()?;
                        self.state = St::StartField;
                        if self.at_limit(next, limit, start_lines) {
                            return Ok(());
                        }
                    } else {
                        self.end_line()?;
                        self.state = St::StartRecord;
                        next = i; // read this character again
                        if self.at_limit(next, limit, start_lines) {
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

    /// The lap again and again, as the tokenizer walks it: until a buffer overflows, a row
    /// is too long, the call has its rows, or the allowance for reading again is used up.
    fn replay(&mut self, lap: &[Ev], limit: usize, start_lines: usize) -> Result<(), Fail> {
        // A walk from the start of a field to a line of blanks ends a line on its way, so
        // every lap costs something and the loop below ends.
        if !lap.iter().any(|ev| matches!(ev, Ev::EndLine)) {
            return Err(Fail::Runaway);
        }
        self.again = true;
        loop {
            for &ev in lap {
                match ev {
                    Ev::Push(c) => self.push(c)?,
                    Ev::EndField => self.end_field()?,
                    Ev::EndLine => self.end_line()?,
                    Ev::Blank(n) => self.file_lines += n,
                    Ev::Limit(next, state) => {
                        if self.lines.len() == start_lines + limit {
                            self.pos = next;
                            self.state = state;
                            return Ok(());
                        }
                    }
                }
            }
        }
    }

    /// `parser_handle_eof`.
    fn handle_eof(&mut self) -> Result<(), Fail> {
        self.again = false;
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
    read_with(text, RUNAWAY, true)
}

/// [`read`] with another allowance, or walking every lap byte by byte.
fn read_with(text: &str, allowance: usize, replay: bool) -> Reading {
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
        far: 0,
        again: false,
        allowance,
        lap: None,
        replay,
    };
    let fail = |f: Fail| {
        let e = match f {
            Fail::Fields => "fields",
            Fail::EofInString => "eof-in-string",
            Fail::Overflow => "overflow",
            Fail::Runaway => super::RUNAWAY,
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
    let mut rows = t.lines;
    for row in &mut rows {
        row.reserve_exact(width.saturating_sub(row.len()));
        row.resize(width, Some(String::new()));
    }
    Reading { rows, error: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn the_allowance_is_for_reading_again_only() {
        // FINDINGS 2: the same two fields 262,144 times over.
        let looping = ",\n\r a";
        let full = read(looping);
        assert_eq!((full.rows.len(), &full.error), (262_145, &None));
        let empty = vec![Some(String::new()), Some(String::new())];
        assert!(full.rows[..262_144].iter().all(|row| row == &empty));
        assert_eq!(full.rows[262_144], vec![Some(" a".into()), Some(String::new())]);
        // The same loop under a small allowance: stopped, with no rows and the model's
        // own error, at whatever point of the loop the allowance ends.
        for allowance in [0, 1, ROW, 1 << 10, 1 << 20] {
            let stopped = read_with(looping, allowance, true);
            assert_eq!((stopped.rows.len(), stopped.error.as_deref()), (0, Some(super::super::RUNAWAY)), "{allowance}");
            assert!(stopped.beyond_model());
        }
        // The allowance it needs is counted by the row and the field: 262,143 rows read
        // again, each with the field that ends it and the one it is filled up with.
        let needs = (0..40).map(|bit| 1usize << bit).find(|&a| !read_with(looping, a, true).beyond_model()).unwrap();
        assert_eq!(needs, 32 << 20, "262,143 rows of {} bytes fit in 32 MiB and not in 16", ROW + 2 * FIELD);
        // A document that reads nothing again needs no allowance at all.
        for plain in ["", "a,b\nc,d\n", "a\r\nb\r\n", "x\n \ny\n", "\"a\nb\",c\n", "a,b\nc\n", "a\nb,c\n"] {
            assert_eq!(read_with(plain, 0, true), read(plain), "{plain:?}");
        }
    }

    #[test]
    fn a_replayed_lap_is_the_lap_walked() {
        // Random documents over the corpus alphabet, weighted towards what makes pandas go
        // back (a lone CR, then a line that starts with blanks). Each is read twice: with
        // the laps replayed from their record, and with every lap walked byte by byte as
        // the tokenizer does. Rows and errors must be the same.
        let pieces: &[&str] =
            &["\r", "\r", "\r", " ", " ", "\t", "a", "a", ",", ",", "\n", "\"", "\"\"", "\r\n", "é", "\0"];
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        let (mut loops, mut overflows, mut skipped) = (0, 0, 0);
        for _ in 0..3_000 {
            let n = 1 + (next() % 20) as usize;
            let doc: String = (0..n).map(|_| pieces[(next() % pieces.len() as u64) as usize]).collect();
            let replayed = read(&doc);
            if replayed.beyond_model() {
                // Not followed to its end either way: walking it would take the allowance
                // in steps alone.
                skipped += 1;
                continue;
            }
            let walked = read_with(&doc, usize::MAX, false);
            assert_eq!(replayed, walked, "{doc:?}");
            loops += usize::from(replayed.rows.len() > 1_000);
            overflows += usize::from(replayed.error.as_deref() == Some("overflow"));
        }
        assert!(loops >= 20 && overflows >= 20, "{loops} loops, {overflows} overflows");
        std::println!(
            "pandas laps: 3000 random documents read with laps replayed and with laps walked: equal \
             ({loops} read as more than 1,000 rows, {overflows} end in a buffer overflow, {skipped} beyond the allowance)"
        );
    }
}
