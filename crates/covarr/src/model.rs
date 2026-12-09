//! PICT-compatible model files.
//!
//! ```text
//! # comment
//! Type:   Primary, Logical, Single, Span, Stripe, Mirror, RAID-5
//! Size:   10, 100, 500, 1000, 5000, 10000, 40000
//! FS:     FAT, FAT32, NTFS
//! # aliases, a negative value, a weight
//! Name:   Lab | Laboratory, ~Bad, Prod (10)
//! # reuse another parameter's values
//! Copy:   <Size>
//!
//! # sub-model with a higher strength
//! { Type, Size, FS } @ 3
//!
//! IF [FS] = "FAT" THEN [Size] <= 4096;
//! IF [Type] IN {"Span", "Stripe"} THEN [FS] <> "FAT32" ELSE NOT [Size] > 5000;
//! [Type] <> [Name];
//! IF [Name] LIKE "La*" THEN [FS] = "NTFS";
//! ```
//!
//! Comments are lines that start with `#`; text after a value on the same
//! line is part of the value (parsing warns when a value contains `#`).
//!
//! Semantics follow PICT where they are documented: names and string
//! comparisons are case-insensitive by default; a parameter whose values all
//! parse as numbers compares numerically; at most one negative (`~`) value
//! appears in any row. `AND` binds tighter than `OR` and `NOT` applies to the
//! clause that follows it (use parentheses when in doubt). Weights are
//! accepted and ignored.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::array::{Array, Sym};
use crate::constraint::{Formula, UNSET};
use crate::engine::Problem;

/// One parameter value.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    /// Names (first is printed; the rest are aliases).
    pub names: Vec<String>,
    /// Negative (`~`) value.
    pub negative: bool,
    /// Weight (parsed, unused by the engine).
    pub weight: u32,
    /// Numeric value, if the parameter is numeric.
    pub number: Option<f64>,
}

/// One parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub values: Vec<Value>,
}

/// A parsed model.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub params: Vec<Param>,
    /// Sub-models: parameter indices and strength.
    pub submodels: Vec<(Vec<usize>, usize)>,
    /// Compiled constraints.
    pub constraints: Vec<Formula>,
    /// Source text of each constraint (for messages).
    pub constraint_text: Vec<String>,
    /// Case-sensitive comparisons.
    pub case_sensitive: bool,
    /// (line, message) for constraint text that parses but is almost
    /// certainly a mistake: a value that the parameter does not have.
    pub warnings: Vec<(usize, String)>,
}

/// Parse error with a 1-based line number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError {
    pub line: usize,
    pub msg: String,
}

impl core::fmt::Display for ModelError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}

fn err<T>(line: usize, msg: impl Into<String>) -> Result<T, ModelError> {
    Err(ModelError { line, msg: msg.into() })
}

fn eq_name(a: &str, b: &str, cs: bool) -> bool {
    if cs { a == b } else { a.eq_ignore_ascii_case(b) }
}

fn parse_number(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    s.parse::<f64>().ok().filter(|x| x.is_finite())
}

