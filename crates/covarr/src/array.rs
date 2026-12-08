//! The covering array value type and its plain-text certificate format.
//!
//! Certificate format (`.ca`), whitespace separated, `#` starts a comment:
//!
//! ```text
//! # any comments
//! ca <N> <t> <k> <v>              uniform alphabet v
//! ca <N> <t> levels <v1> .. <vk>  mixed alphabets
//! <N lines of k symbols, each 0 <= x < v_i>
//! ```
//!
//! The first non-comment line is the header. The format is deliberately
//! trivial so that an independent checker (`tools/verify_ca.py`) can be
//! written in a few lines.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

/// A symbol (value index) of one column.
pub type Sym = u16;

/// An `N x k` array with per-column alphabet sizes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Array {
    levels: Vec<u16>,
    cells: Vec<Sym>,
}

/// Errors from parsing a certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

impl core::fmt::Display for ParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Array {
    /// Empty array (0 rows) over the given alphabets.
    pub fn new(levels: Vec<u16>) -> Self {
        assert!(levels.iter().all(|&v| v >= 1), "every column needs at least one symbol");
        Array { levels, cells: Vec::new() }
    }

    /// Builds an array from rows. Panics if a row has the wrong length or a symbol is out of range.
    pub fn from_rows(levels: Vec<u16>, rows: &[Vec<Sym>]) -> Self {
        let mut a = Array::new(levels);
        for r in rows {
            a.push_row(r);
        }
        a
    }

    /// Uniform alphabet constructor.
    pub fn uniform(k: usize, v: u16) -> Self {
        Array::new(alloc::vec![v; k])
    }

    /// Number of rows `N`.
    #[inline]
    pub fn rows(&self) -> usize {
        if self.levels.is_empty() { 0 } else { self.cells.len() / self.levels.len() }
    }

    /// Number of columns `k`.
    #[inline]
    pub fn cols(&self) -> usize {
        self.levels.len()
    }

    /// Alphabet size of every column.
    #[inline]
    pub fn levels(&self) -> &[u16] {
        &self.levels
    }

    /// `Some(v)` if every column has the same alphabet size `v`.
    pub fn uniform_level(&self) -> Option<u16> {
        let v = *self.levels.first()?;
        self.levels.iter().all(|&x| x == v).then_some(v)
    }

    /// Row `r` as a slice.
    #[inline]
    pub fn row(&self, r: usize) -> &[Sym] {
        let k = self.cols();
        &self.cells[r * k..(r + 1) * k]
    }

    /// Mutable row `r`.
    #[inline]
    pub fn row_mut(&mut self, r: usize) -> &mut [Sym] {
        let k = self.cols();
        &mut self.cells[r * k..(r + 1) * k]
    }

    /// Cell `(r, c)`.
    #[inline]
    pub fn get(&self, r: usize, c: usize) -> Sym {
        self.cells[r * self.levels.len() + c]
    }

    /// Sets cell `(r, c)`.
    #[inline]
    pub fn set(&mut self, r: usize, c: usize, x: Sym) {
        debug_assert!(x < self.levels[c]);
        let k = self.levels.len();
        self.cells[r * k + c] = x;
    }

    /// Flat row-major cells.
    pub fn cells(&self) -> &[Sym] {
        &self.cells
    }

    /// Appends a row.
    pub fn push_row(&mut self, row: &[Sym]) {
        assert_eq!(row.len(), self.cols(), "row length");
        for (c, &x) in row.iter().enumerate() {
            assert!(x < self.levels[c], "symbol {x} out of range in column {c}");
        }
        self.cells.extend_from_slice(row);
    }

    /// Removes row `r` (order of the other rows is kept).
    pub fn remove_row(&mut self, r: usize) {
        let k = self.cols();
        self.cells.drain(r * k..(r + 1) * k);
    }

    /// Keeps only the first `k` columns.
    pub fn truncate_cols(&self, k: usize) -> Array {
        let mut out = Array::new(self.levels[..k].to_vec());
        for r in 0..self.rows() {
            out.push_row(&self.row(r)[..k]);
        }
        out
    }

    /// Selects the given columns (in order).
    pub fn select_cols(&self, cols: &[usize]) -> Array {
        let mut out = Array::new(cols.iter().map(|&c| self.levels[c]).collect());
        let mut buf = Vec::with_capacity(cols.len());
        for r in 0..self.rows() {
            buf.clear();
            buf.extend(cols.iter().map(|&c| self.get(r, c)));
            out.push_row(&buf);
        }
        out
    }

