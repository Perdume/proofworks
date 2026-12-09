//! A forward DRAT proof checker.
//!
//! Every added lemma must be RUP (reverse unit propagation) or RAT (resolution
//! asymmetric tautology on its first literal) with respect to the clauses that
//! are active at that point; deletions remove one matching active clause
//! ("specified" DRAT: deleting a clause that is the reason for a top-level
//! assignment re-derives the top level from scratch, so no unit survives the
//! deletion of its reason). The proof is accepted only if it adds the empty
//! clause (which then must pass the RUP check).
//!
//! Text (`1 -2 0`, `d 1 -2 0`) and binary (`a`/`d` + variable-length
//! literals) DRAT are both read; the format is detected from the first byte.
//! Proofs are processed as a stream, so multi-gigabyte proofs need not fit in
//! memory.

use crate::cnf::Cnf;
use std::collections::HashMap;
use std::io::{BufRead, Read};

/// One proof step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Add(Vec<i32>),
    Delete(Vec<i32>),
}

/// Summary of a successful check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub lemmas: u64,
    pub rat_lemmas: u64,
    pub deletions: u64,
    /// Deletions that matched no active clause (ignored, like drat-trim does).
    pub missing_deletions: u64,
    /// Lemmas that were already implied at the top level without a check.
    pub trivial_lemmas: u64,
    /// Deletions of a clause that was the reason of a top-level assignment
    /// (each one recomputes the top level from scratch, or is ignored under
    /// [`Checker::keep_reasons`]).
    pub reason_deletions: u64,
}

/// A failed check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckError {
    /// Step number (1-based) and the lemma that is neither RUP nor RAT.
    NotImplied { step: u64, lemma: Vec<i32> },
    /// The proof ended without deriving the empty clause.
    NoEmptyClause,
    /// A literal in the proof is larger than the formula's variable count
    /// would allow (new variables are allowed, but not beyond `i32::MAX`).
    Parse(String),
}

impl std::fmt::Display for CheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheckError::NotImplied { step, lemma } => {
                write!(f, "proof step {step}: lemma {lemma:?} is neither RUP nor RAT")
            }
            CheckError::NoEmptyClause => write!(f, "proof does not derive the empty clause"),
            CheckError::Parse(s) => write!(f, "proof parse error: {s}"),
        }
    }
}

impl std::error::Error for CheckError {}

const NONE: u32 = u32::MAX;

#[inline]
fn li(l: i32) -> usize {
    ((l.unsigned_abs() as usize) << 1) | (l < 0) as usize
}

struct Db {
    lits: Vec<Vec<i32>>,
    active: Vec<bool>,
    watches: Vec<Vec<u32>>,
    vals: Vec<i8>,
    reason: Vec<u32>,
    trail: Vec<i32>,
    qhead: usize,
    top_conflict: bool,
    by_key: HashMap<Vec<i32>, Vec<u32>>,
    nvars: usize,
}

impl Db {
    fn new(nvars: usize) -> Db {
        let mut d = Db {
            lits: Vec::new(),
            active: Vec::new(),
            watches: Vec::new(),
            vals: Vec::new(),
            reason: Vec::new(),
            trail: Vec::new(),
            qhead: 0,
            top_conflict: false,
            by_key: HashMap::new(),
            nvars: 0,
        };
        d.grow(nvars);
        d
    }

    fn grow(&mut self, nvars: usize) {
        if nvars > self.nvars {
            self.nvars = nvars;
            self.vals.resize(nvars + 1, 0);
            self.reason.resize(nvars + 1, NONE);
            self.watches.resize(2 * nvars + 2, Vec::new());
        }
    }

    #[inline]
    fn val(&self, l: i32) -> i8 {
        let v = self.vals[l.unsigned_abs() as usize];
        if l > 0 { v } else { -v }
    }

    #[inline]
    fn assign(&mut self, l: i32, reason: u32) {
        let v = l.unsigned_abs() as usize;
        self.vals[v] = if l > 0 { 1 } else { -1 };
        self.reason[v] = reason;
        self.trail.push(l);
    }

