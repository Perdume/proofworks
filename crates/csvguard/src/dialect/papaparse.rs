//! papaparse 5.7 `Papa.parse(text)` with no configuration: `CsvToJson` strips a leading
//! BOM, `ParserHandle.parse` guesses the line ending (`guessLineEndings`) and the delimiter
//! (`guessDelimiter`, among `,` tab `|` `;` RS US, on a 10-row preview), and `Parser.parse`
//! reads with them. Every function below is a transcription of the one with the same name;
//! JavaScript string indices are UTF-16 code units, but every search is for an ASCII
//! character, so byte offsets into the UTF-8 text find the same places (only the 1 MB
//! window of `guessLineEndings` is counted in UTF-16 units).
//!
//! papaparse never throws; problems go to `errors` and parsing goes on. The rows are those
//! in `data` (with no `skipEmptyLines`, a trailing line break yields a last row `[""]`).

use super::{Reading, string};
use alloc::string::String;
use alloc::vec::Vec;

const CANDIDATES: [&str; 6] = [",", "\t", "|", ";", "\u{1e}", "\u{1f}"];

struct Out {
    data: Vec<Vec<String>>,
    errors: Vec<&'static str>,
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > hay.len() {
        return None;
    }
    if needle.is_empty() {
        return Some(from);
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

/// `input.indexOf(needle, from)` for one needle, with the last answer kept. The parser asks
/// for the next delimiter and the next line break again after every field, and a search
/// that finds none walks to the end of the input: for the model that was the square of the
/// size of a document with many quoted fields on one line. The answer to a search that
/// starts between the last start and what it found is what it found, so nothing is walked
/// twice and every answer is the one `indexOf` gives. (papaparse made these searches itself
/// up to 5.7.0, which is CVE-2026-127056; the model is of what it reads, not of what that
/// costs.)
struct Index<'a> {
    hay: &'a [u8],
    needle: &'a [u8],
    /// Where the last search started, and what it found.
    last: Option<(usize, Option<usize>)>,
}

impl<'a> Index<'a> {
    fn new(hay: &'a [u8], needle: &'a [u8]) -> Index<'a> {
        Index { hay, needle, last: None }
    }

    fn of(&mut self, from: usize) -> isize {
        if let Some((start, found)) = self.last {
            if start <= from && found.is_none_or(|i| from <= i) {
                return idx(found);
            }
        }
        let found = find(self.hay, self.needle, from);
        self.last = Some((from, found));
        idx(found)
    }
}

fn idx(o: Option<usize>) -> isize {
    o.map_or(-1, |i| i as isize)
}

