//! Hand-written scanners for the fixed patterns of the spec (HTML tags, autolinks, fences,
//! headings, table rows). Each takes a byte slice and a start position and returns the
//! length of the match, 0 meaning no match. Positions past the end read as NUL, the way the
//! re2c scanners of cmark see their terminator.

#[inline]
pub(crate) fn at(s: &[u8], i: usize) -> u8 {
    if i < s.len() { s[i] } else { 0 }
}

/// cmark's `cmark_isspace`: space, tab, line feed, form feed, carriage return. Unlike the
/// scanners' `spacechar`, no vertical tab.
#[inline]
pub(crate) fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0C | b'\r')
}

/// `[ \t\v\f\r\n]`, the `spacechar` of cmark's re2c scanners.
#[inline]
pub(crate) fn is_spacechar(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | 0x0B | 0x0C | b'\r' | b'\n')
}

#[inline]
pub(crate) fn is_line_end(c: u8) -> bool {
    c == b'\n' || c == b'\r'
}

/// `[ \t\v\f\r\n]*` — always succeeds, returns the count.
pub(crate) fn spacechars(s: &[u8], mut i: usize) -> usize {
    let st = i;
    while i < s.len() && is_spacechar(s[i]) {
        i += 1;
    }
    i - st
}

fn tagname_end(s: &[u8], i: usize) -> Option<usize> {
    if !at(s, i).is_ascii_alphabetic() {
        return None;
    }
    let mut j = i + 1;
    while at(s, j).is_ascii_alphanumeric() || at(s, j) == b'-' {
        j += 1;
    }
    Some(j)
}

fn attribute_end(s: &[u8], i: usize) -> Option<usize> {
    // spacechar+ attributename attributevaluespec?
    let mut j = i;
    while is_spacechar(at(s, j)) {
        j += 1;
    }
    if j == i {
        return None;
    }
    let c = at(s, j);
    if !(c.is_ascii_alphabetic() || c == b'_' || c == b':') {
        return None;
    }
    j += 1;
    while {
        let c = at(s, j);
        c.is_ascii_alphanumeric() || matches!(c, b':' | b'.' | b'_' | b'-')
    } {
        j += 1;
    }
    // attributevaluespec = spacechar* [=] spacechar* attributevalue
    let mut k = j;
    while is_spacechar(at(s, k)) {
        k += 1;
    }
    if at(s, k) != b'=' {
        return Some(j);
    }
    k += 1;
    while is_spacechar(at(s, k)) {
        k += 1;
    }
    match at(s, k) {
        q @ (b'\'' | b'"') => {
            let mut m = k + 1;
            while m < s.len() && s[m] != q {
                m += 1;
            }
            if m < s.len() { Some(m + 1) } else { Some(j) }
        }
        _ => {
            let mut m = k;
            while m < s.len()
                && !matches!(
                    s[m],
                    b' ' | b'\t' | b'\r' | b'\n' | 0x0B | 0x0C | b'"' | b'\'' | b'=' | b'<' | b'>' | b'`'
                )
            {
                m += 1;
            }
            if m > k { Some(m) } else { Some(j) }
        }
    }
}

/// An open tag after `<`: `tagname attribute* spacechar* /? >`. Returns the length.
pub(crate) fn open_tag(s: &[u8], i: usize) -> usize {
    let Some(mut j) = tagname_end(s, i) else { return 0 };
    while let Some(e) = attribute_end(s, j) {
        j = e;
    }
    while is_spacechar(at(s, j)) {
        j += 1;
    }
    if at(s, j) == b'/' {
        j += 1;
    }
    if at(s, j) == b'>' { j + 1 - i } else { 0 }
}

/// A closing tag after `<`: `/ tagname spacechar* >`.
pub(crate) fn close_tag(s: &[u8], i: usize) -> usize {
    if at(s, i) != b'/' {
        return 0;
    }
    let Some(mut j) = tagname_end(s, i + 1) else { return 0 };
    while is_spacechar(at(s, j)) {
        j += 1;
    }
    if at(s, j) == b'>' { j + 1 - i } else { 0 }
}

fn find(s: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if from > s.len() || pat.is_empty() {
        return None;
    }
    s[from..].windows(pat.len()).position(|w| w == pat).map(|p| p + from)
}

/// The first occurrence of `pat` in `s` at or after `from`.
pub(crate) fn find_from(s: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    find(s, from, pat)
}

/// Scheme `[A-Za-z][A-Za-z0-9.+-]{1,31}` followed by `:`; returns the length with the colon.
pub(crate) fn scheme(s: &[u8], i: usize) -> usize {
    if !at(s, i).is_ascii_alphabetic() {
        return 0;
    }
    let mut j = i + 1;
    while j - i < 32 && (at(s, j).is_ascii_alphanumeric() || matches!(at(s, j), b'.' | b'+' | b'-')) {
        j += 1;
    }
    if j - i < 2 || at(s, j) != b':' {
        return 0;
    }
    j + 1 - i
}