    fn key(c: &[i32]) -> Vec<i32> {
        let mut k = c.to_vec();
        k.sort_unstable();
        k.dedup();
        k
    }

    /// Returns `true` on conflict.
    fn propagate(&mut self) -> bool {
        while self.qhead < self.trail.len() {
            let l = self.trail[self.qhead];
            self.qhead += 1;
            let fl = -l;
            let mut ws = std::mem::take(&mut self.watches[li(fl)]);
            let mut i = 0;
            let mut j = 0;
            let mut conflict = false;
            while i < ws.len() {
                let ci = ws[i];
                i += 1;
                if !self.active[ci as usize] {
                    continue;
                }
                let c = &mut self.lits[ci as usize];
                if c[0] == fl {
                    c.swap(0, 1);
                }
                let first = c[0];
                let fv = {
                    let v = self.vals[first.unsigned_abs() as usize];
                    if first > 0 { v } else { -v }
                };
                if fv == 1 {
                    ws[j] = ci;
                    j += 1;
                    continue;
                }
                let mut moved = false;
                for k in 2..c.len() {
                    let lk = c[k];
                    let vk = {
                        let v = self.vals[lk.unsigned_abs() as usize];
                        if lk > 0 { v } else { -v }
                    };
                    if vk != -1 {
                        c.swap(1, k);
                        self.watches[li(lk)].push(ci);
                        moved = true;
                        break;
                    }
                }
                if moved {
                    continue;
                }
                ws[j] = ci;
                j += 1;
                if fv == -1 {
                    conflict = true;
                    while i < ws.len() {
                        ws[j] = ws[i];
                        i += 1;
                        j += 1;
                    }
                    break;
                }
                self.assign(first, ci);
            }
            ws.truncate(j);
            self.watches[li(fl)] = ws;
            if conflict {
                return true;
            }
        }
        false
    }

    fn backtrack(&mut self, len: usize) {
        for &l in &self.trail[len..] {
            let v = l.unsigned_abs() as usize;
            self.vals[v] = 0;
            self.reason[v] = NONE;
        }
        self.trail.truncate(len);
        self.qhead = len;
    }

    /// Add a clause to the database (formula clause or checked lemma) and
    /// propagate at the top level.
    fn add(&mut self, c: &[i32]) {
        let mut lits = Db::key(c);
        let maxv = lits.iter().map(|l| l.unsigned_abs() as usize).max().unwrap_or(0);
        self.grow(maxv);
        let ci = self.lits.len() as u32;
        self.by_key.entry(lits.clone()).or_default().push(ci);
        let taut = lits.windows(2).any(|w| w[0] == -w[1]) || {
            let mut s = lits.clone();
            s.sort_unstable_by_key(|l| l.unsigned_abs());
            s.windows(2).any(|w| w[0] == -w[1])
        };
        if lits.is_empty() {
            self.lits.push(lits);
            self.active.push(true);
            self.top_conflict = true;
            return;
        }
        // Order: non-false literals first (true before unassigned).
        lits.sort_by_key(|&l| match self.val(l) {
            1 => 0,
            0 => 1,
            _ => 2,
        });
        let n = lits.len();
        let v0 = self.val(lits[0]);
        let v1 = if n > 1 { self.val(lits[1]) } else { -1 };
        self.lits.push(lits);
        self.active.push(true);
        if taut {
            return;
        }
        if n >= 2 {
            let (a, b) = (self.lits[ci as usize][0], self.lits[ci as usize][1]);
            self.watches[li(a)].push(ci);
            self.watches[li(b)].push(ci);
        }
        if self.top_conflict {
            return;
        }
        if v0 == -1 {
            self.top_conflict = true;
        } else if v0 == 0 && v1 == -1 {
            let l = self.lits[ci as usize][0];
            self.assign(l, ci);
            if self.propagate() {
                self.top_conflict = true;
            }
        }
    }