/// JavaScript `String.prototype.trim` whitespace.
pub(crate) fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// `Parser(config).parse(input)` with `quoteChar = escapeChar = '"'`, no comments, no step,
/// `preview` rows at most (0 = all).
fn parse(input: &str, delim: &str, newline: &str, preview: usize) -> Out {
    let s = input.as_bytes();
    let d = delim.as_bytes();
    let nl = newline.as_bytes();
    let input_len = s.len() as isize;
    let mut data: Vec<Vec<String>> = Vec::new();
    let mut errors: Vec<&'static str> = Vec::new();
    if s.is_empty() {
        return Out { data, errors };
    }
    let sub = |a: isize, b: isize| -> String {
        // JS substring(a, b) with 0 <= a, b <= len (callers never pass a > b).
        let a = a.clamp(0, input_len) as usize;
        let b = b.clamp(0, input_len) as usize;
        let (a, b) = if a > b { (b, a) } else { (a, b) };
        string(&s[a..b])
    };
    // fastMode: no quote character anywhere. papaparse splits the whole input into rows
    // and then stops at the preview; the rows past it are never looked at, so they are not
    // split off here (the delimiter guess reads ten rows of however long a document).
    if !s.contains(&b'"') {
        for (i, row) in input.split(newline).enumerate() {
            data.push(split(row, delim).into_iter().map(String::from).collect());
            if preview > 0 && i >= preview {
                data.truncate(preview);
                return Out { data, errors };
            }
        }
        return Out { data, errors };
    }

    let mut cursor: isize = 0;
    let mut row: Vec<String> = Vec::new();
    let (mut delims, mut newlines, mut quotes) = (Index::new(s, d), Index::new(s, nl), Index::new(s, b"\""));
    let mut next_delim = delims.of(0);
    let mut next_newline = newlines.of(0);
    let mut quote_search: isize;
    let unescape = |v: String| v.replace("\"\"", "\"");
    let at = |i: isize| -> Option<u8> { if i >= 0 && i < input_len { Some(s[i as usize]) } else { None } };
    let from = |i: isize| -> usize { i.max(0) as usize };

    loop {
        if at(cursor) == Some(b'"') {
            quote_search = cursor;
            cursor += 1;
            loop {
                quote_search = quotes.of(from(quote_search + 1));
                if quote_search == -1 {
                    errors.push("MissingQuotes");
                    // finish(): the rest of the input, unescaped quotes and all.
                    row.push(sub(cursor, input_len));
                    data.push(row);
                    return Out { data, errors };
                }
                if quote_search == input_len - 1 {
                    let v = unescape(sub(cursor, quote_search));
                    row.push(v);
                    data.push(row);
                    return Out { data, errors };
                }
                if at(quote_search + 1) == Some(b'"') {
                    quote_search += 1;
                    continue;
                }
                if next_delim != -1 && next_delim < quote_search + 1 {
                    next_delim = delims.of(from(quote_search + 1));
                }
                if next_newline != -1 && next_newline < quote_search + 1 {
                    next_newline = newlines.of(from(quote_search + 1));
                }
                let check_up_to = if next_newline == -1 { next_delim } else { next_delim.min(next_newline) };
                let extra_spaces = |index: isize| -> isize {
                    if index == -1 {
                        return 0;
                    }
                    // substring(quoteSearch + 1, index), looked at in place: it runs to the
                    // next delimiter or line break, however far that is, and the question
                    // is settled at its first character that is not a space.
                    let (a, b) = (from(quote_search + 1).min(s.len()), from(index).min(s.len()));
                    let between = &input[a.min(b)..a.max(b)];
                    if !between.is_empty() && between.chars().all(js_space) {
                        // JS counts UTF-16 units; the same characters span this many bytes.
                        between.len() as isize
                    } else {
                        0
                    }
                };
                let sp = extra_spaces(check_up_to);
                let p = quote_search + 1 + sp;
                if sub(p, p + d.len() as isize).as_bytes() == d {
                    row.push(unescape(sub(cursor, quote_search)));
                    cursor = p + d.len() as isize;
                    next_delim = delims.of(from(cursor));
                    next_newline = newlines.of(from(cursor));
                    break;
                }
                let sp = extra_spaces(next_newline);
                let p = quote_search + 1 + sp;
                if sub(p, p + nl.len() as isize).as_bytes() == nl {
                    row.push(unescape(sub(cursor, quote_search)));
                    // saveRow
                    cursor = p + nl.len() as isize;
                    data.push(core::mem::take(&mut row));
                    next_newline = newlines.of(from(cursor));
                    next_delim = delims.of(from(cursor));
                    if preview > 0 && data.len() >= preview {
                        return Out { data, errors };
                    }
                    break;
                }
                errors.push("InvalidQuotes");
                quote_search += 1;
            }
            continue;
        }
        if next_delim != -1 && (next_delim < next_newline || next_newline == -1) {
            row.push(sub(cursor, next_delim));
            cursor = next_delim + d.len() as isize;
            next_delim = delims.of(from(cursor));
            continue;
        }
        if next_newline != -1 {
            row.push(sub(cursor, next_newline));
            cursor = next_newline + nl.len() as isize;
            data.push(core::mem::take(&mut row));
            next_newline = newlines.of(from(cursor));
            if preview > 0 && data.len() >= preview {
                return Out { data, errors };
            }
            continue;
        }
        break;
    }
    // finish()
    row.push(sub(cursor, input_len));
    data.push(row);
    Out { data, errors }
}