impl Model {
    /// Parses model text. `separator` is the value separator (PICT `/d:`),
    /// normally `,`.
    pub fn parse(text: &str, separator: char, case_sensitive: bool) -> Result<Model, ModelError> {
        let mut params: Vec<Param> = Vec::new();
        let mut raw_sub: Vec<(usize, Vec<String>, usize)> = Vec::new();
        let mut cons_src = String::new();
        let mut cons_start_line = 0;
        let mut in_constraints = false;
        let mut value_warnings = Vec::new();
        for (ln0, raw) in text.lines().enumerate() {
            let ln = ln0 + 1;
            let line = raw.trim();
            if in_constraints {
                cons_src.push_str(raw);
                cons_src.push('\n');
                continue;
            }
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let upper = line.to_ascii_uppercase();
            if upper.starts_with("IF ")
                || upper.starts_with("IF[")
                || upper.starts_with("IF(")
                || line.starts_with('[')
                || line.starts_with('(')
                || upper.starts_with("NOT ")
            {
                in_constraints = true;
                cons_start_line = ln;
                cons_src.push_str(raw);
                cons_src.push('\n');
                continue;
            }
            if line.starts_with('{') {
                // { A, B, C } @ n
                let close = match line.find('}') {
                    Some(i) => i,
                    None => return err(ln, "sub-model: missing `}`"),
                };
                let names: Vec<String> = line[1..close].split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                let rest = line[close + 1..].trim();
                let order = if let Some(r) = rest.strip_prefix('@') {
                    match r.trim().parse::<usize>() {
                        Ok(n) if n >= 1 => n,
                        _ => return err(ln, "sub-model: bad order after `@`"),
                    }
                } else {
                    return err(ln, "sub-model: expected `@ <order>`");
                };
                raw_sub.push((ln, names, order));
                continue;
            }
            let colon = match line.find(':') {
                Some(i) => i,
                None => return err(ln, "expected `Name: value, value, ...`"),
            };
            let name = line[..colon].trim().to_string();
            if name.is_empty() {
                return err(ln, "empty parameter name");
            }
            if params.iter().any(|p| eq_name(&p.name, &name, case_sensitive)) {
                return err(ln, format!("duplicate parameter `{name}`"));
            }
            let body = line[colon + 1..].trim();
            let mut values: Vec<Value> = Vec::new();
            for item in body.split(separator) {
                let item = item.trim();
                if item.is_empty() {
                    continue;
                }
                if item.starts_with('<') && item.ends_with('>') {
                    let refname = item[1..item.len() - 1].trim();
                    match params.iter().find(|p| eq_name(&p.name, refname, case_sensitive)) {
                        Some(p) => values.extend(p.values.iter().cloned()),
                        None => return err(ln, format!("unknown parameter reference `<{refname}>`")),
                    }
                    continue;
                }
                let mut s = item;
                let mut weight = 1;
                if s.ends_with(')') {
                    if let Some(open) = s.rfind('(') {
                        if let Ok(w) = s[open + 1..s.len() - 1].trim().parse::<u32>() {
                            weight = w;
                            s = s[..open].trim();
                        }
                    }
                }
                let negative = s.starts_with('~');
                if negative {
                    s = s[1..].trim();
                }
                let names: Vec<String> = s.split('|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                if names.is_empty() {
                    return err(ln, "empty value");
                }
                values.push(Value { names, negative, weight, number: None });
            }
            if values.is_empty() {
                return err(ln, format!("parameter `{name}` has no values"));
            }
            if let Some(n) = values.iter().flat_map(|v| &v.names).find(|n| n.contains('#')) {
                value_warnings.push((ln, format!("value \"{n}\" of [{name}] contains `#`: a comment must be on a line of its own")));
            }
            if values.len() > 4096 {
                return err(ln, "too many values (max 4096)");
            }
            for i in 0..values.len() {
                for j in 0..i {
                    if eq_name(&values[i].names[0], &values[j].names[0], case_sensitive) {
                        return err(ln, format!("duplicate value `{}` in `{name}`", values[i].names[0]));
                    }
                }
            }
            if values.iter().all(|v| parse_number(&v.names[0]).is_some()) {
                for v in values.iter_mut() {
                    v.number = parse_number(&v.names[0]);
                }
            }
            params.push(Param { name, values });
        }
        if params.is_empty() {
            return err(1, "no parameters");
        }
        let mut submodels = Vec::new();
        for (ln, names, order) in raw_sub {
            let mut cols = Vec::new();
            for n in names {
                match params.iter().position(|p| eq_name(&p.name, &n, case_sensitive)) {
                    Some(i) => cols.push(i),
                    None => return err(ln, format!("sub-model: unknown parameter `{n}`")),
                }
            }
            submodels.push((cols, order));
        }
        let mut m = Model { params, submodels, constraints: Vec::new(), constraint_text: Vec::new(), case_sensitive, warnings: value_warnings };
        m.parse_constraints(&cons_src, cons_start_line)?;
        // At most one negative value per row.
        let lits: Vec<(usize, Sym)> =
            m.params.iter().enumerate().flat_map(|(c, p)| p.values.iter().enumerate().filter(|(_, v)| v.negative).map(move |(i, _)| (c, i as Sym))).collect();
        if lits.len() > 1 {
            m.constraints.push(Formula::AtMost { lits, max: 1 });
            m.constraint_text.push("(at most one negative value per row)".into());
        }
        Ok(m)
    }

