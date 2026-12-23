//! pandas 3.1 `read_csv(path, header=None, dtype=str, keep_default_na=False,
//! na_filter=False)`: the C tokenizer of `pandas/_libs/src/parser/tokenizer.cpp`
//! (`tokenize_bytes`, `end_line`, `parser_handle_eof`) with the defaults `read_csv` passes
//! (delimiter `,`, line terminator `\n` with `\r` as a carriage return, quote `"`,
//! doublequote, no escape, no comment, `skip_blank_lines=True`), over data chunks of
//! 262,144 bytes ([`CHUNK`]).
//!
//! The quirks that matter:
//! * a BOM is dropped where a data chunk starts while no line has gone by yet: at the start
//!   of the file, and in the middle of a first line longer than a chunk;
//! * blank lines and lines of only spaces and tabs are skipped;
//! * a line that starts with blanks and goes on with something else sends the tokenizer
//!   back to the first byte after the last `\n` or `\r`, but not before the start of the
//!   data chunk: blanks at the end of the previous chunk are lost;
//! * a `,` right after a blank line ended by a lone `\r` is skipped, unless such a line of
//!   blanks follows it and the tokenizer goes back to it;
//! * the first row fixes the table width: a later row with more fields is an error and one
//!   with fewer is padded with empty strings;
//! * an unterminated quoted field is an error at the end of the input.
//!
//! What the tokenizer does to its buffers (their sizes, the rows it hands to Python at a
//! time, where a call that has its rows returns) does not change the result: the buffers
//! are reserved for twice what is left to read before every call, a line goes back no
//! further than its own start, and every row is compared with the one before it, also
//! across a call. So none of that is modelled.
//!
//! pandas 3.0 read differently in three ways. It went back only to the last `\n`, so a
//! line ended by a lone `\r` was read again and again (the five bytes `,\n\r a` read as
//! 262,145 rows, or the buffers overflowed: "Buffer overflow caught"); it cut a value at
//! its first NUL; and it did not check the first row of each batch of rows it handed to
//! Python against the row before, so a long row was dropped silently or a good row
//! blamed, depending on where in the file it was.
//!
//! The model is of the serial reader, which pandas uses for a buffer and for a file under
//! 5 MB. A larger file named by its path may be read by several threads at once
//! (`_read_csv_parallel`, new in 3.1); that is not modelled.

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
}

struct T {
    /// The rows so far; the first one fixes the table width.
    rows: Vec<Vec<Option<String>>>,
    line: Vec<Option<String>>,
    field: Vec<u8>,
    /// Lines that went by, rows and skipped blank lines alike (`file_lines`): a BOM is
    /// dropped only while there are none.
    file_lines: u64,
}

impl T {
    /// `end_field`: the bytes pushed since the last field, NULs included.
    fn end_field(&mut self) {
        self.line.push(Some(string(&self.field)));
        self.field.clear();
    }

    /// `end_line`: the first row is the header row of `_get_header` and is not checked; every
    /// later one is held to the width of the row before it, which is the first row's.
    fn end_line(&mut self) -> Result<(), Fail> {
        if let Some(width) = self.rows.first().map(|r| r.len()) {
            if self.line.len() > width {
                return Err(Fail::Fields);
            }
            self.line.resize(width, Some(String::new()));
        }
        self.file_lines += 1;
        // The row in a block of exactly its size, not the vector it grew in.
        let row: Vec<Option<String>> = self.line.drain(..).collect();
        self.rows.push(row);
        Ok(())
    }
}

/// The bytes of a data chunk: `TextReader` asks its source for 256 KiB at a time. A UTF-8
/// file is opened as bytes, and a `StringIO` is encoded and cut at the same bytes
/// (`_BytesIOWrapper`), so a chunk can also end inside a character.
const CHUNK: usize = 256 * 1024;

