//! The survey table and a CSV reader for it.
use alloc::string::String;
use alloc::vec::Vec;

/// A survey table: the header row and the answer rows, cells as text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Column titles.
    pub header: Vec<String>,
    /// Answer rows (a short row has empty cells at the end).
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Cell `c` of row `r` (empty when the row is short).
    pub fn cell(&self, r: usize, c: usize) -> &str {
        self.rows.get(r).and_then(|row| row.get(c)).map(String::as_str).unwrap_or("")
    }

    /// Column `c` as cells, one per row.
    pub fn column(&self, c: usize) -> Vec<&str> {
        (0..self.rows.len()).map(|r| self.cell(r, c)).collect()
    }

    /// A table from CSV text: the first record is the header, records that
    /// are wholly empty are skipped. See [`parse_csv`].
    pub fn from_csv(text: &str) -> Result<Table, CsvError> {
        let mut recs = parse_csv(text)?.into_iter().filter(|r| r.iter().any(|c| !c.is_empty()));
        let header = recs.next().ok_or(CsvError::Empty)?;
        Ok(Table { header, rows: recs.collect() })
    }
}

/// Why a CSV text could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsvError {
    /// No header row.
    Empty,
    /// A quoted field is never closed; the 1-based line where it opens.
    OpenQuote(usize),
}

impl core::fmt::Display for CsvError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CsvError::Empty => f.write_str("no header row"),
            CsvError::OpenQuote(l) => write!(f, "a quoted field opened on line {l} is never closed"),
        }
    }
}

/// Read CSV (RFC 4180, as Google Forms, Naver Form and Excel write it):
/// comma-separated, `"` quotes with `""` inside, line breaks inside quotes
/// kept, CRLF or LF records, a leading UTF-8 BOM dropped. A quote inside an
/// unquoted field is kept as text.
pub fn parse_csv(text: &str) -> Result<Vec<Vec<String>>, CsvError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = Vec::new();
    let mut rec: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false; // inside quotes
    let mut was_quoted = false;
    let mut line = 1;
    let mut open_line = 0;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                '\n' => {
                    line += 1;
                    field.push('\n');
                }
                '\r' if chars.peek() == Some(&'\n') => {}
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() && !was_quoted => {
                quoted = true;
                was_quoted = true;
                open_line = line;
            }
            ',' => {
                rec.push(core::mem::take(&mut field));
                was_quoted = false;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                line += 1;
                rec.push(core::mem::take(&mut field));
                was_quoted = false;
                out.push(core::mem::take(&mut rec));
                any = false;
            }
            _ => field.push(c),
        }
    }
    if quoted {
        return Err(CsvError::OpenQuote(open_line));
    }
    if any {
        rec.push(field);
        out.push(rec);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn csv_shapes() {
        let t = "\u{feff}a,\"b, c\",d\r\n1,\"x \"\"y\"\"\",\"line\r\nbreak\"\r\n\r\n2,,\n";
        let r = parse_csv(t).unwrap();
        assert_eq!(r[0], vec!["a", "b, c", "d"]);
        assert_eq!(r[1], vec!["1", "x \"y\"", "line\nbreak"]);
        assert_eq!(r[2], vec![""]);
        assert_eq!(r[3], vec!["2", "", ""]);
        assert_eq!(r.len(), 4);
        let tb = Table::from_csv(t).unwrap();
        assert_eq!(tb.rows.len(), 2);
        assert_eq!(tb.cell(1, 5), "");
        assert_eq!(parse_csv("a,\"b\n"), Err(CsvError::OpenQuote(1)));
        assert_eq!(Table::from_csv(""), Err(CsvError::Empty));
        assert_eq!(parse_csv("a,b").unwrap(), vec![vec!["a", "b"]]);
        assert_eq!(parse_csv("5\"x,y").unwrap(), vec![vec!["5\"x", "y"]]);
    }
}