    /// Alphabet sizes.
    pub fn levels(&self) -> Vec<u16> {
        self.params.iter().map(|p| p.values.len() as u16).collect()
    }

    /// Engine problem at default strength `t`.
    pub fn problem(&self, t: usize) -> Problem {
        Problem { levels: self.levels(), strength: t, submodels: self.submodels.clone(), constraints: self.constraints.clone(), seeds: Vec::new() }
    }

    /// Index of a parameter by name.
    pub fn param_index(&self, name: &str) -> Option<usize> {
        self.params.iter().position(|p| eq_name(&p.name, name, self.case_sensitive))
    }

    /// Index of a value (by any of its names) of parameter `c`.
    pub fn value_index(&self, c: usize, name: &str) -> Option<usize> {
        self.params[c].values.iter().position(|v| v.names.iter().any(|n| eq_name(n, name, self.case_sensitive)))
    }

    fn parse_constraints(&mut self, src: &str, first_line: usize) -> Result<(), ModelError> {
        let toks = lex(src, first_line)?;
        let mut p = Parser { toks: &toks, i: 0, m: self, warnings: Vec::new() };
        let mut out = Vec::new();
        let mut texts = Vec::new();
        while p.i < p.toks.len() {
            let start = p.i;
            let f = p.statement()?;
            let line = p.toks[start].line;
            out.push(f);
            texts.push(format!("constraint at line {line}"));
        }
        let warnings = p.warnings;
        self.warnings.extend(warnings);
        self.constraints.extend(out);
        self.constraint_text.extend(texts);
        Ok(())
    }

    /// Writes rows as PICT-style tab-separated text with a header line.
    pub fn format_tsv(&self, a: &Array) -> String {
        let mut s = String::new();
        for (i, p) in self.params.iter().enumerate() {
            if i > 0 {
                s.push('\t');
            }
            s.push_str(&p.name);
        }
        s.push('\n');
        for r in 0..a.rows() {
            for (c, &x) in a.row(r).iter().enumerate() {
                if c > 0 {
                    s.push('\t');
                }
                let v = &self.params[c].values[x as usize];
                if v.negative {
                    s.push('~');
                }
                s.push_str(&v.names[0]);
            }
            s.push('\n');
        }
        s
    }

    /// Parses PICT seed rows / test tables: a tab-separated header of
    /// parameter names, then rows of values (empty cell = free).
    pub fn parse_rows(&self, text: &str) -> Result<Vec<Vec<Sym>>, ModelError> {
        Ok(self.parse_rows_numbered(text)?.into_iter().map(|(_, r)| r).collect())
    }

    /// [`Model::parse_rows`], with each row's 1-based line number in `text`.
    pub fn parse_rows_numbered(&self, text: &str) -> Result<Vec<(usize, Vec<Sym>)>, ModelError> {
        let mut lines = text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
        let (hl, header) = match lines.next() {
            Some(x) => x,
            None => return Ok(Vec::new()),
        };
        let mut cols = Vec::new();
        for h in header.split('\t') {
            match self.param_index(h.trim()) {
                Some(i) => cols.push(Some(i)),
                None if h.trim().is_empty() => cols.push(None),
                None => return err(hl + 1, format!("unknown parameter `{}`", h.trim())),
            }
        }
        let mut rows = Vec::new();
        for (ln, l) in lines {
            let mut row = vec![UNSET; self.params.len()];
            for (j, cell) in l.split('\t').enumerate() {
                let cell = cell.trim().trim_start_matches('~');
                if cell.is_empty() {
                    continue;
                }
                let c = match cols.get(j).copied().flatten() {
                    Some(c) => c,
                    None => return err(ln + 1, "more cells than header columns"),
                };
                match self.value_index(c, cell) {
                    Some(x) => row[c] = x as Sym,
                    None => return err(ln + 1, format!("unknown value `{cell}` for `{}`", self.params[c].name)),
                }
            }
            rows.push((ln + 1, row));
        }
        Ok(rows)
    }