/// URI autolink after `<`: `scheme : [^\x00-\x20<>]* >`. Returns the length including `>`.
pub(crate) fn autolink_uri(s: &[u8], i: usize) -> usize {
    let n = scheme(s, i);
    if n == 0 {
        return 0;
    }
    let mut j = i + n;
    while j < s.len() && s[j] > 0x20 && s[j] != b'<' && s[j] != b'>' {
        j += 1;
    }
    if at(s, j) == b'>' { j + 1 - i } else { 0 }
}

/// Email autolink after `<`. Returns the length including `>`.
pub(crate) fn autolink_email(s: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < s.len() && (s[j].is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&s[j])) {
        j += 1;
    }
    if j == i || at(s, j) != b'@' {
        return 0;
    }
    j += 1;
    loop {
        // label: [a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?
        if !at(s, j).is_ascii_alphanumeric() {
            return 0;
        }
        let st = j;
        j += 1;
        while j - st < 63 && (at(s, j).is_ascii_alphanumeric() || at(s, j) == b'-') {
            j += 1;
        }
        // The label must not end with '-': back up over trailing hyphens (regex backtracking).
        while j > st + 1 && s[j - 1] == b'-' {
            j -= 1;
        }
        match at(s, j) {
            b'.' => {
                j += 1;
                continue;
            }
            b'>' => return j + 1 - i,
            _ => return 0,
        }
    }
}

/// HTML block start condition 1 to 6 at `i` (the first non-space of the line).
pub(crate) fn html_block_start(s: &[u8], i: usize) -> u8 {
    if at(s, i) != b'<' {
        return 0;
    }
    let r = &s[i + 1..];
    if r.starts_with(b"!--") {
        return 2;
    }
    if r.starts_with(b"?") {
        return 3;
    }
    if r.starts_with(b"![CDATA[") {
        return 5;
    }
    if at(r, 0) == b'!' && at(r, 1).is_ascii_alphabetic() {
        return 4;
    }
    for name in [&b"script"[..], b"pre", b"textarea", b"style"] {
        if starts_with_ci(r, name) {
            let c = at(r, name.len());
            if is_spacechar(c) || c == b'>' {
                return 1;
            }
        }
    }
    let (off, closing) = if at(r, 0) == b'/' { (1, true) } else { (0, false) };
    let _ = closing;
    let mut j = off;
    while at(r, j).is_ascii_alphanumeric() {
        j += 1;
    }
    if j > off && is_block_tag(&r[off..j]) {
        let c = at(r, j);
        if is_spacechar(c) || c == b'>' || (c == b'/' && at(r, j + 1) == b'>') {
            return 6;
        }
    }
    0
}

/// HTML block start condition 7: a complete open or closing tag alone on the line.
pub(crate) fn html_block_start_7(s: &[u8], i: usize) -> bool {
    if at(s, i) != b'<' {
        return false;
    }
    let n = if at(s, i + 1) == b'/' { close_tag(s, i + 1) } else { open_tag(s, i + 1) };
    if n == 0 {
        return false;
    }
    let mut j = i + 1 + n;
    while matches!(at(s, j), b' ' | b'\t' | 0x0C) {
        j += 1;
    }
    is_line_end(at(s, j))
}

/// End condition of HTML block type 1 to 5 on the rest of the line from `i`.
pub(crate) fn html_block_end(kind: u8, s: &[u8], i: usize) -> bool {
    let line = &s[i.min(s.len())..];
    let line = match line.iter().position(|&c| c == b'\n') {
        Some(p) => &line[..p],
        None => line,
    };
    match kind {
        1 => {
            let mut k = 0;
            while let Some(p) = find(line, k, b"</") {
                let r = &line[p + 2..];
                for name in [&b"script"[..], b"pre", b"textarea", b"style"] {
                    if starts_with_ci(r, name) && at(r, name.len()) == b'>' {
                        return true;
                    }
                }
                k = p + 2;
            }
            false
        }
        2 => find(line, 0, b"-->").is_some(),
        3 => find(line, 0, b"?>").is_some(),
        4 => line.contains(&b'>'),
        5 => find(line, 0, b"]]>").is_some(),
        _ => false,
    }
}

fn starts_with_ci(s: &[u8], lower: &[u8]) -> bool {
    s.len() >= lower.len() && s.iter().zip(lower).all(|(a, b)| a.to_ascii_lowercase() == *b)
}

