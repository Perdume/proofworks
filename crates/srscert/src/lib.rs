#![no_std]
#![forbid(unsafe_code)]
//! Zero-dependency checker for termination certificates of string rewriting systems (SRS)
//! restricted to *canonical strings* `S w E`, where `S` is a start marker that only occurs
//! first, `E` an end marker that only occurs last, and `w` a word over the other symbols.
//!
//! A certificate lists the rules and a sequence of steps. Each step gives a natural or arctic
//! matrix interpretation under which every remaining rule is weakly decreasing; the rules the
//! step names are strictly decreasing and are removed. The proof is complete when no rule is
//! left. The checker recomputes every inequality with exact integer arithmetic (overflow is an
//! error, never a wrap).
//!
//! Interpretation of a step (direction `L`; direction `R` reverses every string first, so the
//! roles of start and end markers swap):
//!
//! * interior symbol `a`: `x -> M_a x + v_a` (natural) or `x -> M_a (x) x` (arctic, max-plus,
//!   no constant vector);
//! * start marker: a row vector `r` (the string's value is `r . [w](e)`);
//! * end marker: a constant column vector `e`.
//!
//! Natural (Endrullis, Waldmann, Zantema 2008): `M_a[0][0] >= 1` and `r[0] >= 1`; weak means
//! every coefficient of the left side is `>=` the right side's; strict adds `>` on the first
//! entry of the constant part. Arctic (Koprowski, Waldmann 2009): `M_a[0][0]`, `r[0]`, `e[0]`
//! finite; weak `>=` entrywise; strict `>>` entrywise (`x >> y` iff `x > y` or both `-inf`).
//! In both cases the value of a canonical string is a natural number that strictly drops on a
//! strict step and never grows on a weak one, so an infinite derivation can use the removed
//! rules only finitely often (stepwise relative termination).
//!
//! [`collatz`] checks what a certificate's `claim` line means for the Collatz map: that the
//! rules are exactly the Yolcu–Aaronson–Heule mixed binary–ternary system named by the claim,
//! that every rule is arithmetically correct, and it states the resulting theorem.

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

pub mod collatz;
pub mod graph;

/// A rewriting rule `lhs -> rhs` over single-byte symbols.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rule {
    pub lhs: Vec<u8>,
    pub rhs: Vec<u8>,
}