    /// Indices (into `constraints` and `constraint_text`) of the constraints
    /// that a complete row breaks.
    pub fn violations(&self, row: &[Sym]) -> Vec<usize> {
        self.constraints.iter().enumerate().filter(|(_, f)| f.eval(row) == crate::constraint::Tri::False).map(|(i, _)| i).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Param(String),
    Str(String),
    Num(String),
    Word(String), // IF THEN ELSE AND OR NOT IN LIKE
    Op(&'static str),
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Semi,
}

struct Lexed {
    tok: Tok,
    line: usize,
}

fn lex(src: &str, first_line: usize) -> Result<Vec<Lexed>, ModelError> {
    let b: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut line = first_line.max(1);
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '#' {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        let tok = match c {
            '[' => {
                let j = (i + 1..b.len()).find(|&j| b[j] == ']');
                let j = match j {
                    Some(j) => j,
                    None => return err(line, "missing `]`"),
                };
                let name: String = b[i + 1..j].iter().collect();
                i = j + 1;
                Tok::Param(name.trim().to_string())
            }
            '"' => {
                let j = (i + 1..b.len()).find(|&j| b[j] == '"');
                let j = match j {
                    Some(j) => j,
                    None => return err(line, "missing closing quote"),
                };
                let s: String = b[i + 1..j].iter().collect();
                i = j + 1;
                Tok::Str(s)
            }
            '(' => {
                i += 1;
                Tok::LParen
            }
            ')' => {
                i += 1;
                Tok::RParen
            }
            '{' => {
                i += 1;
                Tok::LBrace
            }
            '}' => {
                i += 1;
                Tok::RBrace
            }
            ',' => {
                i += 1;
                Tok::Comma
            }
            ';' => {
                i += 1;
                Tok::Semi
            }
            '=' => {
                i += 1;
                Tok::Op("=")
            }
            '<' => {
                if b.get(i + 1) == Some(&'>') {
                    i += 2;
                    Tok::Op("<>")
                } else if b.get(i + 1) == Some(&'=') {
                    i += 2;
                    Tok::Op("<=")
                } else {
                    i += 1;
                    Tok::Op("<")
                }
            }
            '>' => {
                if b.get(i + 1) == Some(&'=') {
                    i += 2;
                    Tok::Op(">=")
                } else {
                    i += 1;
                    Tok::Op(">")
                }
            }
            '!' if b.get(i + 1) == Some(&'=') => {
                i += 2;
                Tok::Op("<>")
            }
            c if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' => {
                let j = (i + 1..b.len()).find(|&j| !(b[j].is_ascii_alphanumeric() || b[j] == '.' || b[j] == '-' || b[j] == '+')).unwrap_or(b.len());
                let s: String = b[i..j].iter().collect();
                i = j;
                Tok::Num(s)
            }
            c if c.is_alphabetic() => {
                let j = (i + 1..b.len()).find(|&j| !b[j].is_alphanumeric() && b[j] != '_').unwrap_or(b.len());
                let s: String = b[i..j].iter().collect();
                i = j;
                Tok::Word(s.to_ascii_uppercase())
            }
            other => return err(line, format!("unexpected character `{other}`")),
        };
        out.push(Lexed { tok, line });
    }
    Ok(out)
}

struct Parser<'a> {
    toks: &'a [Lexed],
    i: usize,
    m: &'a Model,
    warnings: Vec<(usize, String)>,
}

