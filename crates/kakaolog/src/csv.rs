//! CSV records (RFC 4180 quoting) with their physical line numbers. Quotes
//! make CSV exports unambiguous: a pasted chat stays inside its quoted field.

use alloc::string::String;
use alloc::vec::Vec;

pub(crate) struct Record {
    pub first_line: u32,
    pub last_line: u32,
    pub fields: Vec<String>,
    /// The record ended inside an open quote (end of input).
    pub unterminated: bool,
}

/// Split `text` into records. Linear in the input.
pub(crate) fn records(text: &str) -> Vec<Record> {
    let s = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line: u32 = 1;
    while i < s.len() {
        let first = line;
        let mut fields = Vec::new();
        let mut unterminated = false;
        loop {
            // one field
            let mut f = String::new();
            if i < s.len() && s[i] == b'"' {
                i += 1;
                let mut seg = i;
                loop {
                    if i >= s.len() {
                        f.push_str(&text[seg..i]);
                        unterminated = true;
                        break;
                    }
                    match s[i] {
                        b'"' if s.get(i + 1) == Some(&b'"') => {
                            f.push_str(&text[seg..=i]);
                            i += 2;
                            seg = i;
                        }
                        b'"' => {
                            f.push_str(&text[seg..i]);
                            i += 1;
                            break;
                        }
                        b'\n' => {
                            line += 1;
                            i += 1;
                        }
                        _ => i += 1,
                    }
                }
                // Text after the closing quote up to the delimiter is kept verbatim.
                let tail = i;
                while i < s.len() && s[i] != b',' && s[i] != b'\n' {
                    i += 1;
                }
                f.push_str(&text[tail..i]);
            } else {
                let start = i;
                while i < s.len() && s[i] != b',' && s[i] != b'\n' {
                    i += 1;
                }
                f.push_str(&text[start..i]);
            }
            if f.ends_with('\r') && (i >= s.len() || s[i] == b'\n') {
                f.pop();
            }
            // A quoted field keeps CRLF line breaks inside it as LF.
            if f.contains("\r\n") {
                f = f.replace("\r\n", "\n");
            }
            fields.push(f);
            if i < s.len() && s[i] == b',' {
                i += 1;
                continue;
            }
            break;
        }
        let last = line;
        if i < s.len() && s[i] == b'\n' {
            i += 1;
            line += 1;
        }
        out.push(Record {
            first_line: first,
            last_line: last,
            fields,
            unterminated,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_multiline_and_escapes() {
        let r = records(
            "Date,User,Message\r\n2024-01-01 15:04:22,\"a, b\",\"x\"\"y\nz\"\r\n,,\"삭제\"\n",
        );
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].fields, ["Date", "User", "Message"]);
        assert_eq!(r[1].fields, ["2024-01-01 15:04:22", "a, b", "x\"y\nz"]);
        assert_eq!((r[1].first_line, r[1].last_line), (2, 3));
        assert_eq!((r[2].first_line, r[2].fields[2].as_str()), (4, "삭제"));
        let r = records("a,\"open\nquote");
        assert!(r[0].unterminated);
    }
}
