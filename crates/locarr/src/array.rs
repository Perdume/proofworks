//! Arrays, problem specifications and the text formats (`.la` certificates, CSV, JSON).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// What an array must separate: `(d, t)`-locating, or `(d̄, t)`-locating when `bar` is set.
///
/// * `(d, t)`: any two distinct sets of exactly `d` interactions of strength `t` appear
///   in different sets of rows;
/// * `(d̄, t)`: the same for sets of at most `d` interactions. With `d = 1` this means the
///   array is a covering array (every interaction appears) whose interactions all have
///   different row sets: a single failing interaction is named by the failing rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    /// Number of faulty interactions to tell apart (1 or 2).
    pub d: usize,
    /// Interaction strength.
    pub t: usize,
    /// `d̄` (sets of size at most `d`) instead of exactly `d`.
    pub bar: bool,
}

impl Spec {
    /// The usual testing target: one faulty pairwise interaction, `(1̄, 2)`.
    pub const PAIRWISE: Spec = Spec { d: 1, t: 2, bar: true };

    /// `(1bar,2)` style name.
    pub fn name(&self) -> String {
        format!("({}{},{})", self.d, if self.bar { "bar" } else { "" }, self.t)
    }
}

/// An `N x k` array over mixed alphabets: column `c` takes symbols `0..levels[c]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Array {
    /// Number of rows (tests).
    pub rows: usize,
    /// Number of symbols of each column (2..=255).
    pub levels: Vec<u8>,
    /// Row-major symbols, `rows * levels.len()` entries.
    pub data: Vec<u8>,
}

impl Array {
    /// All-zero array.
    pub fn zeros(rows: usize, levels: &[u8]) -> Array {
        Array { rows, levels: levels.to_vec(), data: alloc::vec![0; rows * levels.len()] }
    }

    /// Number of columns.
    pub fn k(&self) -> usize {
        self.levels.len()
    }

    /// Symbol in row `r`, column `c`.
    #[inline]
    pub fn get(&self, r: usize, c: usize) -> u8 {
        self.data[r * self.levels.len() + c]
    }

    /// Row `r` as a slice.
    pub fn row(&self, r: usize) -> &[u8] {
        let k = self.levels.len();
        &self.data[r * k..(r + 1) * k]
    }

    /// Checks shape and symbol ranges.
    pub fn validate(&self) -> Result<(), String> {
        if self.levels.is_empty() {
            return Err("no columns".to_string());
        }
        if self.levels.iter().any(|&v| v < 2) {
            return Err("every column needs at least 2 symbols".to_string());
        }
        if self.data.len() != self.rows * self.levels.len() {
            return Err("data length does not match rows x columns".to_string());
        }
        for r in 0..self.rows {
            for c in 0..self.k() {
                if self.get(r, c) >= self.levels[c] {
                    return Err(format!("row {} column {}: symbol {} out of range 0..{}", r + 1, c + 1, self.get(r, c), self.levels[c]));
                }
            }
        }
        Ok(())
    }
}

/// Names and symbol labels of the columns, for CSV and JSON output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Factors {
    /// Column names.
    pub names: Vec<String>,
    /// Labels of each column's symbols (`labels[c].len() == levels[c]`).
    pub labels: Vec<Vec<String>>,
}

impl Factors {
    /// Default names `f1, f2, ...` and labels `0, 1, ...`.
    pub fn plain(levels: &[u8]) -> Factors {
        Factors {
            names: (0..levels.len()).map(|c| format!("f{}", c + 1)).collect(),
            labels: levels.iter().map(|&v| (0..v).map(|s| s.to_string()).collect()).collect(),
        }
    }

    /// Number of symbols of each column.
    pub fn levels(&self) -> Vec<u8> {
        self.labels.iter().map(|l| l.len() as u8).collect()
    }