fn tokenize(data: &[u8], t: &mut T) -> Result<(), Fail> {
    let mut state = St::StartRecord;
    for start in (0..data.len()).step_by(CHUNK) {
        // `tokenize_bytes` over the chunk; `datapos` is where it starts.
        let end = data.len().min(start + CHUNK);
        let mut datapos = start;
        if t.file_lines == 0 && data[start..end].starts_with(b"\xEF\xBB\xBF") {
            datapos += 3;
        }
        let mut i = datapos;
        while i < end {
            let c = data[i];
            let mut next = i + 1;
            match state {
                St::WhitespaceLine => {
                    if c == b'\n' {
                        t.file_lines += 1;
                        state = St::StartRecord;
                    } else if c == b'\r' {
                        t.file_lines += 1;
                        state = St::EatCrnlNop;
                    } else if c == b' ' || c == b'\t' {
                    } else {
                        // Back to the first byte after the last '\n' or '\r' at or after
                        // `datapos`, and read the line as a field from there.
                        next = match data[datapos..=i].iter().rposition(|&b| b == b'\n' || b == b'\r') {
                            Some(j) => datapos + j + 1,
                            None => datapos,
                        };
                        state = St::StartField;
                    }
                }
                St::StartRecord => {
                    if c == b'\n' {
                        t.file_lines += 1; // skip_blank_lines
                    } else if c == b'\r' {
                        t.file_lines += 1;
                        state = St::EatCrnlNop;
                    } else if c == b' ' || c == b'\t' {
                        state = St::WhitespaceLine;
                    } else {
                        state = St::StartField;
                        continue; // fall through to START_FIELD with the same character
                    }
                }
                St::StartField => {
                    if c == b'\n' {
                        t.end_field();
                        t.end_line()?;
                        state = St::StartRecord;
                    } else if c == b'\r' {
                        t.end_field();
                        state = St::EatCrnl;
                    } else if c == b'"' {
                        state = St::InQuotedField;
                    } else if c == b',' {
                        t.end_field();
                    } else {
                        t.field.push(c);
                        state = St::InField;
                    }
                }
                St::InField => {
                    if c == b'\n' {
                        t.end_field();
                        t.end_line()?;
                        state = St::StartRecord;
                    } else if c == b'\r' {
                        t.end_field();
                        state = St::EatCrnl;
                    } else if c == b',' {
                        t.end_field();
                        state = St::StartField;
                    } else {
                        t.field.push(c);
                    }
                }
                St::InQuotedField => {
                    if c == b'"' {
                        state = St::QuoteInQuotedField;
                    } else {
                        t.field.push(c);
                    }
                }
                St::QuoteInQuotedField => {
                    if c == b'"' {
                        t.field.push(c);
                        state = St::InQuotedField;
                    } else if c == b',' {
                        t.end_field();
                        state = St::StartField;
                    } else if c == b'\n' {
                        t.end_field();
                        t.end_line()?;
                        state = St::StartRecord;
                    } else if c == b'\r' {
                        t.end_field();
                        state = St::EatCrnl;
                    } else {
                        t.field.push(c);
                        state = St::InField;
                    }
                }
                St::EatCrnl => {
                    if c == b'\n' {
                        t.end_line()?;
                        state = St::StartRecord;
                    } else if c == b',' {
                        // A line ended by a lone '\r', and the ',' ends the next line's
                        // first field.
                        t.end_line()?;
                        t.end_field();
                        state = St::StartField;
                    } else {
                        t.end_line()?;
                        state = St::StartRecord;
                        next = i; // read this character again
                    }
                }
                St::EatCrnlNop => {
                    state = St::StartRecord;
                    if c != b'\n' && c != b',' {
                        next = i;
                    }
                }
            }
            i = next;
        }
    }
    // parser_handle_eof
    match state {
        St::StartRecord | St::WhitespaceLine | St::EatCrnlNop => return Ok(()),
        St::InQuotedField => return Err(Fail::EofInString),
        St::InField | St::StartField | St::QuoteInQuotedField => t.end_field(),
        St::EatCrnl => {}
    }
    t.end_line()
}

