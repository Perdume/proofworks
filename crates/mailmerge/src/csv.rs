//! RFC 4180 reading and writing with any one-character delimiter, and delimiter sniffing.
//!
//! The reader is `csvguard::reader` (the workspace's verbatim RFC 4180 reader) generalised
//! from `,` to `,` `\t` `;` `|`: same records, same field values, same recovery where the
//! input breaks RFC 4180 (Python `csv` style). For `,` the two agree on every document of up
//! to eight symbols (sheetmerge's tests/reader.rs). A copy of `crates/sheetmerge/src/csv.rs`.

/// Where the input breaks RFC 4180 (counts only; csvfix reports them, it does not refuse).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Irregular {
    /// `"` inside a field that does not start with one.
    pub quote_in_unquoted: usize,
    /// Text after a closing quote.
    pub text_after_quote: usize,
    /// A quoted field still open at the end of the input.
    pub unterminated_quote: usize,
    /// A lone CR outside quotes (read as a line break).
    pub bare_cr: usize,
}

/// A parsed table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Records, each with at least one field. A blank line is a record with one empty field.
    pub rows: Vec<Vec<String>>,
    /// 1-based line where each record starts.
    pub lines: Vec<usize>,
    /// The ways the input broke RFC 4180.
    pub irregular: Irregular,
}

/// Reads `src` with delimiter `delim` (an ASCII character other than `"`, CR, LF).
pub fn parse(src: &str, delim: u8) -> Table {
    let b = src.as_bytes();
    let mut t = Table::default();
    let mut pos = 0;
    let mut line = 1usize;
    while pos < b.len() {
        let mut row = Vec::new();
        t.lines.push(line);
        loop {
            // one field
            if b.get(pos) == Some(&b'"') {
                let mut val = String::new();
                let mut i = pos + 1;
                let mut seg = i;
                loop {
                    match b.get(i) {
                        None => {
                            val.push_str(&src[seg..i]);
                            t.irregular.unterminated_quote += 1;
                            break;
                        }
                        Some(b'"') => {
                            if b.get(i + 1) == Some(&b'"') {
                                val.push_str(&src[seg..=i]);
                                i += 2;
                                seg = i;
                                continue;
                            }
                            val.push_str(&src[seg..i]);
                            i += 1;
                            // text after the closing quote, up to the delimiter or a line break
                            let rest = i;
                            while let Some(&c) = b.get(i) {
                                if c == delim || c == b'\r' || c == b'\n' {
                                    break;
                                }
                                i += 1;
                            }
                            if i > rest {
                                t.irregular.text_after_quote += 1;
                                val.push_str(&src[rest..i]);
                            }
                            break;
                        }
                        Some(b'\n') => {
                            line += 1;
                            i += 1;
                        }
                        Some(b'\r') => {
                            line += 1;
                            i += 1;
                            if b.get(i) == Some(&b'\n') {
                                i += 1;
                            }
                        }
                        Some(_) => i += 1,
                    }
                }
                row.push(val);
                pos = i;
            } else {
                let start = pos;
                let mut quoted = false;
                while let Some(&c) = b.get(pos) {
                    if c == delim || c == b'\r' || c == b'\n' {
                        break;
                    }
                    if c == b'"' && !quoted {
                        quoted = true;
                        t.irregular.quote_in_unquoted += 1;
                    }
                    pos += 1;
                }
                row.push(String::from(&src[start..pos]));
            }
            if b.get(pos) == Some(&delim) {
                pos += 1;
            } else {
                break;
            }
        }
        match b.get(pos) {
            Some(b'\n') => pos += 1,
            Some(b'\r') if b.get(pos + 1) == Some(&b'\n') => pos += 2,
            Some(b'\r') => {
                t.irregular.bare_cr += 1;
                pos += 1;
            }
            _ => {}
        }
        if pos <= b.len() && b.get(pos.wrapping_sub(1)).is_some_and(|&c| c == b'\n' || c == b'\r') {
            line += 1;
        }
        t.rows.push(row);
    }
    t
}

/// The delimiters csvfix considers.
pub const DELIMITERS: [u8; 4] = *b",\t;|";

/// The name of a delimiter for people.
pub fn delimiter_name(d: u8) -> &'static str {
    match d {
        b',' => "쉼표(,)",
        b'\t' => "탭",
        b';' => "세미콜론(;)",
        b'|' => "세로줄(|)",
        _ => "?",
    }
}

/// Picks the delimiter that splits the first records (up to 64 KiB) most consistently:
/// the most records sharing one field count above 1, ties to the larger count, then to the
/// order `,` tab `;` `|` (`prefer` first, e.g. tab for `.tsv` files). A single-column file is `,`.
pub fn sniff(src: &str, prefer: Option<u8>) -> u8 {
    let mut cut = src.len().min(1 << 16);
    while !src.is_char_boundary(cut) {
        cut -= 1;
    }
    let sample = &src[..cut];
    let mut order: Vec<u8> = Vec::new();
    if let Some(p) = prefer {
        order.push(p);
    }
    order.extend(DELIMITERS.iter().copied().filter(|&d| Some(d) != prefer));
    let mut best = (b',', 0usize, 0usize); // delimiter, records with the mode count, mode count
    for d in order {
        let t = parse(sample, d);
        // the last record of a cut sample may be partial
        let rows = if cut < src.len() && t.rows.len() > 1 { &t.rows[..t.rows.len() - 1] } else { &t.rows[..] };
        let rows: Vec<&Vec<String>> = rows.iter().filter(|r| !(r.len() == 1 && r[0].is_empty())).take(200).collect();
        let mut counts: Vec<(usize, usize)> = Vec::new();
        for r in &rows {
            match counts.iter_mut().find(|(n, _)| *n == r.len()) {
                Some(c) => c.1 += 1,
                None => counts.push((r.len(), 1)),
            }
        }
        let Some(&(mode, hits)) = counts.iter().filter(|(n, _)| *n > 1).max_by_key(|&&(n, h)| (h, n)) else { continue };
        if hits > best.1 || (hits == best.1 && mode > best.2) {
            best = (d, hits, mode);
        }
    }
    best.0
}

/// Whether `field` must be quoted to survive a round trip with delimiter `delim`.
pub fn needs_quotes(field: &str, delim: u8) -> bool {
    field.bytes().any(|c| c == delim || c == b'"' || c == b'\r' || c == b'\n')
}

/// Appends one record (fields joined by `delim`, minimal quoting) and `eol`.
pub fn write_row(out: &mut String, fields: &[&str], delim: u8, eol: &str) {
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            out.push(delim as char);
        }
        // An empty single field would read back as a blank line; quote it.
        if needs_quotes(f, delim) || (fields.len() == 1 && f.is_empty()) {
            out.push('"');
            out.push_str(&f.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(f);
        }
    }
    out.push_str(eol);
}
