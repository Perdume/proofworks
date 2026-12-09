//! A small CSV reader and writer (RFC 4180: quotes, doubled quotes, CRLF;
//! a UTF-8 byte order mark is skipped).
use alloc::string::String;
use alloc::vec::Vec;

/// Why a CSV text was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CsvError {
    /// A quoted field is not closed; the 1-based line where it opened.
    UnclosedQuote {
        /// Line of the opening quote.
        line: usize,
    },
}

impl core::fmt::Display for CsvError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CsvError::UnclosedQuote { line } => {
                write!(f, "{line}번째 줄에서 연 따옴표가 닫히지 않았어요")
            }
        }
    }
}

/// Splits CSV text into records of fields. A record of one empty field (a
/// blank line) is left out.
pub fn read(text: &str) -> Result<Vec<Vec<String>>, CsvError> {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = Vec::new();
    let mut rec: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let mut line = 1usize;
    let mut open_line = 0usize;
    let mut it = t.chars().peekable();
    let end_record = |rec: &mut Vec<String>,
                      field: &mut String,
                      was_quoted: &mut bool,
                      out: &mut Vec<Vec<String>>| {
        rec.push(core::mem::take(field));
        let blank = rec.len() == 1 && rec[0].is_empty() && !*was_quoted;
        if !blank {
            out.push(core::mem::take(rec));
        } else {
            rec.clear();
        }
        *was_quoted = false;
    };
    while let Some(c) = it.next() {
        if quoted {
            match c {
                '"' if it.peek() == Some(&'"') => {
                    it.next();
                    field.push('"');
                }
                '"' => quoted = false,
                '\n' => {
                    line += 1;
                    field.push(c);
                }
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
            '\r' if it.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                line += 1;
                end_record(&mut rec, &mut field, &mut was_quoted, &mut out);
            }
            _ => field.push(c),
        }
    }
    if quoted {
        return Err(CsvError::UnclosedQuote { line: open_line });
    }
    if !field.is_empty() || !rec.is_empty() || was_quoted {
        end_record(&mut rec, &mut field, &mut was_quoted, &mut out);
    }
    Ok(out)
}

/// Writes records as CSV with CRLF line ends, quoting a field only when it
/// holds a comma, a quote, a line break, or starts or ends with a space.
pub fn write(records: &[Vec<String>]) -> String {
    let mut s = String::new();
    for r in records {
        for (i, f) in r.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let need = f.contains([',', '"', '\n', '\r']) || f.starts_with(' ') || f.ends_with(' ');
            if need {
                s.push('"');
                s.push_str(&f.replace('"', "\"\""));
                s.push('"');
            } else {
                s.push_str(f);
            }
        }
        s.push_str("\r\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use alloc::vec;

    #[test]
    fn roundtrip() {
        let t = "\u{feff}a,b,c\r\n1,\"x,y\",\"say \"\"hi\"\"\"\n\n2,\"line\nbreak\",\n";
        let r = read(t).unwrap();
        assert_eq!(
            r,
            vec![
                vec!["a", "b", "c"],
                vec!["1", "x,y", "say \"hi\""],
                vec!["2", "line\nbreak", ""]
            ]
        );
        let back = read(&write(&r)).unwrap();
        assert_eq!(back, r);
        assert_eq!(
            read("a,\"b").unwrap_err(),
            CsvError::UnclosedQuote { line: 1 }
        );
        assert_eq!(read("x").unwrap(), vec![vec!["x".to_string()]]);
        assert_eq!(read("\"\"\n").unwrap(), vec![vec![String::new()]]);
    }
}