pub(crate) fn read(text: &str) -> Reading {
    let mut t = T { rows: Vec::new(), line: Vec::new(), field: Vec::new(), file_lines: 0 };
    if let Err(f) = tokenize(text.as_bytes(), &mut t) {
        let e = match f {
            Fail::Fields => "fields",
            Fail::EofInString => "eof-in-string",
        };
        return Reading { rows: Vec::new(), error: Some(e.into()) };
    }
    // _get_header: no row means no columns.
    if t.rows.is_empty() {
        return Reading { rows: Vec::new(), error: Some("empty".into()) };
    }
    Reading { rows: t.rows, error: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{format, vec};

    fn rows(text: &str) -> Vec<Vec<String>> {
        let r = read(text);
        assert_eq!(r.error, None, "{text:?}");
        r.rows.into_iter().map(|row| row.into_iter().map(|f| f.unwrap()).collect()).collect()
    }

    #[test]
    fn a_line_of_blanks_goes_back_to_its_own_start() {
        // pandas 3.0 went back past the lone '\r' and read 262,145 rows of this.
        assert_eq!(rows(",\n\r a"), vec![vec!["", ""], vec![" a", ""]]);
        // ...and overflowed its buffers on this.
        assert_eq!(rows("x\ny\r  a"), vec![vec!["x"], vec!["y"], vec!["  a"]]);
        // A ',' skipped after a blank line is read again when the tokenizer goes back.
        assert_eq!(rows("\r,a"), vec![vec!["a"]]);
        assert_eq!(rows("\r, a"), vec![vec!["", " a"]]);
        // Lines of blanks alone are skipped.
        assert_eq!(rows("a\n \t \nc\n"), vec![vec!["a"], vec!["c"]]);
    }

    #[test]
    fn blanks_at_the_end_of_a_chunk_are_lost() {
        // "a\n", 262,138 b's, "\n", then four blanks and "c": the chunk ends after the
        // third blank, and the line is read from the start of the next chunk.
        let text = format!("a\n{}\n    c\n", "b".repeat(256 * 1024 - 6));
        let r = read(&text);
        assert_eq!((r.rows.len(), r.rows[2][0].as_deref()), (3, Some(" c")));
    }

    #[test]
    fn a_bom_is_dropped_where_a_chunk_starts_before_any_line() {
        // The second chunk starts with the U+FEFF, and no line has ended yet.
        let x = "x".repeat(256 * 1024);
        assert!(rows(&format!("{x}\u{feff}y\n")) == [[format!("{x}y")]]);
        assert!(rows(&format!("\u{feff}{x}y\n")) == [[format!("{x}y")]]);
        // Once a line has gone by, it stays.
        let x = "x".repeat(256 * 1024 - 2);
        assert!(rows(&format!("a\n{x}\u{feff}y\n")) == [vec!["a".into()], vec![format!("{x}\u{feff}y")]]);
    }

    #[test]
    fn a_chunk_is_counted_in_bytes() {
        // Byte 262,144 is an earlier character once the text is not all ASCII: here too the
        // chunk ends after the third of the four blanks.
        let text = format!("é\n{}\n    c\n", "b".repeat(256 * 1024 - 7));
        assert_eq!(rows(&text)[2], [" c"]);
        let x = format!("é{}", "x".repeat(256 * 1024 - 2));
        assert!(rows(&format!("{x}\u{feff}y\n")) == [[format!("{x}y")]]);
        // One byte later the U+FEFF is no longer where the chunk starts.
        assert!(rows(&format!("{x}x\u{feff}y\n")) == [[format!("{x}x\u{feff}y")]]);
        // A chunk may end inside a character.
        let x = "한".repeat(90_000);
        assert!(rows(&format!("{x},b\n")) == [[x, "b".into()]]);
    }

    #[test]
    fn every_row_is_held_to_the_first() {
        let row = |n: usize| vec!["v"; n].join(",");
        // 64 columns: a 65-field row is an error and a 60-field row is padded, wherever
        // they are (pandas 3.0 did not check line 8,193, the first of the second batch).
        for at in [2, 101, 8_193, 8_194] {
            let mut lines: Vec<String> = (1..at).map(|_| row(64)).collect();
            lines.push(row(65));
            let long = read(&(lines.join("\n") + "\n"));
            assert_eq!((long.rows.len(), long.error.as_deref()), (0, Some("fields")), "{at}");
            *lines.last_mut().unwrap() = row(60);
            lines.push(row(64));
            let short = read(&(lines.join("\n") + "\n"));
            assert_eq!(short.error, None, "{at}");
            assert!(short.rows.iter().all(|r| r.len() == 64), "{at}");
            assert_eq!(
                short.rows[at - 1][60..],
                [Some(String::new()), Some(String::new()), Some(String::new()), Some(String::new())]
            );
        }
    }

    #[test]
    fn values_keep_their_nuls() {
        assert_eq!(rows("a,b\0c\n"), vec![vec!["a", "b\0c"]]);
        assert_eq!(rows("\"a\"\0b,c\n"), vec![vec!["a\0b", "c"]]);
    }

    #[test]
    fn errors() {
        assert_eq!(read("").error.as_deref(), Some("empty"));
        assert_eq!(read("\n \r\n").error.as_deref(), Some("empty"));
        assert_eq!(read("\"a").error.as_deref(), Some("eof-in-string"));
        assert_eq!(read("a\n\"b").error.as_deref(), Some("eof-in-string"));
        // The first error in the file is the one reported.
        assert_eq!(read("a\nb,c\n\"d").error.as_deref(), Some("fields"));
    }
}
