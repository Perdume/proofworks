//! DIMACS CNF and WCNF.
//!
//! Reading accepts what real files contain: comments (`c ...`) anywhere, clauses spread over
//! lines or several per line, CRLF, and SATLIB's `%` end marker. It rejects what would hide a
//! generator bug or exhaust memory: a missing or malformed `p` line, a literal past the
//! declared variable count, a variable count past [`MAX_VAR`](crate::MAX_VAR), a clause
//! without its closing `0`. Header counts are never trusted for allocation.
//!
//! WCNF comes in two shapes, both read by [`parse_wcnf`]:
//! - the 2022 MaxSAT Evaluation format without a `p` line: `h 1 -2 0` is hard, `5 1 2 0` is
//!   soft with weight 5;
//! - the older `p wcnf VARS CLAUSES TOP` format where every clause starts with its weight and
//!   a weight of at least `TOP` means hard.
//!
//! A plain `p cnf` file read as WCNF makes every clause soft with weight 1 (unweighted MaxSAT).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::cnf::{Cnf, Wcnf};
use crate::lit::{Lit, MAX_VAR, Var};
use crate::proof::push_int;

/// Where and why parsing failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// 1-based line.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for ParseError {}

fn err(line: usize, message: impl Into<String>) -> ParseError {
    ParseError { line, message: message.into() }
}

/// Tokens of one line, comments removed.
struct Lines<'a> {
    bytes: &'a [u8],
    pos: usize,
    line: usize,
}

impl<'a> Lines<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Lines { bytes, pos: 0, line: 0 }
    }
    /// The next line (without the newline), or `None` at the end.
    fn next_line(&mut self) -> Option<&'a [u8]> {
        if self.pos >= self.bytes.len() {
            return None;
        }
        let start = self.pos;
        let end = self.bytes[start..].iter().position(|&b| b == b'\n').map_or(self.bytes.len(), |k| start + k);
        self.pos = end + 1;
        self.line += 1;
        let mut l = &self.bytes[start..end];
        if l.last() == Some(&b'\r') {
            l = &l[..l.len() - 1];
        }
        Some(l)
    }
}

fn tokens(line: &[u8]) -> impl Iterator<Item = &[u8]> {
    line.split(|b| b.is_ascii_whitespace()).filter(|t| !t.is_empty())
}

fn first_token(line: &[u8]) -> Option<&[u8]> {
    tokens(line).next()
}

fn parse_u64(t: &[u8]) -> Option<u64> {
    if t.is_empty() || t.len() > 20 || !t.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut v: u64 = 0;
    for &b in t {
        v = v.checked_mul(10)?.checked_add((b - b'0') as u64)?;
    }
    Some(v)
}

fn parse_i64(t: &[u8]) -> Option<i64> {
    match t.first() {
        Some(b'-') => parse_u64(&t[1..]).and_then(|v| i64::try_from(v).ok()).map(|v| -v),
        Some(b'+') => parse_u64(&t[1..]).and_then(|v| i64::try_from(v).ok()),
        _ => parse_u64(t).and_then(|v| i64::try_from(v).ok()),
    }
}

fn lit_of(t: &[u8], nvars: Option<u32>, line: usize) -> Result<Option<Lit>, ParseError> {
    let n = parse_i64(t).ok_or_else(|| err(line, alloc::format!("not a literal: {:?}", String::from_utf8_lossy(t))))?;
    if n == 0 {
        return Ok(None);
    }
    let v = n.unsigned_abs();
    if v > MAX_VAR as u64 {
        return Err(err(line, alloc::format!("literal {n} is past the largest supported variable {MAX_VAR}")));
    }
    if let Some(nv) = nvars {
        if v > nv as u64 {
            return Err(err(line, alloc::format!("literal {n} is past the {nv} variables declared")));
        }
    }
    Ok(Some(Var(v as u32 - 1).lit(n > 0)))
}

/// What the header said, for callers that want to warn about mismatches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// Declared variables.
    pub vars: u32,
    /// Declared clauses (`None` for the 2022 WCNF format, which has no header).
    pub clauses: Option<u64>,
    /// Declared hard weight (old WCNF only).
    pub top: Option<u64>,
}