fn is_block_tag(name: &[u8]) -> bool {
    const TAGS: [&str; 63] = [
        "address",
        "article",
        "aside",
        "base",
        "basefont",
        "blockquote",
        "body",
        "caption",
        "center",
        "col",
        "colgroup",
        "dd",
        "details",
        "dialog",
        "dir",
        "div",
        "dl",
        "dt",
        "fieldset",
        "figcaption",
        "figure",
        "footer",
        "form",
        "frame",
        "frameset",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "head",
        "header",
        "hr",
        "html",
        "iframe",
        "legend",
        "li",
        "link",
        "main",
        "menu",
        "menuitem",
        "nav",
        "noframes",
        "ol",
        "optgroup",
        "option",
        "p",
        "param",
        "search",
        "section",
        "summary",
        "table",
        "tbody",
        "td",
        "tfoot",
        "th",
        "thead",
        "title",
        "tr",
        "track",
        "ul",
        "",
    ];
    if name.len() > 10 {
        return false;
    }
    let mut buf = [0u8; 10];
    for (d, s) in buf.iter_mut().zip(name) {
        *d = s.to_ascii_lowercase();
    }
    let lower = &buf[..name.len()];
    TAGS.iter().any(|t| !t.is_empty() && t.as_bytes() == lower)
}

/// ATX heading start `#{1,6}([ \t]+|[\r\n])`: returns the length matched.
pub(crate) fn atx_heading_start(s: &[u8], i: usize) -> usize {
    let mut j = i;
    while at(s, j) == b'#' && j - i < 7 {
        j += 1;
    }
    let n = j - i;
    if n == 0 || n > 6 {
        return 0;
    }
    match at(s, j) {
        b' ' | b'\t' => {
            while matches!(at(s, j), b' ' | b'\t') {
                j += 1;
            }
            j - i
        }
        b'\r' | b'\n' => j + 1 - i,
        _ => 0,
    }
}

/// Setext underline: 1 for `=+`, 2 for `-+`, followed by spaces and the line end.
pub(crate) fn setext_heading_line(s: &[u8], i: usize) -> u8 {
    let c = at(s, i);
    if c != b'=' && c != b'-' {
        return 0;
    }
    let mut j = i;
    while at(s, j) == c {
        j += 1;
    }
    while matches!(at(s, j), b' ' | b'\t') {
        j += 1;
    }
    if is_line_end(at(s, j)) { if c == b'=' { 1 } else { 2 } } else { 0 }
}

/// Opening code fence: three or more backticks (with no backtick after them on the line)
/// or tildes. Returns the fence length.
pub(crate) fn open_code_fence(s: &[u8], i: usize) -> usize {
    let c = at(s, i);
    if c != b'`' && c != b'~' {
        return 0;
    }
    let mut j = i;
    while at(s, j) == c {
        j += 1;
    }
    let n = j - i;
    if n < 3 {
        return 0;
    }
    let mut k = j;
    while k < s.len() && !is_line_end(s[k]) {
        if c == b'`' && s[k] == b'`' {
            return 0;
        }
        k += 1;
    }
    if k < s.len() { n } else { 0 }
}

/// Closing code fence: three or more of the fence character, then spaces and the line end.
pub(crate) fn close_code_fence(s: &[u8], i: usize) -> usize {
    let c = at(s, i);
    if c != b'`' && c != b'~' {
        return 0;
    }
    let mut j = i;
    while at(s, j) == c {
        j += 1;
    }
    let n = j - i;
    if n < 3 {
        return 0;
    }
    let mut k = j;
    while matches!(at(s, k), b' ' | b'\t') {
        k += 1;
    }
    if is_line_end(at(s, k)) { n } else { 0 }
}

/// Footnote definition opening `[^label]:` + spaces; returns the length.
pub(crate) fn footnote_definition(s: &[u8], i: usize) -> usize {
    if at(s, i) != b'[' || at(s, i + 1) != b'^' {
        return 0;
    }
    let mut j = i + 2;
    while j < s.len() && !matches!(s[j], b']' | b' ' | b'\r' | b'\n' | b'\t' | 0) {
        j += 1;
    }
    if j == i + 2 || at(s, j) != b']' || at(s, j + 1) != b':' {
        return 0;
    }
    j += 2;
    while matches!(at(s, j), b' ' | b'\t') {
        j += 1;
    }
    j - i
}

/// Link title in `"`, `'` or `()`, backslash escapes allowed. Returns the length.
pub(crate) fn link_title(s: &[u8], i: usize) -> usize {
    let close = match at(s, i) {
        b'"' => b'"',
        b'\'' => b'\'',
        b'(' => b')',
        _ => return 0,
    };
    let mut j = i + 1;
    while j < s.len() {
        let c = s[j];
        if c == b'\\' && j + 1 < s.len() {
            j += 2;
            continue;
        }
        if c == close {
            return j + 1 - i;
        }
        if close == b')' && c == b'(' {
            return 0;
        }
        j += 1;
    }
    0
}