impl Rule {
    pub fn new(l: &str, r: &str) -> Rule {
        Rule {
            lhs: l.as_bytes().to_vec(),
            rhs: r.as_bytes().to_vec(),
        }
    }
    /// `lhs>rhs`, the certificate spelling.
    pub fn text(&self) -> String {
        let mut s = String::from_utf8_lossy(&self.lhs).into_owned();
        s.push('>');
        s.push_str(&String::from_utf8_lossy(&self.rhs));
        s
    }
    fn reversed(&self) -> Rule {
        let mut l = self.lhs.clone();
        let mut r = self.rhs.clone();
        l.reverse();
        r.reverse();
        Rule { lhs: l, rhs: r }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Natural,
    Arctic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    L,
    R,
}

/// A coefficient. `None` is arctic minus infinity (never valid in a natural step).
pub type Val = Option<u128>;

#[derive(Clone, Debug)]
pub enum Sym {
    Row(Vec<Val>),
    Vec(Vec<Val>),
    Mat(Vec<Vec<Val>>, Vec<Val>),
}

#[derive(Clone, Debug)]
pub struct Step {
    pub kind: Kind,
    pub dim: usize,
    pub dir: Dir,
    pub remove: Vec<Rule>,
    pub syms: Vec<(u8, Sym)>,
}

#[derive(Clone, Debug, Default)]
pub struct Certificate {
    pub claim: Option<String>,
    pub starts: Vec<u8>,
    pub ends: Vec<u8>,
    pub rules: Vec<Rule>,
    pub steps: Vec<Step>,
}

/// What a successful check established.
#[derive(Clone, Debug)]
pub struct Report {
    pub claim: Option<String>,
    pub rules: usize,
    pub steps: usize,
    /// Plain-language theorem (from [`collatz::check_claim`]) or a generic SN statement.
    pub statement: String,
}

fn err<T>(line: usize, msg: &str) -> Result<T, String> {
    Err(format!("line {}: {}", line, msg))
}

fn parse_val(tok: &str, line: usize) -> Result<Val, String> {
    if tok == "-" {
        return Ok(None);
    }
    match tok.parse::<u128>() {
        Ok(v) => Ok(Some(v)),
        Err(_) => err(line, &format!("bad number {:?}", tok)),
    }
}

fn parse_rule_text(tok: &str, line: usize) -> Result<Rule, String> {
    match tok.split_once('>') {
        Some((l, r)) if !l.is_empty() => Ok(Rule::new(l, r)),
        _ => err(line, &format!("bad rule {:?}", tok)),
    }
}

/// Parse the line-based certificate format written by `research/collatz/srs/prove.py`.
pub fn parse(text: &str) -> Result<Certificate, String> {
    let mut cert = Certificate::default();
    let mut header = false;
    let mut done = false;
    let mut cur: Option<Step> = None;
    for (i, raw) in text.lines().enumerate() {
        let ln = i + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if done {
            return err(ln, "text after qed");
        }
        let mut it = line.split_whitespace();
        let kw = it.next().unwrap_or("");
        if !header {
            if line != "srscert 1" {
                return err(ln, "expected header `srscert 1`");
            }
            header = true;
            continue;
        }
        if let Some(step) = cur.as_mut() {
            match kw {
                "remove" => {
                    for t in it {
                        step.remove.push(parse_rule_text(t, ln)?);
                    }
                }
                "sym" => {
                    let name = it.next().unwrap_or("");
                    if name.len() != 1 {
                        return err(ln, "symbol must be one byte");
                    }
                    let role = it.next().unwrap_or("");
                    let rest: Vec<&str> = it.collect();
                    let d = step.dim;
                    let sym = match role {
                        "row" | "vec" => {
                            if rest.len() != d {
                                return err(ln, "vector length differs from the dimension");
                            }
                            let v = rest
                                .iter()
                                .map(|t| parse_val(t, ln))
                                .collect::<Result<Vec<_>, _>>()?;
                            if role == "row" {
                                Sym::Row(v)
                            } else {
                                Sym::Vec(v)
                            }
                        }
                        "mat" => {
                            let joined = rest.join(" ");
                            let (m, v) = match joined.split_once(';') {
                                Some(p) => p,
                                None => return err(ln, "matrix needs `; vector`"),
                            };
                            let rows: Vec<&str> = m.split('/').collect();
                            if rows.len() != d {
                                return err(ln, "matrix row count differs from the dimension");
                            }
                            let mut mm = Vec::new();
                            for r in rows {
                                let vals = r
                                    .split_whitespace()
                                    .map(|t| parse_val(t, ln))
                                    .collect::<Result<Vec<_>, _>>()?;
                                if vals.len() != d {
                                    return err(ln, "matrix row length differs from the dimension");
                                }
                                mm.push(vals);
                            }
                            let vv = v
                                .split_whitespace()
                                .map(|t| parse_val(t, ln))
                                .collect::<Result<Vec<_>, _>>()?;
                            if vv.len() != d {
                                return err(ln, "vector length differs from the dimension");
                            }
                            Sym::Mat(mm, vv)
                        }
                        _ => return err(ln, "role must be row, vec or mat"),
                    };
                    let b = name.as_bytes()[0];
                    if step.syms.iter().any(|(s, _)| *s == b) {
                        return err(ln, "symbol interpreted twice");
                    }
                    step.syms.push((b, sym));
                }
                "endstep" => {
                    cert.steps.push(cur.take().unwrap());
                }
                _ => return err(ln, "unexpected line inside a step"),
            }
            continue;
        }
        match kw {
            "claim" => {
                let rest = line["claim".len()..].trim();
                cert.claim = Some(rest.to_string());
            }
            "startsym" => cert.starts = it.next().unwrap_or("").as_bytes().to_vec(),
            "endsym" => cert.ends = it.next().unwrap_or("").as_bytes().to_vec(),
            "rule" => {
                let l = it.next().unwrap_or("");
                let r = it.next().unwrap_or("");
                if l.is_empty() || it.next().is_some() {
                    return err(ln, "rule needs `rule LHS RHS`");
                }
                cert.rules.push(Rule::new(l, r));
            }
            "step" => {
                let kind = match it.next() {
                    Some("natural") => Kind::Natural,
                    Some("arctic") => Kind::Arctic,
                    _ => return err(ln, "step kind must be natural or arctic"),
                };
                let dim: usize = match it.next().and_then(|t| t.parse().ok()) {
                    Some(d) if (1..=16).contains(&d) => d,
                    _ => return err(ln, "dimension must be 1..=16"),
                };
                let dir = match it.next() {
                    Some("L") => Dir::L,
                    Some("R") => Dir::R,
                    _ => return err(ln, "direction must be L or R"),
                };
                cur = Some(Step {
                    kind,
                    dim,
                    dir,
                    remove: Vec::new(),
                    syms: Vec::new(),
                });
            }
            "qed" => done = true,
            _ => return err(ln, &format!("unknown keyword {:?}", kw)),
        }
    }
    if cur.is_some() {
        return Err("unterminated step".to_string());
    }
    if !done {
        return Err("missing qed".to_string());
    }
    Ok(cert)
}

// ---------------------------------------------------------------------------------------------
// semirings
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Sr(Kind);

impl Sr {
    fn zero(self) -> Val {
        match self.0 {
            Kind::Natural => Some(0),
            Kind::Arctic => None,
        }
    }
    fn one(self) -> Val {
        Some(0).map(|z: u128| match self.0 {
            Kind::Natural => z + 1,
            Kind::Arctic => z,
        })
    }
    fn add(self, a: Val, b: Val) -> Result<Val, String> {
        match self.0 {
            Kind::Natural => a
                .unwrap()
                .checked_add(b.unwrap())
                .map(Some)
                .ok_or_else(|| "overflow".to_string()),
            Kind::Arctic => Ok(match (a, b) {
                (None, x) | (x, None) => x,
                (Some(x), Some(y)) => Some(x.max(y)),
            }),
        }
    }
    fn mul(self, a: Val, b: Val) -> Result<Val, String> {
        match self.0 {
            Kind::Natural => a
                .unwrap()
                .checked_mul(b.unwrap())
                .map(Some)
                .ok_or_else(|| "overflow".to_string()),
            Kind::Arctic => match (a, b) {
                (Some(x), Some(y)) => x
                    .checked_add(y)
                    .map(Some)
                    .ok_or_else(|| "overflow".to_string()),
                _ => Ok(None),
            },
        }
    }
}

fn ge(a: Val, b: Val) -> bool {
    match (a, b) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(x), Some(y)) => x >= y,
    }
}