impl Parser<'_> {
    fn line(&self) -> usize {
        self.toks.get(self.i).or(self.toks.last()).map(|t| t.line).unwrap_or(0)
    }
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.i).map(|t| &t.tok)
    }
    fn word(&self, w: &str) -> bool {
        matches!(self.peek(), Some(Tok::Word(x)) if x == w)
    }
    fn expect(&mut self, t: Tok, what: &str) -> Result<(), ModelError> {
        if self.peek() == Some(&t) {
            self.i += 1;
            Ok(())
        } else {
            err(self.line(), format!("expected {what}"))
        }
    }

    fn statement(&mut self) -> Result<Formula, ModelError> {
        let f = if self.word("IF") {
            self.i += 1;
            let cond = self.predicate()?;
            if !self.word("THEN") {
                return err(self.line(), "expected THEN");
            }
            self.i += 1;
            let then = self.predicate()?;
            if self.word("ELSE") {
                self.i += 1;
                let other = self.predicate()?;
                Formula::And(vec![Formula::implies(cond.clone(), then), Formula::Or(vec![cond, other])])
            } else {
                Formula::implies(cond, then)
            }
        } else {
            self.predicate()?
        };
        self.expect(Tok::Semi, "`;` at the end of the constraint")?;
        Ok(f)
    }

    fn predicate(&mut self) -> Result<Formula, ModelError> {
        let mut terms = vec![self.conjunction()?];
        while self.word("OR") {
            self.i += 1;
            terms.push(self.conjunction()?);
        }
        Ok(if terms.len() == 1 { terms.pop().unwrap() } else { Formula::Or(terms) })
    }

    fn conjunction(&mut self) -> Result<Formula, ModelError> {
        let mut terms = vec![self.clause()?];
        while self.word("AND") {
            self.i += 1;
            terms.push(self.clause()?);
        }
        Ok(if terms.len() == 1 { terms.pop().unwrap() } else { Formula::And(terms) })
    }

    fn clause(&mut self) -> Result<Formula, ModelError> {
        if self.word("NOT") {
            self.i += 1;
            return Ok(Formula::negate(self.clause()?));
        }
        if self.peek() == Some(&Tok::LParen) {
            self.i += 1;
            let f = self.predicate()?;
            self.expect(Tok::RParen, "`)`")?;
            return Ok(f);
        }
        self.term()
    }

    fn param(&mut self) -> Result<usize, ModelError> {
        match self.peek().cloned() {
            Some(Tok::Param(name)) => {
                self.i += 1;
                self.m.param_index(&name).map_or_else(|| err(self.line(), format!("unknown parameter `[{name}]`")), Ok)
            }
            _ => err(self.line(), "expected a parameter `[Name]`"),
        }
    }

    fn literal(&mut self) -> Result<String, ModelError> {
        match self.peek().cloned() {
            Some(Tok::Str(s)) | Some(Tok::Num(s)) => {
                self.i += 1;
                Ok(s)
            }
            _ => err(self.line(), "expected a value (quoted string or number)"),
        }
    }

    fn term(&mut self) -> Result<Formula, ModelError> {
        let c = self.param()?;
        let mut negate = false;
        if self.word("NOT") {
            self.i += 1;
            negate = true;
        }
        let f = if self.word("IN") {
            self.i += 1;
            self.expect(Tok::LBrace, "`{`")?;
            let mut lits = vec![self.literal()?];
            while self.peek() == Some(&Tok::Comma) {
                self.i += 1;
                lits.push(self.literal()?);
            }
            self.expect(Tok::RBrace, "`}`")?;
            for l in &lits {
                self.warn_unknown(c, l);
            }
            let allowed = (0..self.m.params[c].values.len()).map(|x| lits.iter().any(|l| self.cmp_lit(c, x, "=", l))).collect();
            Formula::Unary { col: c, allowed }
        } else if self.word("LIKE") {
            self.i += 1;
            let pat = self.literal()?;
            let cs = self.m.case_sensitive;
            let allowed: Vec<bool> = self.m.params[c].values.iter().map(|v| wildcard(&pat, &v.names[0], cs)).collect();
            if !allowed.contains(&true) {
                let line = self.line();
                self.warnings.push((line, format!("\"{pat}\" matches no value of [{}]", self.m.params[c].name)));
            }
            Formula::Unary { col: c, allowed }
        } else {
            if negate {
                return err(self.line(), "`NOT` after a parameter must be followed by IN or LIKE");
            }
            let op = match self.peek() {
                Some(Tok::Op(o)) => *o,
                _ => return err(self.line(), "expected a relation (=, <>, <, <=, >, >=, IN, LIKE)"),
            };
            self.i += 1;
            if let Some(Tok::Param(_)) = self.peek() {
                let d = self.param()?;
                let (va, vb) = (&self.m.params[c].values, &self.m.params[d].values);
                let numeric = va.iter().all(|v| v.number.is_some()) && vb.iter().all(|v| v.number.is_some());
                let mut table = Vec::with_capacity(va.len() * vb.len());
                for x in va {
                    for y in vb {
                        let ord = if numeric {
                            x.number.unwrap().partial_cmp(&y.number.unwrap())
                        } else {
                            Some(cmp_str(&x.names[0], &y.names[0], self.m.case_sensitive))
                        };
                        table.push(apply(op, ord));
                    }
                }
                Formula::Binary { a: c, b: d, width: vb.len(), table }
            } else {
                let lit = self.literal()?;
                if op == "=" || op == "<>" {
                    self.warn_unknown(c, &lit);
                }
                let allowed = (0..self.m.params[c].values.len()).map(|x| self.cmp_lit(c, x, op, &lit)).collect();
                Formula::Unary { col: c, allowed }
            }
        };
        Ok(if negate { Formula::negate(f) } else { f })
    }

    /// Notes an `=`, `<>` or `IN` literal that equals no value of parameter `c`.
    fn warn_unknown(&mut self, c: usize, lit: &str) {
        if (0..self.m.params[c].values.len()).any(|x| self.cmp_lit(c, x, "=", lit)) {
            return;
        }
        let line = self.line();
        self.warnings.push((line, format!("\"{lit}\" is not a value of [{}]", self.m.params[c].name)));
    }

    fn cmp_lit(&self, c: usize, x: usize, op: &str, lit: &str) -> bool {
        let v = &self.m.params[c].values[x];
        let ord = match (v.number, parse_number(lit)) {
            (Some(a), Some(b)) => a.partial_cmp(&b),
            _ => {
                if op == "=" || op == "<>" {
                    // Equality matches any alias.
                    let hit = v.names.iter().any(|n| eq_name(n, lit, self.m.case_sensitive));
                    Some(if hit { core::cmp::Ordering::Equal } else { core::cmp::Ordering::Less })
                } else {
                    Some(cmp_str(&v.names[0], lit, self.m.case_sensitive))
                }
            }
        };
        apply(op, ord)
    }
}