/// `javascript:`, `vbscript:`, `file:` or `data:` (except `data:image/{png,gif,jpeg,webp}`).
pub(crate) fn dangerous_url(url: &[u8]) -> bool {
    if starts_with_ci(url, b"data:image/") {
        let r = &url[11..];
        if starts_with_ci(r, b"png")
            || starts_with_ci(r, b"gif")
            || starts_with_ci(r, b"jpeg")
            || starts_with_ci(r, b"webp")
        {
            return false;
        }
    }
    starts_with_ci(url, b"javascript:")
        || starts_with_ci(url, b"vbscript:")
        || starts_with_ci(url, b"file:")
        || starts_with_ci(url, b"data:")
}

// ---------------------------------------------------------------- GFM tables

#[inline]
fn is_table_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | 0x0B | 0x0C)
}

fn newline_len(s: &[u8], i: usize) -> usize {
    if at(s, i) == b'\n' {
        1
    } else if at(s, i) == b'\r' && at(s, i + 1) == b'\n' {
        2
    } else {
        0
    }
}

fn table_marker(s: &[u8], mut j: usize) -> Option<usize> {
    while is_table_space(at(s, j)) {
        j += 1;
    }
    if at(s, j) == b':' {
        j += 1;
    }
    let d = j;
    while at(s, j) == b'-' {
        j += 1;
    }
    if j == d {
        return None;
    }
    if at(s, j) == b':' {
        j += 1;
    }
    while is_table_space(at(s, j)) {
        j += 1;
    }
    Some(j)
}

/// Delimiter row: `|? marker (| marker)* |? spaces newline`.
pub(crate) fn table_start(s: &[u8], i: usize) -> bool {
    let mut j = i;
    if at(s, j) == b'|' {
        j += 1;
    }
    let Some(e) = table_marker(s, j) else { return false };
    j = e;
    while at(s, j) == b'|' {
        match table_marker(s, j + 1) {
            Some(e) => j = e,
            None => {
                j += 1;
                break;
            }
        }
    }
    while is_table_space(at(s, j)) {
        j += 1;
    }
    newline_len(s, j) > 0
}

/// `(escaped_char | [^|\r\n])+`
fn table_cell(s: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < s.len() {
        let c = s[j];
        if c == b'\\' && j + 1 < s.len() && s[j + 1].is_ascii_punctuation() {
            j += 2;
            continue;
        }
        if c == b'|' || c == b'\r' || c == b'\n' {
            break;
        }
        j += 1;
    }
    j - i
}

/// `| spaces`
fn table_cell_end(s: &[u8], i: usize) -> usize {
    if at(s, i) != b'|' {
        return 0;
    }
    let mut j = i + 1;
    while is_table_space(at(s, j)) {
        j += 1;
    }
    j - i
}

/// `spaces newline`
fn table_row_end(s: &[u8], i: usize) -> usize {
    let mut j = i;
    while is_table_space(at(s, j)) {
        j += 1;
    }
    let n = newline_len(s, j);
    if n == 0 { 0 } else { j + n - i }
}

/// A parsed table row: cell byte ranges (raw, untrimmed) and where the row starts when
/// the string held several lines (the earlier lines belong to a paragraph).
pub(crate) struct Row {
    pub cells: alloc::vec::Vec<(usize, usize)>,
    pub paragraph_offset: usize,
}

/// cmark-gfm `row_from_string`: parse `s` (one or more lines, the last ending in a newline)
/// as a table row. Every line but the last is skipped as preceding paragraph text.
pub(crate) fn table_row(s: &[u8]) -> Option<Row> {
    let len = s.len();
    let mut row = Row { cells: alloc::vec::Vec::new(), paragraph_offset: 0 };
    let mut offset = table_cell_end(s, 0);
    let mut expect_more = true;
    while offset < len && expect_more {
        let cell = table_cell(s, offset);
        let pipe = table_cell_end(s, offset + cell);
        if cell > 0 || pipe > 0 {
            if row.cells.len() >= u16::MAX as usize {
                return None;
            }
            row.cells.push((offset, offset + cell));
        }
        offset += cell + pipe;
        if pipe > 0 {
            expect_more = true;
        } else {
            let end = table_row_end(s, offset);
            offset += end;
            if end > 0 && offset != len {
                row.paragraph_offset = offset;
                row.cells.clear();
                offset += table_cell_end(s, offset);
                expect_more = true;
            } else {
                expect_more = false;
            }
        }
    }
    if offset != len || row.cells.is_empty() { None } else { Some(row) }
}