fn gg(a: Val, b: Val) -> bool {
    match (a, b) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(x), Some(y)) => x > y,
    }
}

type Mat = Vec<Vec<Val>>;

fn matmul(sr: Sr, a: &Mat, b: &Mat) -> Result<Mat, String> {
    let d = a.len();
    let mut out = vec![vec![sr.zero(); d]; d];
    for i in 0..d {
        for j in 0..d {
            let mut acc = sr.zero();
            for k in 0..d {
                acc = sr.add(acc, sr.mul(a[i][k], b[k][j])?)?;
            }
            out[i][j] = acc;
        }
    }
    Ok(out)
}

fn matvec(sr: Sr, a: &Mat, x: &[Val]) -> Result<Vec<Val>, String> {
    let mut out = Vec::with_capacity(a.len());
    for row in a {
        let mut acc = sr.zero();
        for (m, v) in row.iter().zip(x) {
            acc = sr.add(acc, sr.mul(*m, *v)?)?;
        }
        out.push(acc);
    }
    Ok(out)
}

fn dot(sr: Sr, r: &[Val], x: &[Val]) -> Result<Val, String> {
    let mut acc = sr.zero();
    for (a, b) in r.iter().zip(x) {
        acc = sr.add(acc, sr.mul(*a, *b)?)?;
    }
    Ok(acc)
}

/// Value of one side of a rule. `key` is the entry whose strict drop a natural step needs.
struct Side {
    entries: Vec<Val>,
    key: usize,
}

struct View<'a> {
    sr: Sr,
    d: usize,
    starts: &'a [u8],
    ends: &'a [u8],
    syms: &'a [(u8, Sym)],
}