    fn rup(&mut self, lemma: &[i32]) -> bool {
        if self.top_conflict {
            return true;
        }
        let saved = self.trail.len();
        let mut conflict = false;
        for &l in lemma {
            match self.val(l) {
                1 => {
                    conflict = true;
                    break;
                }
                -1 => {}
                _ => self.assign(-l, NONE),
            }
        }
        if !conflict {
            conflict = self.propagate();
        }
        self.backtrack(saved);
        conflict
    }

    fn rat(&mut self, lemma: &[i32]) -> bool {
        let Some(&pivot) = lemma.first() else { return false };
        let cands: Vec<u32> = (0..self.lits.len() as u32)
            .filter(|&ci| self.active[ci as usize] && self.lits[ci as usize].contains(&-pivot))
            .collect();
        for ci in cands {
            let mut res: Vec<i32> = lemma.to_vec();
            res.extend(self.lits[ci as usize].iter().copied().filter(|&l| l != -pivot));
            // A tautological resolvent is trivially implied.
            let mut s = res.clone();
            s.sort_unstable_by_key(|l| (l.unsigned_abs(), *l));
            if s.windows(2).any(|w| w[0] == -w[1]) {
                continue;
            }
            if !self.rup(&res) {
                return false;
            }
        }
        true
    }

    /// Delete one active clause equal (as a set) to `c`. Returns `None` if none,
    /// `Some(true)` if the top level had to be recomputed.
    /// Delete one active copy of `c`. Returns `None` if there is none, `Some(true)` if the
    /// clause was the reason of a top-level assignment. With `keep_reasons` such a clause is
    /// left in place (the deletion is ignored, as drat-trim does for unit deletions); this is
    /// sound because a checker that keeps more clauses only accepts lemmas that are implied by,
    /// or satisfiability-preserving for, a superset of the specified clause set.
    fn delete(&mut self, c: &[i32], keep_reasons: bool) -> Option<bool> {
        let key = Db::key(c);
        let list = self.by_key.get_mut(&key)?;
        let pos = list.iter().position(|&ci| self.active[ci as usize])?;
        let ci = list[pos];
        let is_reason = self.lits[ci as usize].iter().any(|&l| {
            let v = l.unsigned_abs() as usize;
            self.vals[v] != 0 && self.reason[v] == ci
        });
        if is_reason && keep_reasons {
            return Some(true);
        }
        list.swap_remove(pos);
        if list.is_empty() {
            self.by_key.remove(&key);
        }
        self.active[ci as usize] = false;
        if is_reason || self.top_conflict {
            self.rebuild_top();
            return Some(true);
        }
        Some(false)
    }

    /// Recompute the top-level assignment from the active clauses.
    fn rebuild_top(&mut self) {
        self.backtrack(0);
        self.top_conflict = false;
        // Re-establish watches of every active clause on two literals (all unassigned now).
        for w in self.watches.iter_mut() {
            w.clear();
        }
        for ci in 0..self.lits.len() {
            if !self.active[ci] {
                continue;
            }
            let c = &self.lits[ci];
            if c.is_empty() {
                self.top_conflict = true;
                continue;
            }
            let mut s = c.clone();
            s.sort_unstable_by_key(|l| (l.unsigned_abs(), *l));
            if s.windows(2).any(|w| w[0] == -w[1]) {
                continue;
            }
            if c.len() >= 2 {
                self.watches[li(c[0])].push(ci as u32);
                self.watches[li(c[1])].push(ci as u32);
            }
        }
        if self.top_conflict {
            return;
        }
        for ci in 0..self.lits.len() {
            if self.active[ci] && self.lits[ci].len() == 1 {
                let l = self.lits[ci][0];
                match self.val(l) {
                    1 => {}
                    -1 => {
                        self.top_conflict = true;
                        return;
                    }
                    _ => self.assign(l, ci as u32),
                }
            }
        }
        if self.propagate() {
            self.top_conflict = true;
        }
    }
}