fn parse_header(l: &[u8], line: usize, kinds: &[&str]) -> Result<(String, Header), ParseError> {
    let t: Vec<&[u8]> = tokens(l).collect();
    if t.len() < 4 || t[0] != b"p" {
        return Err(err(line, "malformed problem line (expected `p cnf VARS CLAUSES`)"));
    }
    let kind = String::from_utf8_lossy(t[1]).into_owned();
    if !kinds.contains(&kind.as_str()) {
        return Err(err(line, alloc::format!("problem type {kind:?} is not one of {kinds:?}")));
    }
    let vars = parse_u64(t[2]).ok_or_else(|| err(line, "variable count is not a number"))?;
    if vars > MAX_VAR as u64 {
        return Err(err(line, alloc::format!("{vars} variables declared, at most {MAX_VAR} supported")));
    }
    let clauses = parse_u64(t[3]).ok_or_else(|| err(line, "clause count is not a number"))?;
    let top = if kind == "wcnf" {
        match t.get(4) {
            Some(x) => Some(parse_u64(x).ok_or_else(|| err(line, "top weight is not a number"))?),
            None => None,
        }
    } else {
        None
    };
    if t.len() > 4 + (kind == "wcnf") as usize {
        return Err(err(line, "extra fields on the problem line"));
    }
    Ok((kind, Header { vars: vars as u32, clauses: Some(clauses), top }))
}

/// Parse DIMACS CNF.
pub fn parse_cnf(bytes: &[u8]) -> Result<Cnf, ParseError> {
    parse_cnf_with_header(bytes).map(|(c, _)| c)
}

/// Parse DIMACS CNF and also return the header.
pub fn parse_cnf_with_header(bytes: &[u8]) -> Result<(Cnf, Header), ParseError> {
    let mut lines = Lines::new(bytes);
    let mut header = None;
    let mut cnf = Cnf::new();
    let mut clause: Vec<Lit> = Vec::new();
    while let Some(l) = lines.next_line() {
        let line = lines.line;
        match first_token(l) {
            None => continue,
            Some(t) if t.starts_with(b"c") => continue,
            Some(b"%") => break,
            Some(b"p") => {
                if header.is_some() {
                    return Err(err(line, "second problem line"));
                }
                let (_, h) = parse_header(l, line, &["cnf"])?;
                cnf.reserve_vars(h.vars);
                header = Some(h);
            }
            Some(_) => {
                let Some(h) = header else { return Err(err(line, "clause before the problem line")) };
                for t in tokens(l) {
                    match lit_of(t, Some(h.vars), line)? {
                        None => {
                            cnf.push(&clause);
                            clause.clear();
                        }
                        Some(x) => clause.push(x),
                    }
                }
            }
        }
    }
    let Some(h) = header else { return Err(err(lines.line.max(1), "no problem line (`p cnf VARS CLAUSES`)")) };
    if !clause.is_empty() {
        return Err(err(lines.line, "last clause has no closing 0"));
    }
    Ok((cnf, h))
}

/// Parse WCNF (either format) or CNF (every clause soft with weight 1).
pub fn parse_wcnf(bytes: &[u8]) -> Result<Wcnf, ParseError> {
    parse_wcnf_with_header(bytes).map(|(w, _)| w)
}

/// Parse WCNF and also return the header (`vars` is the largest variable seen for the 2022
/// format).
pub fn parse_wcnf_with_header(bytes: &[u8]) -> Result<(Wcnf, Header), ParseError> {
    let mut lines = Lines::new(bytes);
    let mut w = Wcnf::new();
    let mut header: Option<(String, Header)> = None;
    let mut seen_clause = false;
    let mut clause: Vec<Lit> = Vec::new();
    // Weight of the clause being read: None = hard, Some(w) = soft.
    let mut weight: Option<Option<u64>> = None;
    while let Some(l) = lines.next_line() {
        let line = lines.line;
        match first_token(l) {
            None => continue,
            Some(t) if t.starts_with(b"c") => continue,
            Some(b"%") => break,
            Some(b"p") => {
                if header.is_some() || seen_clause {
                    return Err(err(line, "problem line after clauses or a second problem line"));
                }
                let (kind, h) = parse_header(l, line, &["cnf", "wcnf"])?;
                w.hard.reserve_vars(h.vars);
                header = Some((kind, h));
            }
            Some(_) => {
                seen_clause = true;
                let nvars = header.as_ref().map(|(_, h)| h.vars);
                let old = header.as_ref().map(|(k, h)| (k == "wcnf", h.top));
                for t in tokens(l) {
                    if weight.is_none() {
                        // Start of a clause: its weight.
                        weight = Some(match old {
                            Some((false, _)) => {
                                // Plain CNF: this token is already a literal.
                                match lit_of(t, nvars, line)? {
                                    None => {
                                        w.add_soft(&[], 1);
                                        continue;
                                    }
                                    Some(x) => clause.push(x),
                                }
                                Some(1)
                            }
                            Some((true, top)) => {
                                let wt = parse_u64(t).ok_or_else(|| err(line, "clause weight is not a number"))?;
                                match top {
                                    Some(top) if wt >= top => None,
                                    _ => Some(wt),
                                }
                            }
                            None => {
                                if t == b"h" {
                                    None
                                } else {
                                    let wt = parse_u64(t)
                                        .ok_or_else(|| err(line, "clause must start with `h` or a weight"))?;
                                    if wt == 0 {
                                        return Err(err(line, "soft clause weight 0"));
                                    }
                                    Some(wt)
                                }
                            }
                        });
                        continue;
                    }
                    match lit_of(t, nvars, line)? {
                        None => {
                            match weight.take().unwrap() {
                                None => w.add_hard(&clause),
                                Some(wt) => w.add_soft(&clause, wt),
                            }
                            clause.clear();
                        }
                        Some(x) => clause.push(x),
                    }
                }
            }
        }
    }
    if weight.is_some() {
        return Err(err(lines.line, "last clause has no closing 0"));
    }
    let h = match header {
        Some((_, h)) => h,
        None => Header { vars: w.num_vars(), clauses: None, top: None },
    };
    w.hard.reserve_vars(h.vars);
    Ok((w, h))
}

