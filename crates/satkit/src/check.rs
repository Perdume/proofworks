//! Checking answers without trusting the solver.
//!
//! - [`check_model`]: every clause has a true literal.
//! - [`check_drat`]: a forward DRAT checker for RUP proofs. Each added clause must follow
//!   from the formula and the clauses added before it by unit propagation (assign the
//!   negation of the clause, propagate, reach a conflict); the proof must reach the empty
//!   clause. This is what [`Solver`](crate::Solver) proofs contain. RAT steps (which the
//!   solver never writes) are rejected; use `drat-trim` for proofs from other tools.
//!
//! Deletions follow drat-trim's default: deleting a unit clause, or a clause that is the
//! reason for a literal fixed at the top level, is ignored (and counted). Ignoring a deletion
//! only keeps more clauses, so it can never make a wrong proof pass.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::fmt;

use crate::cnf::Cnf;
use crate::lit::Lit;
use crate::proof::parse_drat;

/// Does `model` satisfy every clause? `Err(i)` names the first falsified clause.
pub fn check_model(cnf: &Cnf, model: &[bool]) -> Result<(), usize> {
    match cnf.first_falsified(model) {
        None => Ok(()),
        Some(i) => Err(i),
    }
}

/// What a successful proof check saw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DratCheck {
    /// Clauses added by the proof.
    pub lemmas: u64,
    /// Deletions applied.
    pub deletions: u64,
    /// Deletions ignored (unit clauses, reasons of top-level literals, clauses not present).
    pub ignored_deletions: u64,
    /// Proof step (0-based, counting additions and deletions) at which the empty clause, or a
    /// top-level conflict, was reached. `None` if the formula alone propagates to a conflict.
    pub refuted_at: Option<u64>,
}

/// Why a proof was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DratError {
    /// The proof bytes are not DRAT.
    Parse {
        /// Byte offset.
        offset: usize,
        /// What is wrong.
        message: &'static str,
    },
    /// Step `step` adds a clause that unit propagation does not derive.
    NotRup {
        /// 0-based proof step.
        step: u64,
        /// The clause.
        clause: Vec<Lit>,
    },
    /// The proof ended without deriving the empty clause.
    NoRefutation {
        /// Clauses added by the proof.
        lemmas: u64,
    },
}