/// Incremental checker: feed steps one by one, then call [`Checker::finish`].
pub struct Checker {
    db: Db,
    report: Report,
    steps: u64,
    empty_derived: bool,
    failed: Option<CheckError>,
    keep_reasons: bool,
}

impl Checker {
    pub fn new(cnf: &Cnf) -> Checker {
        let mut db = Db::new(cnf.nvars as usize);
        for c in &cnf.clauses {
            db.add(c);
        }
        Checker { db, report: Report::default(), steps: 0, empty_derived: false, failed: None, keep_reasons: false }
    }

    /// Ignore deletions of clauses that are reasons of top-level assignments instead of
    /// recomputing the top level after each (see [`Report::reason_deletions`]).
    pub fn keep_reasons(mut self, on: bool) -> Checker {
        self.keep_reasons = on;
        self
    }

    /// A checker for `cnf` plus the clauses `extra` (for example the unit clauses of a cube).
    pub fn with_extra(cnf: &Cnf, extra: &[Vec<i32>]) -> Checker {
        let mut c = Checker::new(cnf);
        for e in extra {
            c.db.add(e);
        }
        c
    }

    /// Process one step. After the first failure further steps are ignored.
    pub fn step(&mut self, s: &Step) {
        if self.failed.is_some() || self.empty_derived {
            return;
        }
        self.steps += 1;
        match s {
            Step::Delete(c) => {
                self.report.deletions += 1;
                match self.db.delete(c, self.keep_reasons) {
                    None => self.report.missing_deletions += 1,
                    Some(true) => self.report.reason_deletions += 1,
                    Some(false) => {}
                }
            }
            Step::Add(c) => {
                self.report.lemmas += 1;
                let maxv = c.iter().map(|l| l.unsigned_abs() as usize).max().unwrap_or(0);
                self.db.grow(maxv);
                if self.db.top_conflict {
                    self.report.trivial_lemmas += 1;
                } else if self.db.rup(c) {
                    // RUP
                } else if !c.is_empty() && self.db.rat(c) {
                    self.report.rat_lemmas += 1;
                } else {
                    self.failed = Some(CheckError::NotImplied { step: self.steps, lemma: c.clone() });
                    return;
                }
                if c.is_empty() {
                    self.empty_derived = true;
                }
                self.db.add(c);
            }
        }
    }

    pub fn finish(self) -> Result<Report, CheckError> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        if !self.empty_derived {
            return Err(CheckError::NoEmptyClause);
        }
        Ok(self.report)
    }
}

/// Check a proof given as a list of steps.
pub fn check(cnf: &Cnf, steps: &[Step]) -> Result<Report, CheckError> {
    let mut c = Checker::new(cnf);
    for s in steps {
        c.step(s);
    }
    c.finish()
}

/// Check a text or binary DRAT proof read from `r`.
pub fn check_reader<R: Read>(cnf: &Cnf, r: R) -> Result<Report, CheckError> {
    let mut c = Checker::new(cnf);
    for_each_step(r, |s| {
        c.step(&s);
        c.failed.is_none() && !c.empty_derived
    })?;
    c.finish()
}