    /// Maps every column onto a smaller alphabet (`x -> x mod v'`). Any
    /// surjective symbol map keeps the covering property, so a CA over `v`
    /// symbols becomes a CA over `v' <= v` symbols with the same `N`.
    pub fn fuse(&self, new_levels: &[u16]) -> Array {
        assert_eq!(new_levels.len(), self.cols());
        let mut out = Array::new(new_levels.to_vec());
        let mut buf = alloc::vec![0; self.cols()];
        for r in 0..self.rows() {
            for c in 0..self.cols() {
                assert!(new_levels[c] <= self.levels[c] && new_levels[c] >= 1);
                buf[c] = self.get(r, c) % new_levels[c];
            }
            out.push_row(&buf);
        }
        out
    }

    /// Vertical concatenation (same alphabets).
    pub fn stack(&self, other: &Array) -> Array {
        assert_eq!(self.levels, other.levels);
        let mut out = self.clone();
        out.cells.extend_from_slice(&other.cells);
        out
    }

    /// Writes the certificate text. `comments` lines are emitted with `# `.
    pub fn to_certificate(&self, t: usize, comments: &[String]) -> String {
        let mut s = String::new();
        for c in comments {
            for line in c.lines() {
                let _ = writeln!(s, "# {line}");
            }
        }
        match self.uniform_level() {
            Some(v) => {
                let _ = writeln!(s, "ca {} {} {} {}", self.rows(), t, self.cols(), v);
            }
            None => {
                let _ = write!(s, "ca {} {} levels", self.rows(), t);
                for v in &self.levels {
                    let _ = write!(s, " {v}");
                }
                s.push('\n');
            }
        }
        let wide = self.levels.iter().any(|&v| v > 10);
        for r in 0..self.rows() {
            for (c, x) in self.row(r).iter().enumerate() {
                if wide && c > 0 {
                    s.push(' ');
                }
                if wide {
                    let _ = write!(s, "{x}");
                } else {
                    s.push((b'0' + *x as u8) as char);
                }
            }
            s.push('\n');
        }
        s
    }

    /// Parses a certificate; returns the array and the claimed strength `t`.
    pub fn parse_certificate(text: &str) -> Result<(Array, usize), ParseError> {
        let mut lines = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty());
        let header = lines.next().ok_or_else(|| ParseError("empty certificate".into()))?;
        let toks: Vec<&str> = header.split_whitespace().collect();
        let num = |s: &str| -> Result<usize, ParseError> { s.parse::<usize>().map_err(|_| ParseError(alloc::format!("bad number `{s}` in header"))) };
        if toks.first() != Some(&"ca") || toks.len() < 4 {
            return Err(ParseError("header must be `ca N t k v` or `ca N t levels v1 .. vk`".into()));
        }
        let n = num(toks[1])?;
        let t = num(toks[2])?;
        let levels: Vec<u16> = if toks[3] == "levels" {
            toks[4..].iter().map(|s| num(s).map(|x| x as u16)).collect::<Result<_, _>>()?
        } else {
            if toks.len() != 5 {
                return Err(ParseError("header must be `ca N t k v`".into()));
            }
            let k = num(toks[3])?;
            let v = num(toks[4])?;
            alloc::vec![v as u16; k]
        };
        if levels.contains(&0) {
            return Err(ParseError("alphabet size 0".into()));
        }
        let k = levels.len();
        let mut a = Array::new(levels);
        let mut row = Vec::with_capacity(k);
        for (i, line) in lines.enumerate() {
            row.clear();
            let compact = !line.contains(char::is_whitespace) && line.len() == k && line.bytes().all(|b| b.is_ascii_digit());
            if compact {
                row.extend(line.bytes().map(|b| (b - b'0') as Sym));
            } else {
                for tok in line.split_whitespace() {
                    row.push(tok.parse::<Sym>().map_err(|_| ParseError(alloc::format!("row {}: bad symbol `{tok}`", i + 1)))?);
                }
            }
            if row.len() != k {
                return Err(ParseError(alloc::format!("row {}: expected {k} symbols, got {}", i + 1, row.len())));
            }
            for (c, &x) in row.iter().enumerate() {
                if x >= a.levels[c] {
                    return Err(ParseError(alloc::format!("row {}: symbol {x} out of range in column {c}", i + 1)));
                }
            }
            a.cells.extend_from_slice(&row);
        }
        if a.rows() != n {
            return Err(ParseError(alloc::format!("header says {n} rows, found {}", a.rows())));
        }
        Ok((a, t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    #[test]
    fn certificate_round_trip() {
        let a = Array::from_rows(vec![2, 3, 12], &[vec![0, 1, 11], vec![1, 2, 0]]);
        let s = a.to_certificate(2, &["hello".into()]);
        let (b, t) = Array::parse_certificate(&s).unwrap();
        assert_eq!(t, 2);
        assert_eq!(a, b);
        let u = Array::from_rows(vec![3, 3], &[vec![0, 1], vec![2, 2]]);
        let s = u.to_certificate(2, &[]);
        assert!(s.contains("ca 2 2 2 3\n01\n22\n"));
        assert_eq!(Array::parse_certificate(&s).unwrap().0, u);
    }
}
