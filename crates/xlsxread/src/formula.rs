//! Shared formulas: Excel writes a formula once (`<f t="shared" si="0" ref="B2:B9">A2*2</f>`)
//! and the other cells of the range point to it (`<f t="shared" si="0"/>`). Each of those
//! cells has the formula moved by its offset, as if copied: relative references shift,
//! `$`-anchored parts stay, and a reference pushed off the sheet becomes `#REF!`.

use alloc::string::String;

const MAX_COL: i64 = 16_384;
const MAX_ROW: i64 = 1_048_576;

fn ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'.' || c == b'\\' || c >= 0x80
}

/// Column number (1-based) of letters, if a valid column (A..XFD).
fn col_of(letters: &[u8]) -> Option<i64> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let mut n = 0i64;
    for &c in letters {
        n = n * 26 + (c.to_ascii_uppercase() - b'A' + 1) as i64;
    }
    (n <= MAX_COL).then_some(n)
}

fn col_name(mut n: i64, out: &mut String) {
    let mut buf = [0u8; 3];
    let mut i = 3;
    while n > 0 {
        i -= 1;
        buf[i] = b'A' + ((n - 1) % 26) as u8;
        n = (n - 1) / 26;
    }
    out.push_str(core::str::from_utf8(&buf[i..]).unwrap_or(""));
}

/// One part of a reference: `$`, letters and/or digits, starting at `i`.
struct Part {
    abs_col: bool,
    col: Option<i64>,
    abs_row: bool,
    row: Option<i64>,
    end: usize,
}

fn part(b: &[u8], mut i: usize, want_col: bool, want_row: bool) -> Option<Part> {
    let mut p = Part { abs_col: false, col: None, abs_row: false, row: None, end: i };
    if want_col {
        let save = i;
        let abs = b.get(i) == Some(&b'$');
        if abs {
            i += 1;
        }
        let s = i;
        while i < b.len() && b[i].is_ascii_alphabetic() {
            i += 1;
        }
        if i > s {
            p.col = Some(col_of(&b[s..i])?);
            p.abs_col = abs;
        } else {
            i = save;
        }
    }
    if want_row {
        let save = i;
        let abs = b.get(i) == Some(&b'$');
        if abs {
            i += 1;
        }
        let s = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i > s && b[s] != b'0' {
            let r: i64 = core::str::from_utf8(&b[s..i]).ok()?.parse().ok()?;
            if r > MAX_ROW {
                return None;
            }
            p.row = Some(r);
            p.abs_row = abs;
        } else {
            i = save;
        }
    }
    p.end = i;
    Some(p)
}

fn emit(p: &Part, dr: i64, dc: i64, out: &mut String) -> bool {
    if let Some(c) = p.col {
        let c = if p.abs_col { c } else { c + dc };
        if !(1..=MAX_COL).contains(&c) {
            return false;
        }
        if p.abs_col {
            out.push('$');
        }
        col_name(c, out);
    }
    if let Some(r) = p.row {
        let r = if p.abs_row { r } else { r + dr };
        if !(1..=MAX_ROW).contains(&r) {
            return false;
        }
        if p.abs_row {
            out.push('$');
        }
        out.push_str(&alloc::format!("{r}"));
    }
    true
}

/// The formula `f` (written for one cell) as it reads `dr` rows down and `dc` columns right.
pub fn shift(f: &str, dr: i64, dc: i64) -> String {
    let b = f.as_bytes();
    let mut out = String::with_capacity(f.len() + 8);
    let mut i = 0;
    let mut start = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'"' || c == b'\'' {
            // string literal or quoted sheet name; a doubled quote stays inside
            i += 1;
            while i < b.len() {
                if b[i] == c {
                    if b.get(i + 1) == Some(&c) {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == b'[' {
            // structured or external reference: left as written
            let mut depth = 0usize;
            while i < b.len() {
                if b[i] == b'[' {
                    depth += 1;
                } else if b[i] == b']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        let boundary = i == 0 || !ident(b[i - 1]) && b[i - 1] != b'$';
        if boundary && (c == b'$' || c.is_ascii_alphanumeric()) {
            // A1, $A$1, A:A, 1:1, and the second half of a range after ':'
            let cell = part(b, i, true, true).filter(|p| p.col.is_some() && p.row.is_some());
            let cols = || {
                let a = part(b, i, true, false).filter(|p| p.col.is_some())?;
                if b.get(a.end) != Some(&b':') {
                    return None;
                }
                let z = part(b, a.end + 1, true, false).filter(|p| p.col.is_some())?;
                Some((a, z))
            };
            let rows = || {
                let a = part(b, i, false, true).filter(|p| p.row.is_some())?;
                if b.get(a.end) != Some(&b':') {
                    return None;
                }
                let z = part(b, a.end + 1, false, true).filter(|p| p.row.is_some())?;
                Some((a, z))
            };
            let not_ident_after = |end: usize| end >= b.len() || !(ident(b[end]) || b[end] == b'(' || b[end] == b'$');
            if let Some(p) = cell.filter(|p| not_ident_after(p.end)) {
                out.push_str(&f[start..i]);
                let mut s = String::new();
                if emit(&p, dr, dc, &mut s) {
                    out.push_str(&s);
                } else {
                    out.push_str("#REF!");
                }
                i = p.end;
                start = i;
                continue;
            }
            if let Some((a, z)) = cols().or_else(rows).filter(|(_, z)| not_ident_after(z.end)) {
                out.push_str(&f[start..i]);
                let mut s = String::new();
                if emit(&a, dr, dc, &mut s) && {
                    s.push(':');
                    emit(&z, dr, dc, &mut s)
                } {
                    out.push_str(&s);
                } else {
                    out.push_str("#REF!");
                }
                i = z.end;
                start = i;
                continue;
            }
            // a name, function or number: skip the whole word
            while i < b.len() && (ident(b[i]) || b[i] == b'$') {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out.push_str(&f[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::shift;

    #[test]
    fn shifting() {
        assert_eq!(shift("A1*2", 1, 0), "A2*2");
        assert_eq!(shift("SUM($A$1:A1)", 2, 1), "SUM($A$1:B3)");
        assert_eq!(shift("Sheet2!B$3+'My Sheet'!$C4", 1, 1), "Sheet2!C$3+'My Sheet'!$C5");
        assert_eq!(shift("LOG10(A1)+ATAN2(B1,C1)", 1, 0), "LOG10(A2)+ATAN2(B2,C2)");
        assert_eq!(shift("\"A1\"&A1", 1, 0), "\"A1\"&A2");
        assert_eq!(shift("SUM(A:A)+SUM(1:1)+SUM($B:B)", 1, 1), "SUM(B:B)+SUM(2:2)+SUM($B:C)");
        assert_eq!(shift("A1", -1, 0), "#REF!");
        assert_eq!(shift("XFD1+1E5+ABCD1+TAX2023+TAXES1", 0, 1), "#REF!+1E5+ABCD1+TAY2023+TAXES1");
        assert_eq!(shift("Table1[[#This Row],[A1]]+A1", 1, 0), "Table1[[#This Row],[A1]]+A2");
        assert_eq!(shift("IF(A1>0,\"x\"\"A1\",B1)", 1, 0), "IF(A2>0,\"x\"\"A1\",B2)");
        assert_eq!(shift("_xlfn.CONCAT(A1,B1)", 0, 1), "_xlfn.CONCAT(B1,C1)");
        assert_eq!(shift("3.5+A1", 1, 0), "3.5+A2");
    }
}