/// Parse a DRAT stream (text or binary), calling `f` for each step until it returns `false`.
pub fn for_each_step<R: Read, F: FnMut(Step) -> bool>(r: R, mut f: F) -> Result<(), CheckError> {
    let mut br = std::io::BufReader::with_capacity(1 << 20, r);
    let first = {
        let buf = br.fill_buf().map_err(|e| CheckError::Parse(e.to_string()))?;
        buf.first().copied()
    };
    match first {
        None => Ok(()),
        Some(b'a') => parse_binary(br, f),
        Some(_) => {
            let mut line = String::new();
            let mut cur: Vec<i32> = Vec::new();
            let mut del = false;
            let mut lineno = 0u64;
            loop {
                line.clear();
                let n = br.read_line(&mut line).map_err(|e| CheckError::Parse(e.to_string()))?;
                if n == 0 {
                    break;
                }
                lineno += 1;
                let t = line.trim();
                if t.is_empty() || t.starts_with('c') {
                    continue;
                }
                for tok in t.split_whitespace() {
                    if tok == "d" {
                        if !cur.is_empty() {
                            return Err(CheckError::Parse(format!("line {lineno}: 'd' inside a clause")));
                        }
                        del = true;
                        continue;
                    }
                    let l: i64 =
                        tok.parse().map_err(|_| CheckError::Parse(format!("line {lineno}: bad token {tok:?}")))?;
                    if l.unsigned_abs() > i32::MAX as u64 {
                        return Err(CheckError::Parse(format!("line {lineno}: literal out of range")));
                    }
                    if l == 0 {
                        let c = std::mem::take(&mut cur);
                        let s = if del { Step::Delete(c) } else { Step::Add(c) };
                        del = false;
                        if !f(s) {
                            return Ok(());
                        }
                    } else {
                        cur.push(l as i32);
                    }
                }
            }
            if !cur.is_empty() || del {
                return Err(CheckError::Parse("unterminated last step".into()));
            }
            Ok(())
        }
    }
}