impl View<'_> {
    fn get(&self, ch: u8) -> Result<&Sym, String> {
        self.syms
            .iter()
            .find(|(s, _)| *s == ch)
            .map(|(_, v)| v)
            .ok_or_else(|| format!("no interpretation for symbol {:?}", ch as char))
    }

    fn side(&self, s: &[u8]) -> Result<Side, String> {
        let sr = self.sr;
        let d = self.d;
        let hs = !s.is_empty() && self.starts.contains(&s[0]);
        let he = !s.is_empty() && self.ends.contains(&s[s.len() - 1]) && !(hs && s.len() == 1);
        let lo = if hs { 1 } else { 0 };
        let hi = if he { s.len() - 1 } else { s.len() };
        let mut m: Mat = (0..d)
            .map(|i| {
                (0..d)
                    .map(|j| if i == j { sr.one() } else { sr.zero() })
                    .collect()
            })
            .collect();
        let mut v: Vec<Val> = vec![sr.zero(); d];
        for &ch in s[lo..hi].iter().rev() {
            match self.get(ch)? {
                Sym::Mat(ma, va) => {
                    m = matmul(sr, ma, &m)?;
                    let mv = matvec(sr, ma, &v)?;
                    v = mv
                        .iter()
                        .zip(va)
                        .map(|(a, b)| sr.add(*a, *b))
                        .collect::<Result<_, _>>()?;
                }
                _ => {
                    return Err(format!(
                        "symbol {:?} must be a matrix (interior position)",
                        ch as char
                    ));
                }
            }
        }
        if he {
            let e = match self.get(s[s.len() - 1])? {
                Sym::Vec(e) => e,
                _ => return Err("end-role symbol must be a vec".to_string()),
            };
            let mv = matvec(sr, &m, e)?;
            let vec: Vec<Val> = mv
                .iter()
                .zip(&v)
                .map(|(a, b)| sr.add(*a, *b))
                .collect::<Result<_, _>>()?;
            if !hs {
                return Ok(Side {
                    entries: vec,
                    key: 0,
                });
            }
            let r = self.row(s[0])?;
            return Ok(Side {
                entries: vec![dot(sr, r, &vec)?],
                key: 0,
            });
        }
        if !hs {
            let mut entries: Vec<Val> = m.into_iter().flatten().collect();
            entries.extend_from_slice(&v);
            return Ok(Side {
                entries,
                key: d * d,
            });
        }
        let r = self.row(s[0])?;
        let mut entries = Vec::with_capacity(d + 1);
        for j in 0..d {
            let mut acc = sr.zero();
            for k in 0..d {
                acc = sr.add(acc, sr.mul(r[k], m[k][j])?)?;
            }
            entries.push(acc);
        }
        entries.push(dot(sr, r, &v)?);
        Ok(Side { entries, key: d })
    }

    fn row(&self, ch: u8) -> Result<&Vec<Val>, String> {
        match self.get(ch)? {
            Sym::Row(r) => Ok(r),
            _ => Err("start-role symbol must be a row".to_string()),
        }
    }
}

/// Positions of markers must be consistent so that canonical strings stay canonical.
fn check_rule_shape(r: &Rule, starts: &[u8], ends: &[u8]) -> Result<(), String> {
    for side in [&r.lhs, &r.rhs] {
        for (i, ch) in side.iter().enumerate() {
            if starts.contains(ch) && i != 0 {
                return Err(format!("rule {}: start marker not first", r.text()));
            }
            if ends.contains(ch) && i + 1 != side.len() {
                return Err(format!("rule {}: end marker not last", r.text()));
            }
        }
    }
    if r.lhs.is_empty() || r.rhs.is_empty() {
        return Err(format!(
            "rule {}: empty side (sides keep their markers, so never empty)",
            r.text()
        ));
    }
    let first = |s: &Vec<u8>| {
        if starts.contains(&s[0]) {
            Some(s[0])
        } else {
            None
        }
    };
    let last = |s: &Vec<u8>| {
        if ends.contains(&s[s.len() - 1]) {
            Some(s[s.len() - 1])
        } else {
            None
        }
    };
    if first(&r.lhs) != first(&r.rhs) || last(&r.lhs) != last(&r.rhs) {
        return Err(format!(
            "rule {}: both sides must carry the same markers",
            r.text()
        ));
    }
    if starts.iter().any(|s| ends.contains(s)) {
        return Err("a symbol cannot be both start and end marker".to_string());
    }
    Ok(())
}

fn check_monotone(
    kind: Kind,
    syms: &[(u8, Sym)],
    starts: &[u8],
    ends: &[u8],
    d: usize,
) -> Result<(), String> {
    for (ch, s) in syms {
        let c = *ch as char;
        match s {
            Sym::Row(r) => {
                if !starts.contains(ch) {
                    return Err(format!("{:?}: row given for a non-start symbol", c));
                }
                let ok = match kind {
                    Kind::Natural => r.iter().all(|x| x.is_some()) && r[0].unwrap() >= 1,
                    Kind::Arctic => r[0].is_some(),
                };
                if !ok {
                    return Err(format!("{:?}: start row not monotone (r[0])", c));
                }
            }
            Sym::Vec(e) => {
                if !ends.contains(ch) {
                    return Err(format!("{:?}: vec given for a non-end symbol", c));
                }
                let ok = match kind {
                    Kind::Natural => e.iter().all(|x| x.is_some()),
                    Kind::Arctic => e[0].is_some(),
                };
                if !ok {
                    return Err(format!(
                        "{:?}: end vector has -inf where a finite value is needed",
                        c
                    ));
                }
            }
            Sym::Mat(m, v) => {
                if starts.contains(ch) || ends.contains(ch) {
                    return Err(format!("{:?}: marker given a matrix", c));
                }
                let ok = match kind {
                    Kind::Natural => {
                        m.iter().flatten().all(|x| x.is_some())
                            && v.iter().all(|x| x.is_some())
                            && m[0][0].unwrap() >= 1
                    }
                    Kind::Arctic => m[0][0].is_some() && v.iter().all(|x| x.is_none()),
                };
                if !ok {
                    return Err(format!("{:?}: interior interpretation not monotone", c));
                }
            }
        }
        let _ = d;
    }
    Ok(())
}