    /// Parses `a=3,b=2,os=linux|mac|win`: a count of symbols, or `|`-separated labels.
    pub fn parse(spec: &str) -> Result<Factors, String> {
        let mut names = Vec::new();
        let mut labels = Vec::new();
        for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (name, val) = part.split_once('=').ok_or_else(|| format!("factor '{part}': expected name=COUNT or name=a|b|c"))?;
            let name = name.trim();
            if name.is_empty() {
                return Err(format!("factor '{part}': empty name"));
            }
            if names.iter().any(|n: &String| n == name) {
                return Err(format!("factor '{name}' given twice"));
            }
            let lab: Vec<String> = if val.contains('|') {
                val.split('|').map(|s| s.trim().to_string()).collect()
            } else {
                let v: usize = val.trim().parse().map_err(|_| format!("factor '{name}': '{val}' is not a count"))?;
                (0..v).map(|s| s.to_string()).collect()
            };
            if lab.len() < 2 || lab.len() > 255 {
                return Err(format!("factor '{name}': needs 2..=255 values, got {}", lab.len()));
            }
            for (i, a) in lab.iter().enumerate() {
                if a.is_empty() || lab[..i].contains(a) {
                    return Err(format!("factor '{name}': empty or repeated value '{a}'"));
                }
            }
            names.push(name.to_string());
            labels.push(lab);
        }
        if names.is_empty() {
            return Err("no factors".to_string());
        }
        Ok(Factors { names, labels })
    }
}

/// Parses `2^13 3^2 4` or `2,2,3`: a list of symbol counts, with `v^n` for `n` columns of `v`.
pub fn parse_levels(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for tok in s.split(|ch: char| ch == ',' || ch.is_whitespace()).filter(|t| !t.is_empty()) {
        let (v, n) = match tok.split_once('^') {
            Some((v, n)) => (v, n.parse::<usize>().map_err(|_| format!("bad repeat in '{tok}'"))?),
            None => (tok, 1),
        };
        let v: u8 = v.parse().map_err(|_| format!("bad symbol count in '{tok}'"))?;
        if v < 2 {
            return Err(format!("'{tok}': a column needs at least 2 symbols"));
        }
        if n > 100_000 {
            return Err(format!("'{tok}': too many columns"));
        }
        out.extend(core::iter::repeat_n(v, n));
    }
    if out.is_empty() {
        return Err("no columns".to_string());
    }
    Ok(out)
}