fn parse_binary<R: BufRead, F: FnMut(Step) -> bool>(mut br: R, mut f: F) -> Result<(), CheckError> {
    let mut byte = [0u8; 1];
    loop {
        match br.read(&mut byte) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(e) => return Err(CheckError::Parse(e.to_string())),
        }
        let del = match byte[0] {
            b'a' => false,
            b'd' => true,
            b => return Err(CheckError::Parse(format!("binary DRAT: bad step byte 0x{b:02x}"))),
        };
        let mut c = Vec::new();
        loop {
            let mut x: u64 = 0;
            let mut shift = 0;
            loop {
                if br.read(&mut byte).map_err(|e| CheckError::Parse(e.to_string()))? == 0 {
                    return Err(CheckError::Parse("binary DRAT: truncated literal".into()));
                }
                x |= ((byte[0] & 0x7f) as u64) << shift;
                if byte[0] & 0x80 == 0 {
                    break;
                }
                shift += 7;
                if shift > 35 {
                    return Err(CheckError::Parse("binary DRAT: literal too long".into()));
                }
            }
            if x == 0 {
                break;
            }
            let v = (x >> 1) as i64;
            if v > i32::MAX as i64 {
                return Err(CheckError::Parse("binary DRAT: literal out of range".into()));
            }
            c.push(if x & 1 == 1 { -(v as i32) } else { v as i32 });
        }
        if !f(if del { Step::Delete(c) } else { Step::Add(c) }) {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cnf(nvars: u32, cl: &[&[i32]]) -> Cnf {
        Cnf { nvars, clauses: cl.iter().map(|c| c.to_vec()).collect() }
    }

    #[test]
    fn simple_rup_proof() {
        // (x1 v x2)(x1 v -x2)(-x1 v x2)(-x1 v -x2)
        let f = cnf(2, &[&[1, 2], &[1, -2], &[-1, 2], &[-1, -2]]);
        assert!(check(&f, &[Step::Add(vec![1]), Step::Add(vec![])]).is_ok());
        // The empty clause is RUP from the start here too (x1 is not unit, so no).
        assert_eq!(check(&f, &[Step::Add(vec![])]), Err(CheckError::NotImplied { step: 1, lemma: vec![] }));
        assert_eq!(check(&f, &[Step::Add(vec![1])]), Err(CheckError::NoEmptyClause));
    }

    #[test]
    fn rat_lemma_accepted_and_bad_lemma_rejected() {
        // Formula: (-1 v 2). Lemma (3 v ...) on a fresh variable is RAT trivially.
        let f = cnf(2, &[&[-1, 2], &[1, 2], &[-2, 1], &[-1, -2]]);
        let r = check(&f, &[Step::Add(vec![3]), Step::Add(vec![2]), Step::Add(vec![])]).unwrap();
        assert_eq!(r.rat_lemmas, 1);
        // Satisfiable formula: no proof can derive the empty clause.
        let g = cnf(3, &[&[1, 2], &[-1, 3]]);
        assert!(check(&g, &[Step::Add(vec![-3]), Step::Add(vec![])]).is_err());
    }

    #[test]
    fn deletion_of_reason_rebuilds_top_level() {
        // (1)(-1 v 2)(-2 v 3)(-3): UNSAT by UP. Delete (1) first; then the empty
        // clause must no longer be RUP.
        let f = cnf(3, &[&[1], &[-1, 2], &[-2, 3], &[-3]]);
        assert!(check(&f, &[Step::Add(vec![])]).is_ok());
        assert!(check(&f, &[Step::Delete(vec![1]), Step::Add(vec![])]).is_err());
        // Deleting a clause that is not there is counted, not fatal.
        let r = check(&f, &[Step::Delete(vec![1, 2, 3]), Step::Add(vec![])]).unwrap();
        assert_eq!(r.missing_deletions, 1);
    }

    #[test]
    fn text_and_binary_parsers_agree() {
        let text = "1 -2 0\nd 1 -2 0\nc comment\n-3 0\n0\n";
        let mut a = Vec::new();
        for_each_step(text.as_bytes(), |s| {
            a.push(s);
            true
        })
        .unwrap();
        assert_eq!(a, vec![Step::Add(vec![1, -2]), Step::Delete(vec![1, -2]), Step::Add(vec![-3]), Step::Add(vec![])]);
        // Binary: lit l -> 2|l| + (l<0)
        let bin: Vec<u8> = vec![b'a', 2, 5, 0, b'd', 2, 5, 0, b'a', 7, 0, b'a', 0];
        let mut b = Vec::new();
        for_each_step(&bin[..], |s| {
            b.push(s);
            true
        })
        .unwrap();
        assert_eq!(a, b);
    }

    /// Pigeonhole PHP(3,2) with a hand-made resolution-style RUP proof.
    #[test]
    fn pigeonhole_3_2() {
        // var(p,h) = 2p + h + 1, p in 0..3, h in 0..2
        let v = |p: i32, h: i32| 2 * p + h + 1;
        let mut cl: Vec<Vec<i32>> = Vec::new();
        for p in 0..3 {
            cl.push(vec![v(p, 0), v(p, 1)]);
        }
        for h in 0..2 {
            for p in 0..3 {
                for q in p + 1..3 {
                    cl.push(vec![-v(p, h), -v(q, h)]);
                }
            }
        }
        let f = Cnf { nvars: 6, clauses: cl };
        // If pigeon 0 in hole 0, pigeons 1 and 2 both go to hole 1: conflict. So -v(0,0) is RUP.
        let proof = vec![Step::Add(vec![-v(0, 0)]), Step::Add(vec![-v(0, 1)]), Step::Add(vec![])];
        assert!(check(&f, &proof).is_ok());
        // The empty clause alone is not RUP from the formula.
        assert!(check(&f, &proof[2..]).is_err());
        // PHP(2,2) is satisfiable: "pigeon 0 is not in hole 0" is not RUP (and not RAT).
        let mut cl2: Vec<Vec<i32>> = Vec::new();
        for p in 0..2 {
            cl2.push(vec![v(p, 0), v(p, 1)]);
        }
        for h in 0..2 {
            cl2.push(vec![-v(0, h), -v(1, h)]);
        }
        let g = Cnf { nvars: 4, clauses: cl2 };
        assert!(
            matches!(check(&g, &[Step::Add(vec![-v(0, 0), v(1, 1)])]), Err(CheckError::NotImplied { .. })) == false
        );
        assert!(matches!(
            check(&g, &[Step::Add(vec![-v(0, 0)]), Step::Add(vec![])]),
            Err(CheckError::NotImplied { step: 1, .. })
        ));
    }
}
