//! A forward DRUP/DRAT proof checker.
//!
//! The checker reads a CNF formula and a clausal proof (text or binary DRAT). Each added
//! lemma must be a reverse unit propagation (RUP) consequence of the current clause set,
//! or else a resolution asymmetric tautology (RAT) on its first literal. The proof is
//! accepted when the empty clause is derived (explicitly, or because unit propagation at
//! the top level runs into a conflict).
//!
//! Soundness rests on one invariant: "if the formula is satisfiable then so is the
//! current clause set". RUP and RAT additions keep it, and so does deleting a clause. The
//! checker may *ignore* a deletion (it keeps a superset of the clauses the proof claims to
//! have), which keeps it as well; it does so for clauses that are the reason of a
//! top-level assignment, so every top-level assignment stays implied by the clause set.
//!
//! Checking is forward and complete (every lemma is checked, none is skipped), with two
//! watched literals per clause.

use std::collections::HashMap;
use std::fmt;
use std::io::{self, BufRead, Read};

const NONE: u32 = u32::MAX;

/// Counters reported after a run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Clauses read from the CNF.
    pub original: u64,
    /// Lemmas added by the proof.
    pub lemmas: u64,
    /// Lemmas accepted by RUP.
    pub rup: u64,
    /// Lemmas accepted by RAT.
    pub rat: u64,
    /// Lemmas that were tautologies or satisfied at the top level.
    pub trivial: u64,
    /// Lemmas accepted after the clause set had become inconsistent.
    pub after_conflict: u64,
    /// Deletions applied.
    pub deleted: u64,
    /// Deletions ignored because the clause is the reason of a top-level assignment.
    pub deletions_ignored: u64,
    /// Deletions of clauses that are not in the clause set.
    pub deletions_missing: u64,
}

/// Why a proof was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// A lemma is neither RUP nor RAT; `step` counts proof steps from 1.
    LemmaNotImplied {
        /// Proof step (additions and deletions counted from 1).
        step: u64,
        /// The lemma as written in the proof.
        lemma: Vec<i32>,
    },
    /// The proof ended without deriving the empty clause.
    NoEmptyClause,
    /// The input could not be parsed.
    Parse(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::LemmaNotImplied { step, lemma } => {
                write!(f, "proof step {step}: lemma {lemma:?} is neither RUP nor RAT")
            }
            Failure::NoEmptyClause => f.write_str("the proof does not derive the empty clause"),
            Failure::Parse(m) => write!(f, "parse error: {m}"),
        }
    }
}

impl std::error::Error for Failure {}

struct Clause {
    lits: Vec<u32>,
    deleted: bool,
}

#[derive(Clone, Copy)]
struct Watch {
    cref: u32,
    blocker: u32,
}


/// The checker state: a clause database with two watched literals and a top-level trail.
pub struct Checker {
    val: Vec<i8>,
    reason: Vec<u32>,
    trail: Vec<u32>,
    qhead: usize,
    clauses: Vec<Clause>,
    watches: Vec<Vec<Watch>>,
    table: HashMap<u64, Vec<u32>>,
    mark: Vec<bool>,
    inconsistent: bool,
    /// Counters.
    pub stats: Stats,
}

#[inline]
fn lit_of(x: i32) -> u32 {
    (x.unsigned_abs() << 1) | (x < 0) as u32
}

#[inline]
fn dimacs_of(l: u32) -> i32 {
    let v = (l >> 1) as i32;
    if l & 1 == 1 { -v } else { v }
}