fn push_clause(out: &mut Vec<u8>, c: &[Lit]) {
    for l in c {
        push_int(out, l.to_dimacs() as i64);
        out.push(b' ');
    }
    out.extend_from_slice(b"0\n");
}

/// Write DIMACS CNF.
pub fn write_cnf(cnf: &Cnf) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"p cnf ");
    push_int(&mut out, cnf.num_vars() as i64);
    out.push(b' ');
    push_int(&mut out, cnf.len() as i64);
    out.push(b'\n');
    for c in cnf.clauses() {
        push_clause(&mut out, c);
    }
    out
}

/// Write WCNF in the 2022 format (`h` for hard clauses, the weight first for soft ones).
pub fn write_wcnf(w: &Wcnf) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"c satkit wcnf: ");
    push_int(&mut out, w.num_vars() as i64);
    out.extend_from_slice(b" variables, ");
    push_int(&mut out, w.hard.len() as i64);
    out.extend_from_slice(b" hard, ");
    push_int(&mut out, w.soft.len() as i64);
    out.extend_from_slice(b" soft\n");
    for c in w.hard.clauses() {
        out.extend_from_slice(b"h ");
        push_clause(&mut out, c);
    }
    for (i, c) in w.soft.clauses().enumerate() {
        push_int(&mut out, w.weights[i] as i64);
        out.push(b' ');
        push_clause(&mut out, c);
    }
    out
}

/// Model lines in competition format: `v 1 -2 3 ... 0`, wrapped at about 78 columns.
pub fn write_model(model: &[bool]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut col = 0;
    let mut line = Vec::new();
    for (i, &b) in model.iter().enumerate() {
        line.clear();
        push_int(&mut line, if b { i as i64 + 1 } else { -(i as i64 + 1) });
        if col == 0 {
            out.extend_from_slice(b"v");
            col = 1;
        }
        out.push(b' ');
        out.extend_from_slice(&line);
        col += 1 + line.len();
        if col > 70 {
            out.push(b'\n');
            col = 0;
        }
    }
    if col == 0 {
        out.extend_from_slice(b"v");
    }
    out.extend_from_slice(b" 0\n");
    out
}

/// Parse model lines (`v ...`, or bare literals) into values for variables `0..nvars`.
/// Variables not mentioned are `None`.
pub fn parse_model(bytes: &[u8], nvars: u32) -> Result<Vec<Option<bool>>, ParseError> {
    let mut m = alloc::vec![None; nvars as usize];
    let mut lines = Lines::new(bytes);
    while let Some(l) = lines.next_line() {
        let line = lines.line;
        let mut it = tokens(l).peekable();
        match it.peek() {
            None => continue,
            Some(t) if *t == b"v" => {
                it.next();
            }
            Some(t) if t.first().is_some_and(|b| b.is_ascii_digit() || *b == b'-') => {}
            Some(_) => continue, // s / o / c lines
        }
        for t in it {
            if let Some(x) = lit_of(t, Some(nvars), line)? {
                m[x.var().index()] = Some(x.is_positive());
            }
        }
    }
    Ok(m)
}