impl fmt::Display for DratError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DratError::Parse { offset, message } => write!(f, "proof byte {offset}: {message}"),
            DratError::NotRup { step, clause } => {
                write!(f, "proof step {step}: clause")?;
                for l in clause {
                    write!(f, " {l}")?;
                }
                write!(f, " 0 does not follow by unit propagation")
            }
            DratError::NoRefutation { lemmas } => {
                write!(f, "proof ends after {lemmas} lemmas without the empty clause")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for DratError {}

const NONE: u32 = u32::MAX;
const DELETED: u32 = 1;
const HDR: usize = 2;

struct Checker {
    vals: Vec<i8>,
    reason: Vec<u32>,
    trail: Vec<Lit>,
    qhead: usize,
    arena: Vec<u32>,
    watches: Vec<Vec<u32>>,
    index: BTreeMap<u64, Vec<u32>>,
    inconsistent: bool,
    tmp: Vec<Lit>,
}

fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn clause_hash(c: &[Lit]) -> u64 {
    let (mut s, mut x) = (0u64, 0u64);
    for l in c {
        let h = mix(l.0 as u64);
        s = s.wrapping_add(h);
        x ^= h.rotate_left(17);
    }
    mix(s ^ x.wrapping_mul(31) ^ c.len() as u64)
}

impl Checker {
    fn new() -> Self {
        Checker {
            vals: Vec::new(),
            reason: Vec::new(),
            trail: Vec::new(),
            qhead: 0,
            arena: Vec::new(),
            watches: Vec::new(),
            index: BTreeMap::new(),
            inconsistent: false,
            tmp: Vec::new(),
        }
    }

    fn grow(&mut self, c: &[Lit]) {
        if let Some(m) = c.iter().map(|l| l.vi()).max() {
            if m >= self.reason.len() {
                self.reason.resize(m + 1, NONE);
                self.vals.resize(2 * (m + 1), 0);
                self.watches.resize_with(2 * (m + 1), Vec::new);
            }
        }
    }

    #[inline]
    fn val(&self, l: Lit) -> i8 {
        self.vals[l.code()]
    }

    fn assign(&mut self, l: Lit, reason: u32) {
        self.vals[l.code()] = 1;
        self.vals[(!l).code()] = -1;
        self.reason[l.vi()] = reason;
        self.trail.push(l);
    }

    fn undo_to(&mut self, n: usize) {
        while self.trail.len() > n {
            let l = self.trail.pop().unwrap();
            self.vals[l.code()] = 0;
            self.vals[(!l).code()] = 0;
            self.reason[l.vi()] = NONE;
        }
        self.qhead = n;
    }

    /// Propagate; `true` on conflict.
    fn propagate(&mut self) -> bool {
        while self.qhead < self.trail.len() {
            let fl = !self.trail[self.qhead];
            self.qhead += 1;
            let mut ws = core::mem::take(&mut self.watches[fl.code()]);
            let n = ws.len();
            let (mut i, mut j) = (0, 0);
            let mut conflict = false;
            'next: while i < n {
                let cr = ws[i];
                i += 1;
                let c = cr as usize;
                if self.arena[c + 1] & DELETED != 0 {
                    continue; // dropped from this list
                }
                let b = c + HDR;
                if self.arena[b] == fl.0 {
                    self.arena.swap(b, b + 1);
                }
                let first = Lit(self.arena[b]);
                if self.val(first) == 1 {
                    ws[j] = cr;
                    j += 1;
                    continue;
                }
                let len = self.arena[c] as usize;
                for k in 2..len {
                    let lk = Lit(self.arena[b + k]);
                    if self.val(lk) != -1 {
                        self.arena.swap(b + 1, b + k);
                        self.watches[lk.code()].push(cr);
                        continue 'next;
                    }
                }
                ws[j] = cr;
                j += 1;
                if self.val(first) == -1 {
                    conflict = true;
                    while i < n {
                        ws[j] = ws[i];
                        j += 1;
                        i += 1;
                    }
                } else {
                    self.assign(first, cr);
                }
            }
            ws.truncate(j);
            self.watches[fl.code()] = ws;
            if conflict {
                return true;
            }
        }
        false
    }

    /// Normalize: sort, dedup. `None` for a tautology.
    fn normalize(c: &[Lit], out: &mut Vec<Lit>) -> bool {
        out.clear();
        out.extend_from_slice(c);
        out.sort_unstable();
        out.dedup();
        !out.windows(2).any(|w| w[0] == !w[1])
    }

    /// Add a clause to the database and propagate at the top level.
    fn add(&mut self, c: &[Lit]) {
        if self.inconsistent {
            return;
        }
        let mut tmp = core::mem::take(&mut self.tmp);
        if !Self::normalize(c, &mut tmp) {
            self.tmp = tmp;
            return;
        }
        self.grow(&tmp);
        // Order: true literals, then unassigned, then false.
        tmp.sort_by_key(|&l| match self.val(l) {
            1 => 0,
            0 => 1,
            _ => 2,
        });
        let cref = self.arena.len() as u32;
        self.arena.push(tmp.len() as u32);
        self.arena.push(0);
        self.arena.extend(tmp.iter().map(|l| l.0));
        self.index.entry(clause_hash(&tmp)).or_default().push(cref);
        match tmp.len() {
            0 => self.inconsistent = true,
            1 => match self.val(tmp[0]) {
                1 => {}
                0 => {
                    self.assign(tmp[0], cref);
                    if self.propagate() {
                        self.inconsistent = true;
                    }
                }
                _ => self.inconsistent = true,
            },
            _ => {
                self.watches[tmp[0].code()].push(cref);
                self.watches[tmp[1].code()].push(cref);
                match (self.val(tmp[0]), self.val(tmp[1])) {
                    (1, _) => {}
                    (0, -1) => {
                        self.assign(tmp[0], cref);
                        if self.propagate() {
                            self.inconsistent = true;
                        }
                    }
                    (-1, _) => self.inconsistent = true,
                    _ => {}
                }
            }
        }
        self.tmp = tmp;
    }

    /// Is `c` implied by unit propagation?
    fn rup(&mut self, c: &[Lit]) -> bool {
        if self.inconsistent {
            return true;
        }
        self.grow(c);
        let mark = self.trail.len();
        let mut ok = false;
        for &l in c {
            match self.val(l) {
                1 => {
                    ok = true;
                    break;
                }
                -1 => {}
                _ => self.assign(!l, NONE),
            }
        }
        if !ok {
            ok = self.propagate();
        }
        self.undo_to(mark);
        ok
    }

    /// Returns `false` when the deletion is ignored.
    fn delete(&mut self, c: &[Lit]) -> bool {
        let mut tmp = core::mem::take(&mut self.tmp);
        let found = if Self::normalize(c, &mut tmp) && tmp.len() > 1 { self.find(&tmp) } else { None };
        self.tmp = tmp;
        let Some((h, k, cref)) = found else { return false };
        let c = cref as usize;
        // A clause that is the reason for a top-level literal stays.
        let len = self.arena[c] as usize;
        for k in 0..len {
            let l = Lit(self.arena[c + HDR + k]);
            if self.val(l) == 1 && self.reason[l.vi()] == cref {
                return false;
            }
        }
        self.arena[c + 1] |= DELETED;
        let v = self.index.get_mut(&h).unwrap();
        v.swap_remove(k);
        if v.is_empty() {
            self.index.remove(&h);
        }
        true
    }

    fn find(&self, sorted: &[Lit]) -> Option<(u64, usize, u32)> {
        let h = clause_hash(sorted);
        let list = self.index.get(&h)?;
        for (k, &cr) in list.iter().enumerate().rev() {
            let c = cr as usize;
            let len = self.arena[c] as usize;
            if len != sorted.len() {
                continue;
            }
            let mut lits: Vec<Lit> = self.arena[c + HDR..c + HDR + len].iter().map(|&x| Lit(x)).collect();
            lits.sort_unstable();
            if lits == sorted {
                return Some((h, k, cr));
            }
        }
        None
    }
}