#[inline]
fn mix(l: u32) -> u64 {
    let mut z = (l as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

impl Checker {
    /// An empty clause database.
    pub fn new() -> Checker {
        Checker {
            val: vec![0; 2],
            reason: vec![NONE],
            trail: Vec::new(),
            qhead: 0,
            clauses: Vec::new(),
            watches: vec![Vec::new(), Vec::new()],
            table: HashMap::new(),
            mark: vec![false; 2],
            inconsistent: false,
            stats: Stats::default(),
        }
    }

    /// True once the empty clause has been derived.
    pub fn is_inconsistent(&self) -> bool {
        self.inconsistent
    }

    fn ensure_var(&mut self, var: u32) {
        let need = 2 * (var as usize + 1);
        if self.val.len() < need {
            self.val.resize(need, 0);
            self.mark.resize(need, false);
            self.watches.resize_with(need, Vec::new);
            self.reason.resize(var as usize + 1, NONE);
        }
    }

    /// Literals of a DIMACS clause, deduplicated and sorted; `None` for a tautology.
    fn normalize(&mut self, lits: &[i32]) -> Option<Vec<u32>> {
        let mut v: Vec<u32> = lits.iter().map(|&x| lit_of(x)).collect();
        v.sort_unstable();
        v.dedup();
        for w in v.windows(2) {
            if w[0] ^ 1 == w[1] {
                return None;
            }
        }
        if let Some(&m) = v.last() {
            self.ensure_var(m >> 1);
        }
        Some(v)
    }

    #[inline]
    fn assign(&mut self, l: u32, cref: u32) {
        self.val[l as usize] = 1;
        self.val[(l ^ 1) as usize] = -1;
        self.reason[(l >> 1) as usize] = cref;
        self.trail.push(l);
    }

    fn backtrack(&mut self, to: usize) {
        for &l in &self.trail[to..] {
            self.val[l as usize] = 0;
            self.val[(l ^ 1) as usize] = 0;
        }
        self.trail.truncate(to);
        self.qhead = to;
    }

    /// Unit propagation; returns true on conflict.
    fn propagate(&mut self) -> bool {
        while self.qhead < self.trail.len() {
            let p = self.trail[self.qhead];
            self.qhead += 1;
            let fl = p ^ 1; // the literal that just became false
            let mut ws = std::mem::take(&mut self.watches[fl as usize]);
            let mut i = 0;
            let mut j = 0;
            let mut conflict = false;
            while i < ws.len() {
                let w = ws[i];
                i += 1;
                let c = &mut self.clauses[w.cref as usize];
                if c.deleted {
                    continue;
                }
                if self.val[w.blocker as usize] == 1 {
                    ws[j] = w;
                    j += 1;
                    continue;
                }
                let lits = &mut c.lits;
                if lits[0] == fl {
                    lits.swap(0, 1);
                }
                let first = lits[0];
                if first != w.blocker && self.val[first as usize] == 1 {
                    ws[j] = Watch { cref: w.cref, blocker: first };
                    j += 1;
                    continue;
                }
                let mut moved = false;
                for k in 2..lits.len() {
                    if self.val[lits[k] as usize] != -1 {
                        lits.swap(1, k);
                        self.watches[lits[1] as usize].push(Watch { cref: w.cref, blocker: first });
                        moved = true;
                        break;
                    }
                }
                if moved {
                    continue;
                }
                ws[j] = Watch { cref: w.cref, blocker: first };
                j += 1;
                if self.val[first as usize] == -1 {
                    conflict = true;
                    while i < ws.len() {
                        ws[j] = ws[i];
                        i += 1;
                        j += 1;
                    }
                    break;
                }
                // unit
                self.val[first as usize] = 1;
                self.val[(first ^ 1) as usize] = -1;
                self.reason[(first >> 1) as usize] = w.cref;
                self.trail.push(first);
            }
            ws.truncate(j);
            self.watches[fl as usize] = ws;
            if conflict {
                return true;
            }
        }
        false
    }

    /// Store a clause (already normalized) and attach it at the top level.
    fn store(&mut self, lits: Vec<u32>) {
        let cref = self.clauses.len() as u32;
        let h = lits.iter().fold(0u64, |a, &l| a.wrapping_add(mix(l)));
        self.table.entry(h).or_default().push(cref);
        let mut lits = lits;
        if self.inconsistent {
            self.clauses.push(Clause { lits, deleted: false });
            return;
        }
        // move non-false literals to the front
        let mut nf = 0;
        let mut satisfied = false;
        for k in 0..lits.len() {
            let v = self.val[lits[k] as usize];
            if v == 1 {
                satisfied = true;
            }
            if v != -1 {
                lits.swap(nf, k);
                nf += 1;
            }
        }
        if satisfied {
            // true at the top level forever: never needs a watch
            self.clauses.push(Clause { lits, deleted: false });
            return;
        }
        match nf {
            0 => {
                self.clauses.push(Clause { lits, deleted: false });
                self.inconsistent = true;
            }
            1 => {
                let u = lits[0];
                self.clauses.push(Clause { lits, deleted: false });
                self.assign(u, cref);
                if self.propagate() {
                    self.inconsistent = true;
                }
            }
            _ => {
                self.watches[lits[0] as usize].push(Watch { cref, blocker: lits[1] });
                self.watches[lits[1] as usize].push(Watch { cref, blocker: lits[0] });
                self.clauses.push(Clause { lits, deleted: false });
            }
        }
    }

    /// Add a clause of the formula.
    pub fn add_original(&mut self, lits: &[i32]) {
        self.stats.original += 1;
        if let Some(v) = self.normalize(lits) {
            self.store(v);
        }
    }

    /// RUP test of normalized `lits` against the current clause set.
    fn rup(&mut self, lits: &[u32]) -> bool {
        let mark = self.trail.len();
        for &l in lits {
            match self.val[l as usize] {
                1 => {
                    self.backtrack(mark);
                    return true;
                }
                0 => self.assign(l ^ 1, NONE),
                _ => {}
            }
        }
        let c = self.propagate();
        self.backtrack(mark);
        c
    }

    /// Check a lemma; on success it is added to the clause set.
    pub fn add_lemma(&mut self, step: u64, lits: &[i32]) -> Result<(), Failure> {
        self.stats.lemmas += 1;
        if self.inconsistent {
            self.stats.after_conflict += 1;
            if let Some(v) = self.normalize(lits) {
                self.store(v);
            }
            return Ok(());
        }
        let Some(v) = self.normalize(lits) else {
            self.stats.trivial += 1;
            return Ok(());
        };
        if v.iter().any(|&l| self.val[l as usize] == 1) {
            self.stats.trivial += 1;
            self.store(v);
            return Ok(());
        }
        if self.rup(&v) {
            self.stats.rup += 1;
            self.store(v);
            return Ok(());
        }
        // RAT on the first literal as written in the proof
        if let Some(&first) = lits.first() {
            let p = lit_of(first);
            if self.rat(&v, p) {
                self.stats.rat += 1;
                self.store(v);
                return Ok(());
            }
        }
        Err(Failure::LemmaNotImplied { step, lemma: lits.to_vec() })
    }

    fn rat(&mut self, lemma: &[u32], p: u32) -> bool {
        let np = p ^ 1;
        let candidates: Vec<u32> = (0..self.clauses.len() as u32)
            .filter(|&c| {
                let cl = &self.clauses[c as usize];
                !cl.deleted && cl.lits.contains(&np)
            })
            .collect();
        for c in candidates {
            let mut r: Vec<u32> = lemma.to_vec();
            r.extend(self.clauses[c as usize].lits.iter().copied().filter(|&l| l != np));
            r.sort_unstable();
            r.dedup();
            if r.windows(2).any(|w| w[0] ^ 1 == w[1]) {
                continue; // tautological resolvent
            }
            if !self.rup(&r) {
                return false;
            }
        }
        true
    }

    /// Apply a deletion (see the module documentation for which ones are ignored).
    pub fn delete(&mut self, lits: &[i32]) {
        let Some(v) = self.normalize(lits) else {
            self.stats.deletions_missing += 1;
            return;
        };
        let h = v.iter().fold(0u64, |a, &l| a.wrapping_add(mix(l)));
        for &l in &v {
            self.mark[l as usize] = true;
        }
        let mut found = None;
        if let Some(list) = self.table.get(&h) {
            for (pos, &c) in list.iter().enumerate() {
                let cl = &self.clauses[c as usize];
                if cl.lits.len() == v.len() && cl.lits.iter().all(|&l| self.mark[l as usize]) {
                    found = Some((pos, c));
                    break;
                }
            }
        }
        for &l in &v {
            self.mark[l as usize] = false;
        }
        let Some((pos, c)) = found else {
            self.stats.deletions_missing += 1;
            return;
        };
        let is_reason = self.clauses[c as usize]
            .lits
            .iter()
            .any(|&l| self.val[l as usize] == 1 && self.reason[(l >> 1) as usize] == c);
        if is_reason {
            self.stats.deletions_ignored += 1;
            return;
        }
        let list = self.table.get_mut(&h).unwrap();
        list.swap_remove(pos);
        if list.is_empty() {
            self.table.remove(&h);
        }
        let cl = &mut self.clauses[c as usize];
        cl.deleted = true;
        cl.lits = Vec::new();
        self.stats.deleted += 1;
    }

    /// Feed a whole proof; `Ok` when the empty clause has been derived.
    pub fn check_proof<R: Read>(&mut self, proof: R) -> Result<(), Failure> {
        let mut reader = io::BufReader::with_capacity(1 << 20, proof);
        let binary = {
            let buf = reader.fill_buf().map_err(|e| Failure::Parse(e.to_string()))?;
            is_binary(buf)
        };
        let mut step = 0u64;
        let mut lits = Vec::new();
        let next = |reader: &mut io::BufReader<R>, lits: &mut Vec<i32>| -> Result<Option<bool>, Failure> {
            if binary { read_binary_step(reader, lits) } else { read_text_step(reader, lits) }
        };
        while let Some(is_delete) = next(&mut reader, &mut lits)? {
            step += 1;
            if is_delete {
                if !self.inconsistent {
                    self.delete(&lits);
                }
            } else {
                self.add_lemma(step, &lits)?;
                if self.inconsistent {
                    // the empty clause follows; later steps cannot change that
                    return Ok(());
                }
                if lits.is_empty() {
                    // the empty lemma passed RUP only if propagation conflicts, which
                    // sets `inconsistent`; reaching here means it did not
                    return Err(Failure::LemmaNotImplied { step, lemma: vec![] });
                }
            }
        }
        if self.inconsistent { Ok(()) } else { Err(Failure::NoEmptyClause) }
    }
}

fn is_binary(buf: &[u8]) -> bool {
    if buf.first() == Some(&b'a') {
        return true;
    }
    buf.iter().take(1024).any(|&b| !(b.is_ascii_graphic() || b.is_ascii_whitespace()))
}

fn read_byte<R: Read>(r: &mut io::BufReader<R>) -> Result<Option<u8>, Failure> {
    let buf = r.fill_buf().map_err(|e| Failure::Parse(e.to_string()))?;
    if buf.is_empty() {
        return Ok(None);
    }
    let b = buf[0];
    r.consume(1);
    Ok(Some(b))
}

/// One text DRAT step into `lits`; `Some(true)` for a deletion, `None` at end of input.
fn read_text_step<R: Read>(r: &mut io::BufReader<R>, lits: &mut Vec<i32>) -> Result<Option<bool>, Failure> {
    lits.clear();
    let mut is_delete = false;
    let mut started = false;
    loop {
        // skip whitespace
        let b = loop {
            match read_byte(r)? {
                None => {
                    return if started { Err(Failure::Parse("proof ends inside a step".into())) } else { Ok(None) };
                }
                Some(b) if b.is_ascii_whitespace() => continue,
                Some(b) => break b,
            }
        };
        if b == b'c' && !started {
            // comment line
            loop {
                match read_byte(r)? {
                    None | Some(b'\n') => break,
                    _ => {}
                }
            }
            continue;
        }
        if b == b'd' && !started {
            is_delete = true;
            started = true;
            continue;
        }
        started = true;
        let (neg, mut cur) = match b {
            b'-' => (true, None),
            b'0'..=b'9' => (false, Some((b - b'0') as i64)),
            _ => return Err(Failure::Parse(format!("unexpected byte {:?}", b as char))),
        };
        loop {
            match read_byte(r)? {
                Some(d @ b'0'..=b'9') => {
                    let v = cur.unwrap_or(0) * 10 + (d - b'0') as i64;
                    if v > i32::MAX as i64 {
                        return Err(Failure::Parse("literal out of range".into()));
                    }
                    cur = Some(v);
                }
                Some(b) if b.is_ascii_whitespace() => break,
                None => break,
                Some(b) => return Err(Failure::Parse(format!("unexpected byte {:?}", b as char))),
            }
        }
        let v = cur.ok_or_else(|| Failure::Parse("lone '-'".into()))? as i32;
        if v == 0 {
            return Ok(Some(is_delete));
        }
        lits.push(if neg { -v } else { v });
    }
}

fn read_binary_step<R: Read>(r: &mut io::BufReader<R>, lits: &mut Vec<i32>) -> Result<Option<bool>, Failure> {
    lits.clear();
    let is_delete = match read_byte(r)? {
        None => return Ok(None),
        Some(b'a') => false,
        Some(b'd') => true,
        Some(b) => return Err(Failure::Parse(format!("binary DRAT: bad step byte {b:#x}"))),
    };
    loop {
        let mut u: u64 = 0;
        let mut shift = 0;
        loop {
            let b = read_byte(r)?.ok_or_else(|| Failure::Parse("binary DRAT: truncated".into()))?;
            u |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 35 {
                return Err(Failure::Parse("binary DRAT: literal too long".into()));
            }
        }
        if u == 0 {
            return Ok(Some(is_delete));
        }
        let v = (u >> 1) as i64;
        if v > i32::MAX as i64 {
            return Err(Failure::Parse("binary DRAT: literal out of range".into()));
        }
        lits.push(if u & 1 == 1 { -(v as i32) } else { v as i32 });
    }
}

/// Parse a DIMACS CNF and feed its clauses to `checker`. Returns the declared
/// `(variables, clauses)`.
pub fn read_cnf<R: Read>(checker: &mut Checker, input: R) -> Result<(u32, u64), Failure> {
    let reader = io::BufReader::with_capacity(1 << 20, input);
    let mut header = None;
    let mut cur: Vec<i32> = Vec::new();
    let mut count = 0u64;
    for line in reader.lines() {
        let line = line.map_err(|e| Failure::Parse(e.to_string()))?;
        let t = line.trim();
        if t.is_empty() || t.starts_with('c') || t.starts_with('%') {
            continue;
        }
        if t.starts_with('p') {
            let f: Vec<&str> = t.split_whitespace().collect();
            if f.len() != 4 || f[1] != "cnf" {
                return Err(Failure::Parse(format!("bad header `{t}`")));
            }
            let v = f[2].parse::<u32>().map_err(|_| Failure::Parse("bad header".into()))?;
            let c = f[3].parse::<u64>().map_err(|_| Failure::Parse("bad header".into()))?;
            header = Some((v, c));
            continue;
        }
        for tok in t.split_whitespace() {
            let x: i32 = tok.parse().map_err(|_| Failure::Parse(format!("bad literal `{tok}`")))?;
            if x == 0 {
                checker.add_original(&cur);
                cur.clear();
                count += 1;
            } else {
                cur.push(x);
            }
        }
    }
    if !cur.is_empty() {
        return Err(Failure::Parse("last clause is not terminated by 0".into()));
    }
    let (v, c) = header.ok_or_else(|| Failure::Parse("missing `p cnf` header".into()))?;
    if c != count {
        return Err(Failure::Parse(format!("header declares {c} clauses, file has {count}")));
    }
    Ok((v, c))
}

/// Convert an internal literal back to DIMACS (used in tests and diagnostics).
pub fn to_dimacs(l: u32) -> i32 {
    dimacs_of(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checker(cnf: &[&[i32]]) -> Checker {
        let mut c = Checker::new();
        for cl in cnf {
            c.add_original(cl);
        }
        c
    }

    // all four clauses over two variables
    const TWO: &[&[i32]] = &[&[1, 2], &[-1, 2], &[1, -2], &[-1, -2]];

    #[test]
    fn accepts_simple_rup_proof() {
        let mut c = checker(TWO);
        assert!(c.check_proof("2 0\n0\n".as_bytes()).is_ok());
        assert_eq!(c.stats.rup, 1);
    }

    #[test]
    fn rejects_non_implied_lemma() {
        // (1 2) (-1 3): the lemma 1 is not RUP, and not RAT either (resolvent 1 3)
        let mut c = checker(&[&[1, 2], &[-1, 3]]);
        let r = c.check_proof("1 0\n0\n".as_bytes());
        assert!(matches!(r, Err(Failure::LemmaNotImplied { step: 1, .. })), "{r:?}");
    }

    #[test]
    fn rejects_proof_without_empty_clause() {
        let mut c = checker(&[&[1, 2], &[-1, 2]]);
        assert_eq!(c.check_proof("2 0\n".as_bytes()), Err(Failure::NoEmptyClause));
        let mut c = checker(&[&[1, 2], &[-1, 2]]);
        assert!(c.check_proof("2 0\n0\n".as_bytes()).is_err());
    }

    #[test]
    fn deletion_of_used_clause_breaks_later_steps() {
        // after deleting (1 2), the lemma 2 is no longer RUP from (-1 2) alone
        let mut c = checker(&[&[1, 2], &[-1, 2], &[1, -2], &[-1, -2]]);
        let r = c.check_proof("d 2 1 0\n2 0\n0\n".as_bytes());
        assert!(r.is_err(), "{r:?}");
        assert_eq!(c.stats.deleted, 1);
    }

    #[test]
    fn accepts_rat_lemma() {
        // x3 is a fresh variable: the clause (3) is RAT on 3 (no clause contains -3)
        let mut c = checker(TWO);
        assert!(c.check_proof("3 0\n2 0\n0\n".as_bytes()).is_ok());
        assert_eq!(c.stats.rat, 1);
    }

    #[test]
    fn binary_proof() {
        // a 2 0 ; a 0   ->  0x61 0x04 0x00 0x61 0x00
        let mut c = checker(TWO);
        assert!(c.check_proof(&[0x61u8, 0x04, 0x00, 0x61, 0x00][..]).is_ok());
    }

    #[test]
    fn pigeonhole_3_into_2() {
        // p_{i,h}: pigeon i in hole h; var = 2*i + h + 1, i in 0..3, h in 0..2
        let v = |i: i32, h: i32| 2 * i + h + 1;
        let mut cnf: Vec<Vec<i32>> = (0..3).map(|i| vec![v(i, 0), v(i, 1)]).collect();
        for h in 0..2 {
            for i in 0..3 {
                for j in i + 1..3 {
                    cnf.push(vec![-v(i, h), -v(j, h)]);
                }
            }
        }
        let refs: Vec<&[i32]> = cnf.iter().map(|c| c.as_slice()).collect();
        // a hand-made RUP proof: pigeon 0 not in hole 0, then not in hole 1
        let proof = "-1 0\n-2 0\n0\n";
        let mut c = checker(&refs);
        let r = c.check_proof(proof.as_bytes());
        assert!(r.is_ok(), "{r:?}");
        // in PHP(3,2) propagation from any single literal already conflicts
        let mut c = checker(&refs);
        assert!(c.check_proof("1 0\n0\n".as_bytes()).is_ok());
        assert_eq!((c.stats.rup, c.stats.rat), (1, 0));
        // but a satisfiable formula with a wrong lemma is caught at that step
        let mut c = checker(&refs[..5]);
        assert!(matches!(c.check_proof("-1 0\n-2 0\n0\n".as_bytes()), Err(Failure::LemmaNotImplied { .. })));
    }
}