/// Check the termination proof alone (no claim semantics).
pub fn check_termination(cert: &Certificate) -> Result<(), String> {
    if cert.starts.is_empty() || cert.ends.is_empty() {
        return Err("startsym and endsym are required".to_string());
    }
    if cert.rules.is_empty() {
        return Err("no rules".to_string());
    }
    for r in &cert.rules {
        check_rule_shape(r, &cert.starts, &cert.ends)?;
    }
    let mut remaining: Vec<Rule> = cert.rules.clone();
    for (n, step) in cert.steps.iter().enumerate() {
        let tag = |m: String| format!("step {}: {}", n + 1, m);
        if remaining.is_empty() {
            return Err(tag("no rules left to remove".to_string()));
        }
        if step.remove.is_empty() {
            return Err(tag("removes nothing".to_string()));
        }
        let (starts, ends, rules): (&[u8], &[u8], Vec<Rule>) = match step.dir {
            Dir::L => (&cert.starts, &cert.ends, remaining.clone()),
            Dir::R => (
                &cert.ends,
                &cert.starts,
                remaining.iter().map(Rule::reversed).collect(),
            ),
        };
        check_monotone(step.kind, &step.syms, starts, ends, step.dim).map_err(tag)?;
        for (_, s) in &step.syms {
            let ok = match s {
                Sym::Row(v) | Sym::Vec(v) => v.len() == step.dim,
                Sym::Mat(m, v) => {
                    m.len() == step.dim
                        && m.iter().all(|r| r.len() == step.dim)
                        && v.len() == step.dim
                }
            };
            if !ok {
                return Err(tag("dimension mismatch".to_string()));
            }
        }
        let view = View {
            sr: Sr(step.kind),
            d: step.dim,
            starts,
            ends,
            syms: &step.syms,
        };
        let mut strict = Vec::new();
        for (orig, r) in remaining.iter().zip(&rules) {
            let l = view.side(&r.lhs).map_err(tag)?;
            let rr = view.side(&r.rhs).map_err(tag)?;
            if l.entries.len() != rr.entries.len() || l.key != rr.key {
                return Err(tag(format!(
                    "rule {}: sides have different shapes",
                    orig.text()
                )));
            }
            let weak = l.entries.iter().zip(&rr.entries).all(|(a, b)| ge(*a, *b));
            if !weak {
                return Err(tag(format!(
                    "rule {} is not weakly decreasing",
                    orig.text()
                )));
            }
            let s = match step.kind {
                Kind::Natural => l.entries[l.key].unwrap() > rr.entries[rr.key].unwrap(),
                Kind::Arctic => l.entries.iter().zip(&rr.entries).all(|(a, b)| gg(*a, *b)),
            };
            if s {
                strict.push(orig.clone());
            }
        }
        for r in &step.remove {
            if !remaining.contains(r) {
                return Err(tag(format!(
                    "removes {} which is not a remaining rule",
                    r.text()
                )));
            }
            if !strict.contains(r) {
                return Err(tag(format!("rule {} is not strictly decreasing", r.text())));
            }
        }
        remaining.retain(|r| !step.remove.contains(r));
    }
    if !remaining.is_empty() {
        let left: Vec<String> = remaining.iter().map(Rule::text).collect();
        return Err(format!(
            "proof incomplete; remaining rules: {}",
            left.join(" ")
        ));
    }
    Ok(())
}

/// Parse, check the termination proof, then check the claim's Collatz semantics.
pub fn check(text: &str) -> Result<Report, String> {
    let cert = parse(text)?;
    check_termination(&cert)?;
    let statement = match &cert.claim {
        Some(c) => collatz::check_claim(c, &cert)?,
        None => format!(
            "The {}-rule SRS terminates on every canonical string (start marker, word, end marker).",
            cert.rules.len()
        ),
    };
    Ok(Report {
        claim: cert.claim.clone(),
        rules: cert.rules.len(),
        steps: cert.steps.len(),
        statement,
    })
}