/// `2^13 3^2`-style summary of a level list.
pub fn levels_name(levels: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < levels.len() {
        let mut j = i;
        while j < levels.len() && levels[j] == levels[i] {
            j += 1;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        if j - i == 1 { out.push_str(&format!("{}", levels[i])) } else { out.push_str(&format!("{}^{}", levels[i], j - i)) }
        i = j;
    }
    out
}

/// Writes the `.la` certificate format read by `locarr verify` and `tools/verify_la.py`:
///
/// ```text
/// # comment lines
/// la <N> <k> <d> <t> [bar]
/// levels <v1> ... <vk>
/// <N lines of k symbols>
/// ```
pub fn to_la(a: &Array, spec: &Spec, comments: &[String]) -> String {
    let mut s = String::new();
    for c in comments {
        for line in c.lines() {
            s.push_str("# ");
            s.push_str(line);
            s.push('\n');
        }
    }
    s.push_str(&format!("la {} {} {} {}{}\n", a.rows, a.k(), spec.d, spec.t, if spec.bar { " bar" } else { "" }));
    s.push_str("levels");
    for v in &a.levels {
        s.push_str(&format!(" {v}"));
    }
    s.push('\n');
    for r in 0..a.rows {
        let row: Vec<String> = a.row(r).iter().map(|x| x.to_string()).collect();
        s.push_str(&row.join(" "));
        s.push('\n');
    }
    s
}

/// Reads the `.la` format (see [`to_la`]).
pub fn parse_la(text: &str) -> Result<(Array, Spec), String> {
    let mut hdr: Option<(usize, usize, Spec)> = None;
    let mut levels: Option<Vec<u8>> = None;
    let mut data = Vec::new();
    let mut rows = 0;
    for (ln, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let w: Vec<&str> = line.split_whitespace().collect();
        if w[0] == "la" {
            if hdr.is_some() {
                return Err(format!("line {}: second header", ln + 1));
            }
            if w.len() < 5 {
                return Err(format!("line {}: expected 'la N k d t [bar]'", ln + 1));
            }
            let num = |i: usize| w[i].parse::<usize>().map_err(|_| format!("line {}: '{}' is not a number", ln + 1, w[i]));
            let (n, k, d, t) = (num(1)?, num(2)?, num(3)?, num(4)?);
            let mut bar = false;
            let mut v = 2u8;
            for extra in &w[5..] {
                if *extra == "bar" {
                    bar = true;
                } else if let Some(x) = extra.strip_prefix("v=") {
                    v = x.parse().map_err(|_| format!("line {}: bad '{extra}'", ln + 1))?;
                } else {
                    return Err(format!("line {}: unknown header word '{extra}'", ln + 1));
                }
            }
            if levels.is_none() {
                levels = Some(alloc::vec![v; k]);
            }
            hdr = Some((n, k, Spec { d, t, bar }));
            continue;
        }
        let Some((_, k, _)) = hdr else {
            return Err(format!("line {}: data before the 'la' header", ln + 1));
        };
        if w[0] == "levels" {
            let lv: Result<Vec<u8>, _> = w[1..].iter().map(|x| x.parse::<u8>()).collect();
            let lv = lv.map_err(|_| format!("line {}: bad levels", ln + 1))?;
            if lv.len() != k {
                return Err(format!("line {}: {} levels for {} columns", ln + 1, lv.len(), k));
            }
            levels = Some(lv);
            continue;
        }
        if w[0] == "names" {
            continue;
        }
        if w.len() != k {
            return Err(format!("line {}: {} symbols, expected {}", ln + 1, w.len(), k));
        }
        for x in &w {
            data.push(x.parse::<u8>().map_err(|_| format!("line {}: '{x}' is not a symbol", ln + 1))?);
        }
        rows += 1;
    }
    let (n, _k, spec) = hdr.ok_or("no 'la' header")?;
    if rows != n {
        return Err(format!("header says {n} rows, file has {rows}"));
    }
    let a = Array { rows, levels: levels.unwrap_or_default(), data };
    a.validate()?;
    Ok((a, spec))
}

/// CSV with a header line of factor names and one test per line (labels as values).
pub fn to_csv(a: &Array, f: &Factors) -> String {
    let mut s = f.names.iter().map(|n| csv_field(n)).collect::<Vec<_>>().join(",");
    s.push('\n');
    for r in 0..a.rows {
        let row: Vec<String> = (0..a.k()).map(|c| csv_field(&f.labels[c][a.get(r, c) as usize])).collect();
        s.push_str(&row.join(","));
        s.push('\n');
    }
    s
}

fn csv_field(x: &str) -> String {
    if x.contains([',', '"', '\n', '\r']) { format!("\"{}\"", x.replace('"', "\"\"")) } else { x.to_string() }
}

/// Splits one CSV line (RFC 4180 quoting, no embedded newlines).
pub fn csv_split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if q {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    q = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' {
            q = true;
        } else if ch == ',' {
            out.push(core::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).collect()
}

/// Reads a CSV test table (header line of names). Without `factors`, each column's
/// symbols are the labels seen, in order of first appearance; a value that never
/// appears is then invisible, so pass `factors` to check against a model.
pub fn parse_csv(text: &str, factors: Option<&Factors>) -> Result<(Array, Factors), String> {
    let mut lines = text.lines().map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty());
    let head = csv_split(lines.next().ok_or("empty CSV")?);
    let k = head.len();
    let mut f = match factors {
        Some(f) => {
            if f.names != head {
                return Err(format!("CSV header {:?} does not match the factors {:?}", head, f.names));
            }
            f.clone()
        }
        None => Factors { names: head.clone(), labels: alloc::vec![Vec::new(); k] },
    };
    let fixed = factors.is_some();
    let mut data = Vec::new();
    let mut rows = 0;
    for (i, line) in lines.enumerate() {
        let cells = csv_split(line);
        if cells.len() != k {
            return Err(format!("CSV line {}: {} fields, expected {k}", i + 2, cells.len()));
        }
        for (c, cell) in cells.iter().enumerate() {
            let pos = f.labels[c].iter().position(|l| l == cell);
            let s = match pos {
                Some(p) => p,
                None if !fixed => {
                    f.labels[c].push(cell.clone());
                    f.labels[c].len() - 1
                }
                None => return Err(format!("CSV line {}: '{}' is not a value of {}", i + 2, cell, f.names[c])),
            };
            if s > 254 {
                return Err(format!("column {}: more than 255 values", f.names[c]));
            }
            data.push(s as u8);
        }
        rows += 1;
    }
    for (c, l) in f.labels.iter().enumerate() {
        if l.len() < 2 {
            return Err(format!("column {} has fewer than 2 values", f.names[c]));
        }
    }
    let a = Array { rows, levels: f.levels(), data };
    Ok((a, f))
}