fn cmp_str(a: &str, b: &str, cs: bool) -> core::cmp::Ordering {
    if cs { a.cmp(b) } else { a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()) }
}

fn apply(op: &str, ord: Option<core::cmp::Ordering>) -> bool {
    use core::cmp::Ordering::*;
    match (op, ord) {
        (_, None) => false,
        ("=", Some(o)) => o == Equal,
        ("<>", Some(o)) => o != Equal,
        ("<", Some(o)) => o == Less,
        ("<=", Some(o)) => o != Greater,
        (">", Some(o)) => o == Greater,
        (">=", Some(o)) => o != Less,
        _ => false,
    }
}

/// `*` matches any run, `?` one character.
pub fn wildcard(pat: &str, s: &str, cs: bool) -> bool {
    let (p, t): (Vec<char>, Vec<char>) =
        if cs { (pat.chars().collect(), s.chars().collect()) } else { (pat.to_lowercase().chars().collect(), s.to_lowercase().chars().collect()) };
    let (mut i, mut j) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while j < t.len() {
        if i < p.len() && (p[i] == '?' || p[i] == t[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(si) = star {
            i = si + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

#[allow(dead_code)]
fn _boxed(f: Formula) -> Box<Formula> {
    Box::new(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: &str = "# disk model\nType: Primary, Logical, Single, Span, Stripe, Mirror, RAID-5\nSize: 10, 100, 500, 1000, 5000, 10000, 40000\nFormat method: quick, slow\nFile system: FAT, FAT32, NTFS\nCluster size: 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536\nCompression: on, off\n\nIF [File system] = \"FAT\" THEN [Size] <= 4096;\nIF [File system] = \"FAT32\" THEN [Size] <= 32000;\nIF [Type] IN {\"Span\", \"Stripe\"} AND [Compression] = \"on\"\n   THEN [Format method] = \"slow\" ELSE [Cluster size] >= 1024;\n";

    #[test]
    fn parses_pict_example() {
        let m = Model::parse(M, ',', false).unwrap();
        assert_eq!(m.levels(), vec![7, 7, 2, 3, 8, 2]);
        assert_eq!(m.constraints.len(), 3);
        // FAT with size 5000 is invalid
        let row = [0u16, 4, 0, 0, 1, 1];
        assert!(!m.constraints[0].eval(&row).eq(&crate::constraint::Tri::True));
        let row = [0u16, 3, 0, 0, 1, 1];
        assert_eq!(m.constraints[0].eval(&row), crate::constraint::Tri::True);
        // ELSE branch: Type=Primary (cond false) needs Cluster size >= 1024
        assert_eq!(m.constraints[2].eval(&[0, 0, 0, 2, 0, 1]), crate::constraint::Tri::False);
        assert_eq!(m.constraints[2].eval(&[3, 0, 0, 2, 0, 0]), crate::constraint::Tri::False); // Span+on needs slow
        assert_eq!(m.constraints[2].eval(&[3, 0, 1, 2, 0, 0]), crate::constraint::Tri::True);
    }

    #[test]
    fn aliases_negatives_refs_submodels() {
        let src = "A: a1 | alpha, a2, ~bad\nB: <A>\nC: x (5), y\n{A, B} @ 2\nIF [A] = \"alpha\" THEN [C] <> \"y\";\n[A] <> [B];\n";
        let m = Model::parse(src, ',', false).unwrap();
        assert_eq!(m.levels(), vec![3, 3, 2]);
        assert_eq!(m.submodels, vec![(vec![0, 1], 2)]);
        assert_eq!(m.params[2].values[0].weight, 5);
        assert_eq!(m.constraints.len(), 3); // two + at-most-one-negative
        assert!(wildcard("W*n?", "Win7", false));
        assert!(!wildcard("W*n?", "Wi", false));
        let rows = m.parse_rows("A\tC\nalpha\tx\n\ty\n").unwrap();
        assert_eq!(rows[0], vec![0, UNSET, 0]);
        assert_eq!(rows[1], vec![UNSET, UNSET, 1]);
        let numbered = m.parse_rows_numbered("\nA\tC\nalpha\tx\n\n\ty\n").unwrap();
        assert_eq!(numbered, vec![(3, vec![0, UNSET, 0]), (5, vec![UNSET, UNSET, 1])]);
        // alpha -> C <> y (line 5), A <> B (line 6), at most one negative.
        assert_eq!(m.violations(&[0, 0, 1]), vec![0, 1]);
        assert_eq!(m.violations(&[2, 2, 0]), vec![1, 2]);
        assert!(m.violations(&[1, 0, 1]).is_empty());
        assert_eq!(m.constraint_text[0], "constraint at line 5");
        assert!(Model::parse("A: 1, 2\nIF [Q] = 1 THEN [A] = 2;\n", ',', false).is_err());
        assert!(m.warnings.is_empty());
        let c = Model::parse("# ok\nA: 1, 2   # two values\nB: x\n", ',', false).unwrap();
        assert_eq!(c.warnings, vec![(2, "value \"2   # two values\" of [A] contains `#`: a comment must be on a line of its own".to_string())]);
        let w = Model::parse("A: 1, 2\nB: x, y\n\nIF [A] = 1 THEN [B] = \"z\";\n[A] <> 3 OR [B] IN {\"x\", \"w\"} OR [B] LIKE \"q*\";\n", ',', false).unwrap();
        assert_eq!(
            w.warnings,
            vec![
                (4, "\"z\" is not a value of [B]".to_string()),
                (5, "\"3\" is not a value of [A]".to_string()),
                (5, "\"w\" is not a value of [B]".to_string()),
                (5, "\"q*\" matches no value of [B]".to_string()),
            ]
        );
    }
}
