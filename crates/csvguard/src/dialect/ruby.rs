//! Ruby 3.3's `csv` 3.2 (`lib/csv/parser.rb`), `CSV.new(text).each` with default options
//! (`col_sep: ","`, `row_sep: :auto`, `quote_char: '"'`, no `liberal_parsing`, blanks not
//! skipped, no converters).
//!
//! `row_sep: :auto` looks at the whole text for the first `\n` and the first `\r` before
//! it, *ignoring quotes*: `\r\n` if they are adjacent, `\r` if the CR comes first, `\n`
//! otherwise (and `$/`, i.e. `\n`, when there is no line break at all). Every other line
//! break is then either data inside quotes or an error. Rows are read by the fast
//! `parse_quotable_loose` line splitter until a line it cannot handle, then by
//! `parse_quotable_robust` from the start of that line to the end. An empty unquoted field is
//! `nil`; an empty line is the row `[]`.

use super::{Reading, string};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

fn detect_row_sep(s: &[u8]) -> &'static [u8] {
    let lf = s.iter().position(|&b| b == b'\n');
    let cr = match lf {
        Some(l) => s[..l].iter().position(|&b| b == b'\r'),
        None => s.iter().position(|&b| b == b'\r'),
    };
    match (cr, lf) {
        (Some(c), Some(l)) if c + 1 == l => b"\r\n",
        (Some(c), Some(l)) if c < l => b"\r",
        (Some(_), Some(_)) => b"\n",
        (Some(_), None) => b"\r",
        (None, Some(_)) => b"\n",
        (None, None) => b"\n",
    }
}

fn inspect(nl: &[u8]) -> &'static str {
    match nl {
        b"\r\n" => "\"\\r\\n\"",
        b"\r" => "\"\\r\"",
        _ => "\"\\n\"",
    }
}

type Row = Vec<Option<String>>;

/// `String#each_line(sep)`: pieces that end right after each `sep` (the last may not).
fn each_line<'a>(s: &'a [u8], sep: &'a [u8]) -> impl Iterator<Item = (usize, &'a [u8])> {
    let mut start = 0;
    core::iter::from_fn(move || {
        if start >= s.len() {
            return None;
        }
        let end = s[start..].windows(sep.len()).position(|w| w == sep).map_or(s.len(), |i| start + i + sep.len());
        let line = (start, &s[start..end]);
        start = end;
        Some(line)
    })
}

/// `parse_quotable_loose` for one line (without its separator). `None`: hand over to the
/// robust parser.
fn loose_row(line: &[u8]) -> Option<Row> {
    if line.is_empty() {
        return Some(Vec::new());
    }
    if line.contains(&b'\r') || line.contains(&b'\n') {
        return None;
    }
    let mut row = Vec::new();
    for col in line.split(|&b| b == b',') {
        if col.is_empty() {
            row.push(None);
            continue;
        }
        let quotes = col.iter().filter(|&&b| b == b'"').count();
        if quotes == 0 {
            row.push(Some(string(col)));
        } else if quotes == 2 && col.len() >= 2 && col[0] == b'"' && col[col.len() - 1] == b'"' {
            row.push(Some(string(&col[1..col.len() - 1])));
        } else {
            return None;
        }
    }
    Some(row)
}

fn scan_while(s: &[u8], pos: usize, f: impl Fn(u8) -> bool) -> usize {
    let mut e = pos;
    while e < s.len() && f(s[e]) {
        e += 1;
    }
    e
}

/// `@line_end = /\r\n|\n|\r/` at `pos`.
fn line_end(s: &[u8], pos: usize) -> Option<&'static [u8]> {
    match (s.get(pos), s.get(pos + 1)) {
        (Some(b'\r'), Some(b'\n')) => Some(b"\r\n"),
        (Some(b'\n'), _) => Some(b"\n"),
        (Some(b'\r'), _) => Some(b"\r"),
        _ => None,
    }
}

/// `parse_quotable_robust` from `pos` to the end of `s`.
fn robust(s: &[u8], mut pos: usize, sep: &[u8], rows: &mut Vec<Row>) -> Result<(), String> {
    let mut row: Row = Vec::new();
    loop {
        let mut quoted = false;
        let mut unquoted = false;
        // parse_column_value (without liberal parsing the two scans cannot both match).
        let value: Option<Vec<u8>> = if s.get(pos) == Some(&b'"') {
            quoted = true;
            let e = scan_while(s, pos, |b| b == b'"');
            let n = e - pos;
            pos = e;
            let mut v = Vec::new();
            if n % 2 == 0 {
                v.resize((n - 2) / 2, b'"');
            } else {
                v.resize(n / 2, b'"');
                loop {
                    let e = scan_while(s, pos, |b| b != b'"');
                    v.extend_from_slice(&s[pos..e]);
                    pos = e;
                    let e = scan_while(s, pos, |b| b == b'"');
                    let n = e - pos;
                    pos = e;
                    if n == 0 {
                        return Err("Unclosed quoted field".into());
                    }
                    if n == 1 {
                        break;
                    }
                    v.extend(core::iter::repeat_n(b'"', n / 2));
                    if n % 2 == 1 {
                        break;
                    }
                }
            }
            Some(v)
        } else {
            let e = scan_while(s, pos, |b| !matches!(b, b'\r' | b'\n' | b',' | b'"'));
            if e > pos {
                unquoted = true;
                let v = s[pos..e].to_vec();
                pos = e;
                Some(v)
            } else {
                None
            }
        };
        let value = value.map(|v| string(&v));
        if s.get(pos) == Some(&b',') {
            pos += 1;
            row.push(value);
        } else if s[pos..].starts_with(sep) {
            pos += sep.len();
            if row.is_empty() && value.is_none() {
                rows.push(Vec::new());
            } else {
                row.push(value);
                rows.push(core::mem::take(&mut row));
            }
        } else if pos >= s.len() {
            if !(row.is_empty() && value.is_none()) {
                row.push(value);
                rows.push(row);
            }
            return Ok(());
        } else if quoted {
            return Err("Any value after quoted field isn't allowed".into());
        } else if let (true, Some(nl)) = (unquoted, line_end(s, pos)) {
            return Err(format!("Unquoted fields do not allow new line <{}>", inspect(nl)));
        } else if s[pos] == b'"' {
            return Err("Illegal quoting".into());
        } else if let Some(nl) = line_end(s, pos) {
            return Err(format!("New line must be <{}> not <{}>", inspect(sep), inspect(nl)));
        } else {
            return Err("TODO: Meaningful message".into());
        }
    }
}

/// The row separator Ruby's `row_sep: :auto` picks for `text`.
pub(crate) fn row_sep(text: &str) -> &'static str {
    match detect_row_sep(text.as_bytes()) {
        b"\r\n" => "\r\n",
        b"\r" => "\r",
        _ => "\n",
    }
}

pub(crate) fn read(text: &str) -> Reading {
    let s = text.as_bytes();
    let sep = detect_row_sep(s);
    let mut rows: Vec<Row> = Vec::new();
    for (start, line) in each_line(s, sep) {
        let content = line.strip_suffix(sep).unwrap_or(line);
        match loose_row(content) {
            Some(row) => rows.push(row),
            None => {
                return match robust(s, start, sep, &mut rows) {
                    Ok(()) => Reading { rows, error: None },
                    Err(e) => Reading { rows, error: Some(e) },
                };
            }
        }
    }
    Reading { rows, error: None }
}