/// JSON string literal.
pub fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The array as one JSON object: spec, factors and rows of labels.
pub fn to_json(a: &Array, spec: &Spec, f: &Factors) -> String {
    let mut s = format!("{{\"rows\":{},\"columns\":{},\"d\":{},\"t\":{},\"bar\":{},\"factors\":[", a.rows, a.k(), spec.d, spec.t, spec.bar);
    for c in 0..a.k() {
        if c > 0 {
            s.push(',');
        }
        let labs: Vec<String> = f.labels[c].iter().map(|l| json_str(l)).collect();
        s.push_str(&format!("{{\"name\":{},\"values\":[{}]}}", json_str(&f.names[c]), labs.join(",")));
    }
    s.push_str("],\"tests\":[");
    for r in 0..a.rows {
        if r > 0 {
            s.push(',');
        }
        let row: Vec<String> = (0..a.k()).map(|c| json_str(&f.labels[c][a.get(r, c) as usize])).collect();
        s.push('[');
        s.push_str(&row.join(","));
        s.push(']');
    }
    s.push_str("]}");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_round_trip() {
        let a = Array { rows: 2, levels: alloc::vec![2, 3], data: alloc::vec![0, 2, 1, 0] };
        let spec = Spec::PAIRWISE;
        let text = to_la(&a, &spec, &["hello".to_string()]);
        let (b, s2) = parse_la(&text).unwrap();
        assert_eq!(a, b);
        assert_eq!(spec, s2);
    }

    #[test]
    fn levels_parse() {
        assert_eq!(parse_levels("2^3 3").unwrap(), alloc::vec![2, 2, 2, 3]);
        assert_eq!(parse_levels("2,4").unwrap(), alloc::vec![2, 4]);
        assert!(parse_levels("1").is_err());
        assert_eq!(levels_name(&[2, 2, 2, 3]), "2^3 3");
    }

    #[test]
    fn factors_and_csv() {
        let f = Factors::parse("os=linux|mac|\"win\",b=2").unwrap();
        assert_eq!(f.levels(), alloc::vec![3, 2]);
        let a = Array { rows: 2, levels: f.levels(), data: alloc::vec![2, 1, 0, 0] };
        let csv = to_csv(&a, &f);
        let (b, g) = parse_csv(&csv, Some(&f)).unwrap();
        assert_eq!(a, b);
        assert_eq!(f, g);
        assert_eq!(csv_split("a,\"b,c\",\"d\"\"e\""), alloc::vec!["a", "b,c", "d\"e"]);
    }
}
