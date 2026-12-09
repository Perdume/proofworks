//! PHP 8.3 `fgetcsv($stream)` with its default arguments (separator `,`, enclosure `"`,
//! escape `\`): `php_fgetcsv` of `ext/standard/file.c`, fed by `php_stream_get_line`, which
//! (with `auto_detect_line_endings` off) splits the stream after every `\n` only.
//!
//! The quirks that matter: inside a quoted field `\` escapes the next character, and both
//! stay in the value (`"a\"b"` is `a\"b`); whitespace before an opening quote is skipped;
//! text between a closing quote and the next separator is kept; a trailing `\r\n`, `\n` or
//! `\r` is cut from the line (so a lone `\r` is data, except at the end of a line, and an
//! unquoted field loses a trailing CR); a quoted line break is kept as written; a blank
//! line reads as `[null]`. It never fails.

use super::{Reading, string};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// `php_fgetcsv_lookup_trailing_spaces`: where the line break at the end of `b` starts.
fn trailing(b: &[u8]) -> usize {
    let n = b.len();
    match (n.checked_sub(2).map(|i| b[i]), b.last()) {
        (Some(b'\r'), Some(b'\n')) => n - 2,
        (_, Some(b'\n' | b'\r')) => n - 1,
        _ => n,
    }
}

/// C `isspace` in the C locale.
fn isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

struct Lines<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Lines<'_> {
    fn next_line(&mut self) -> Option<Vec<u8>> {
        if self.pos >= self.data.len() {
            return None;
        }
        let rest = &self.data[self.pos..];
        let end = rest.iter().position(|&b| b == b'\n').map_or(rest.len(), |i| i + 1);
        self.pos += end;
        Some(rest[..end].to_vec())
    }
}

/// One `fgetcsv` call on the line `buf` (more lines are taken from `lines` while a quoted
/// field is open). `None` is a blank line.
fn fgetcsv(mut buf: Vec<u8>, lines: &mut Lines) -> Option<Vec<String>> {
    let at = |buf: &Vec<u8>, i: usize| -> u8 { buf.get(i).copied().unwrap_or(0) };
    let mut limit = trailing(&buf);
    let mut line_end = limit;
    let mut line_end_len = buf.len() - limit;
    let mut values = Vec::new();
    let mut first_field = true;
    let mut bptr = 0usize;
    let mut inc_len;
    loop {
        let mut temp: Vec<u8> = Vec::new();
        inc_len = usize::from(bptr < limit);
        if inc_len == 1 {
            let mut tmp = bptr;
            while at(&buf, tmp) != b',' && isspace(at(&buf, tmp)) {
                tmp += 1;
            }
            if at(&buf, tmp) == b'"' && tmp < limit {
                bptr = tmp;
            }
        }
        if first_field && bptr == line_end {
            return None;
        }
        first_field = false;
        let comp_end;
        if inc_len != 0 && at(&buf, bptr) == b'"' {
            let mut state = 0u8;
            bptr += 1;
            let mut hunk_begin = bptr;
            'q2: loop {
                if inc_len == 0 {
                    let mut case0 = false;
                    match state {
                        2 => {
                            temp.extend_from_slice(&buf[hunk_begin..bptr - 1]);
                            hunk_begin = bptr;
                            break 'q2;
                        }
                        1 => {
                            temp.extend_from_slice(&buf[hunk_begin..bptr]);
                            hunk_begin = bptr;
                            case0 = true;
                        }
                        _ => case0 = true,
                    }
                    if case0 {
                        if hunk_begin != line_end {
                            temp.extend_from_slice(&buf[hunk_begin..bptr.min(buf.len())]);
                            hunk_begin = bptr;
                        }
                        temp.extend_from_slice(&buf[line_end..line_end + line_end_len]);
                        match lines.next_line() {
                            None => {
                                if bptr > limit {
                                    if hunk_begin == bptr {
                                        hunk_begin -= 1;
                                    }
                                    bptr -= 1;
                                }
                                break 'q2;
                            }
                            Some(nb) => {
                                buf = nb;
                                bptr = 0;
                                hunk_begin = 0;
                                limit = trailing(&buf);
                                line_end = limit;
                                line_end_len = buf.len() - limit;
                                state = 0;
                            }
                        }
                    }
                } else {
                    match state {
                        1 => {
                            bptr += 1;
                            state = 0;
                        }
                        2 => {
                            if at(&buf, bptr) != b'"' {
                                temp.extend_from_slice(&buf[hunk_begin..bptr - 1]);
                                hunk_begin = bptr;
                                break 'q2;
                            }
                            temp.extend_from_slice(&buf[hunk_begin..bptr]);
                            bptr += 1;
                            hunk_begin = bptr;
                            state = 0;
                        }
                        _ => {
                            if at(&buf, bptr) == b'"' {
                                state = 2;
                            } else if at(&buf, bptr) == b'\\' {
                                state = 1;
                            }
                            bptr += 1;
                        }
                    }
                }
                inc_len = usize::from(bptr < limit);
            }
            // quit_loop_2: look for the separator.
            loop {
                if inc_len == 0 || at(&buf, bptr) == b',' {
                    break;
                }
                bptr += inc_len;
                inc_len = usize::from(bptr < limit);
            }
            // quit_loop_3
            temp.extend_from_slice(&buf[hunk_begin..bptr]);
            bptr += inc_len;
            comp_end = temp.len();
        } else {
            let hunk_begin = bptr;
            loop {
                if inc_len == 0 || at(&buf, bptr) == b',' {
                    break;
                }
                bptr += inc_len;
                inc_len = usize::from(bptr < limit);
            }
            temp.extend_from_slice(&buf[hunk_begin..bptr]);
            comp_end = trailing(&temp);
            if at(&buf, bptr) == b',' {
                bptr += 1;
            }
        }
        values.push(string(&temp[..comp_end]));
        if inc_len == 0 {
            break;
        }
    }
    Some(values)
}

pub(crate) fn read(text: &str) -> Reading {
    let mut lines = Lines { data: text.as_bytes(), pos: 0 };
    let mut rows = Vec::new();
    while let Some(buf) = lines.next_line() {
        match fgetcsv(buf, &mut lines) {
            Some(v) => rows.push(v.into_iter().map(Some).collect()),
            None => rows.push(vec![None]),
        }
    }
    Reading { rows, error: None }
}