/// JavaScript `str.split(sep)` for a non-empty separator.
fn split<'a>(s: &'a str, sep: &str) -> Vec<&'a str> {
    s.split(sep).collect()
}

/// `guessLineEndings(input, '"')`.
fn guess_line_endings(input: &str) -> &'static str {
    // input.substring(0, 1 MB) in UTF-16 code units.
    let mut units = 0usize;
    let mut end = input.len();
    for (i, c) in input.char_indices() {
        if units >= 1024 * 1024 {
            end = i;
            break;
        }
        units += c.len_utf16();
    }
    let input = &input[..end];
    // Replace /"([^]*?)"/g with '': drop every pair of quotes and what is between them.
    let mut stripped = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find('"') {
        match rest[open + 1..].find('"') {
            Some(close) => {
                stripped.push_str(&rest[..open]);
                rest = &rest[open + 1 + close + 1..];
            }
            None => break,
        }
    }
    stripped.push_str(rest);
    let r: Vec<&str> = stripped.split('\r').collect();
    let n: Vec<&str> = stripped.split('\n').collect();
    let len16 = |x: &str| x.encode_utf16().count();
    let n_appears_first = n.len() > 1 && len16(n[0]) < len16(r[0]);
    if r.len() == 1 || n_appears_first {
        return "\n";
    }
    let num_with_n = r.iter().filter(|x| x.starts_with('\n')).count();
    if num_with_n as f64 >= r.len() as f64 / 2.0 { "\r\n" } else { "\r" }
}

/// `guessDelimiter(input, newline, skipEmptyLines=false)`.
fn guess_delimiter(input: &str, newline: &str) -> Option<&'static str> {
    let mut best: Option<&'static str> = None;
    let mut best_delta: Option<f64> = None;
    let mut max_field_count: Option<f64> = None;
    for delim in CANDIDATES {
        let preview = parse(input, delim, newline, 10);
        let mut delta = 0f64;
        let mut avg = 0f64;
        let mut prev: Option<f64> = None;
        for row in &preview.data {
            let fc = row.len() as f64;
            avg += fc;
            match prev {
                None => prev = Some(fc),
                Some(p) => {
                    if fc > 0.0 {
                        delta += (fc - p).abs();
                        prev = Some(fc);
                    }
                }
            }
        }
        if !preview.data.is_empty() {
            avg /= preview.data.len() as f64;
        }
        // Since 5.5.5 the lowest delta wins and the average field count only breaks ties
        // (up to 5.5.4 a delimiter also had to raise the average to win).
        let better = match (best_delta, max_field_count) {
            (Some(b), Some(m)) => delta < b || (delta == b && avg > m),
            _ => true,
        };
        if avg > 1.99 && better {
            best_delta = Some(delta);
            best = Some(delim);
            max_field_count = Some(avg);
        }
    }
    best
}

/// The line ending and delimiter papaparse settles on for `text` (after the BOM is gone).
pub(crate) fn guesses(text: &str) -> (&'static str, Option<&'static str>) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let nl = guess_line_endings(text);
    (nl, guess_delimiter(text, nl))
}

pub(crate) fn read(text: &str) -> Reading {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let newline = guess_line_endings(text);
    let guessed = guess_delimiter(text, newline);
    let out = parse(text, guessed.unwrap_or(","), newline, 0);
    let mut codes = out.errors;
    if guessed.is_none() {
        codes.push("UndetectableDelimiter");
    }
    codes.sort_unstable();
    codes.dedup();
    let error = if codes.is_empty() { None } else { Some(codes.join("+")) };
    let rows = out.data.into_iter().map(|r| r.into_iter().map(Some).collect()).collect();
    Reading { rows, error }
}