/// Check a DRAT proof (text or binary) of the unsatisfiability of `cnf`, RUP steps only.
pub fn check_drat(cnf: &Cnf, proof: &[u8]) -> Result<DratCheck, DratError> {
    let mut ch = Checker::new();
    for c in cnf.clauses() {
        ch.add(c);
    }
    let mut out = DratCheck::default();
    if ch.inconsistent {
        return Ok(out);
    }
    let mut step = 0u64;
    let mut failure: Option<DratError> = None;
    let parsed = parse_drat(proof, |delete, clause| {
        if failure.is_some() || out.refuted_at.is_some() {
            return;
        }
        if delete {
            if ch.delete(clause) {
                out.deletions += 1;
            } else {
                out.ignored_deletions += 1;
            }
        } else {
            out.lemmas += 1;
            if !ch.rup(clause) {
                failure = Some(DratError::NotRup { step, clause: clause.to_vec() });
                return;
            }
            ch.add(clause);
            if ch.inconsistent {
                out.refuted_at = Some(step);
            }
        }
        step += 1;
    });
    if let Err((offset, message)) = parsed {
        return Err(DratError::Parse { offset, message });
    }
    if let Some(e) = failure {
        return Err(e);
    }
    if out.refuted_at.is_none() {
        return Err(DratError::NoRefutation { lemmas: out.lemmas });
    }
    Ok(out)
}
