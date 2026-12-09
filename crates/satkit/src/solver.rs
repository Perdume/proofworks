//! The CDCL solver.
//!
//! Conflict-driven clause learning in the MiniSat / Glucose line:
//!
//! - two watched literals (binary clauses in their own watch lists, blocking literals for the rest);
//! - first-UIP learning with recursive clause minimization;
//! - EVSIDS decisions (activity decay 0.8 rising to 0.95) and phase saving;
//! - Glucose restarts (recent LBD average against the global one, blocked when the trail is
//!   unusually long) or Luby restarts;
//! - learned clauses in three tiers by LBD (core <= 2 kept forever, tier 2 <= 6 kept while
//!   used, the rest halved by activity every 2,000 + 300k conflicts);
//! - assumptions and incremental solving: clauses can be added between calls and learned
//!   clauses are kept; an UNSAT answer under assumptions comes with the failed assumptions;
//! - level-0 simplification (satisfied clauses removed, false literals stripped);
//! - DRAT logging of every learned, strengthened and deleted clause.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use crate::heap::VarHeap;
use crate::lit::{Lit, MAX_VAR, Var};
use crate::proof::{DratBuffer, DratFormat, ProofSink};

const NONE: u32 = u32::MAX;
/// Clause header: `[len, flags | lbd << 8, activity (f32 bits)]`.
const HDR: usize = 3;
const F_LEARNT: u32 = 1;
const F_DELETED: u32 = 2;
const F_USED: u32 = 4;
const TIER_SHIFT: u32 = 3;
const TIER_MASK: u32 = 3 << TIER_SHIFT;
const TIER_CORE: u32 = 0;
const TIER_MID: u32 = 1;
const TIER_LOCAL: u32 = 2;

/// Answer of a solve call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// A model was found ([`Solver::model`]).
    Sat,
    /// No model (under the assumptions, if any: see [`Solver::failed_assumptions`]).
    Unsat,
    /// Stopped by a limit or the terminate callback before an answer.
    Unknown,
}

/// How the solver restarts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restarts {
    /// Glucose: restart when the last 50 learned clauses have a worse LBD than the run so far
    /// (by a factor 0.8), postponed while the trail is 1.4 times longer than usual.
    Glucose,
    /// Luby sequence times 100 conflicts.
    Luby,
}

/// Tuning knobs. `Config::default()` is what the gates measure.
#[derive(Clone, Debug)]
pub struct Config {
    /// Restart strategy.
    pub restarts: Restarts,
    /// Final variable activity decay (EVSIDS). Starts at 0.8 and rises by 0.01 every 5,000
    /// conflicts until it reaches this value.
    pub var_decay: f64,
    /// Learned clause activity decay.
    pub clause_decay: f32,
    /// Phase of a variable never assigned before (`false` = negative, like MiniSat).
    pub initial_phase: bool,
    /// Conflicts before the first reduction of the learned clause database.
    pub reduce_first: u64,
    /// Added to the interval after each reduction.
    pub reduce_increment: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            restarts: Restarts::Glucose,
            var_decay: 0.95,
            clause_decay: 0.999,
            initial_phase: false,
            reduce_first: 2000,
            reduce_increment: 300,
        }
    }
}

/// Budgets for one solve call (counted from the start of the call).
#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    /// Stop after this many conflicts.
    pub conflicts: Option<u64>,
    /// Stop after this many propagated literals.
    pub propagations: Option<u64>,
}

/// Counters since the solver was created.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// Solve calls.
    pub solves: u64,
    /// Conflicts.
    pub conflicts: u64,
    /// Decisions (assumptions not included).
    pub decisions: u64,
    /// Literals propagated.
    pub propagations: u64,
    /// Restarts.
    pub restarts: u64,
    /// Learned clauses (units included).
    pub learned: u64,
    /// Literals in learned clauses after minimization.
    pub learned_literals: u64,
    /// Literals removed by minimization.
    pub minimized_literals: u64,
    /// Learned clause database reductions.
    pub reductions: u64,
    /// Clauses deleted (reductions and level-0 simplification).
    pub deleted: u64,
    /// Level-0 simplifications.
    pub simplifications: u64,
}

#[derive(Clone, Copy)]
struct Watch {
    cref: u32,
    blocker: Lit,
}

#[derive(Clone, Copy)]
struct BinWatch {
    other: Lit,
    cref: u32,
}

/// Fixed-size window with a running sum (Glucose's bounded queue).
struct Window {
    buf: Vec<u32>,
    cap: usize,
    head: usize,
    sum: u64,
}

impl Window {
    fn new(cap: usize) -> Self {
        Window { buf: Vec::with_capacity(cap), cap, head: 0, sum: 0 }
    }
    fn push(&mut self, x: u32) {
        if self.buf.len() < self.cap {
            self.buf.push(x);
        } else {
            self.sum -= self.buf[self.head] as u64;
            self.buf[self.head] = x;
            self.head = (self.head + 1) % self.cap;
        }
        self.sum += x as u64;
    }
    fn full(&self) -> bool {
        self.buf.len() == self.cap
    }
    fn avg(&self) -> f64 {
        if self.buf.is_empty() { 0.0 } else { self.sum as f64 / self.buf.len() as f64 }
    }
    fn clear(&mut self) {
        self.buf.clear();
        self.head = 0;
        self.sum = 0;
    }
}

enum Proof {
    Off,
    Buffer(DratBuffer),
    Sink(Box<dyn ProofSink>),
}

enum Search {
    Sat,
    Unsat,
    Restart,
    Stop,
}

/// A CDCL SAT solver. See the [crate documentation](crate) for an example.
pub struct Solver {
    config: Config,
    nvars: usize,
    /// Per literal: 1 true, -1 false, 0 unassigned.
    vals: Vec<i8>,
    level: Vec<u32>,
    reason: Vec<u32>,
    phase: Vec<bool>,
    seen: Vec<u8>,
    activity: Vec<f64>,
    heap: VarHeap,
    var_inc: f64,
    var_decay: f64,
    cla_inc: f32,

    arena: Vec<u32>,
    wasted: usize,
    originals: Vec<u32>,
    learnts: Vec<u32>,
    watches: Vec<Vec<Watch>>,
    bins: Vec<Vec<BinWatch>>,

    trail: Vec<Lit>,
    trail_lim: Vec<usize>,
    qhead: usize,
    ok: bool,
    empty_logged: bool,

    assumptions: Vec<Lit>,
    failed: Vec<Lit>,
    model: Vec<bool>,
    has_model: bool,

    lbd_window: Window,
    trail_window: Window,
    lbd_sum: f64,
    luby_index: u64,
    restart_conflicts: u64,
    next_reduce: u64,
    reduce_interval: u64,
    next_tier_check: u64,
    simp_assigns: usize,
    simp_props: u64,

    learnt: Vec<Lit>,
    stack: Vec<Lit>,
    toclear: Vec<Lit>,
    level_stamp: Vec<u64>,
    stamp: u64,

    proof: Proof,
    stats: Stats,
}

impl Default for Solver {
    fn default() -> Self {
        Solver::new()
    }
}

impl Solver {
    /// A solver with [`Config::default`].
    pub fn new() -> Self {
        Solver::with_config(Config::default())
    }

    /// A solver with the given configuration.
    pub fn with_config(config: Config) -> Self {
        let reduce_first = config.reduce_first.max(1);
        Solver {
            config,
            nvars: 0,
            vals: Vec::new(),
            level: Vec::new(),
            reason: Vec::new(),
            phase: Vec::new(),
            seen: Vec::new(),
            activity: Vec::new(),
            heap: VarHeap::new(),
            var_inc: 1.0,
            var_decay: 0.8,
            cla_inc: 1.0,
            arena: Vec::new(),
            wasted: 0,
            originals: Vec::new(),
            learnts: Vec::new(),
            watches: Vec::new(),
            bins: Vec::new(),
            trail: Vec::new(),
            trail_lim: Vec::new(),
            qhead: 0,
            ok: true,
            empty_logged: false,
            assumptions: Vec::new(),
            failed: Vec::new(),
            model: Vec::new(),
            has_model: false,
            lbd_window: Window::new(50),
            trail_window: Window::new(5000),
            lbd_sum: 0.0,
            luby_index: 0,
            restart_conflicts: 0,
            next_reduce: reduce_first,
            reduce_interval: reduce_first,
            next_tier_check: 10_000,
            simp_assigns: 0,
            simp_props: 0,
            learnt: Vec::new(),
            stack: Vec::new(),
            toclear: Vec::new(),
            level_stamp: vec![0],
            stamp: 0,
            proof: Proof::Off,
            stats: Stats::default(),
        }
    }

    // ----------------------------------------------------------------- variables

    /// A fresh variable.
    pub fn new_var(&mut self) -> Var {
        let v = Var::new(self.nvars as u32);
        self.reserve_vars(self.nvars + 1);
        v
    }

    /// Make sure variables `0..n` exist.
    pub fn reserve_vars(&mut self, n: usize) {
        assert!(n <= MAX_VAR as usize, "too many variables");
        if n <= self.nvars {
            return;
        }
        let old = self.nvars;
        self.nvars = n;
        self.vals.resize(2 * n, 0);
        self.level.resize(n, 0);
        self.reason.resize(n, NONE);
        self.phase.resize(n, self.config.initial_phase);
        self.seen.resize(n, 0);
        self.activity.resize(n, 0.0);
        self.watches.resize_with(2 * n, Vec::new);
        self.bins.resize_with(2 * n, Vec::new);
        self.heap.grow(n);
        for v in old..n {
            self.heap.insert(v, &self.activity);
        }
    }

    /// Number of variables.
    pub fn num_vars(&self) -> usize {
        self.nvars
    }

    /// Number of original (problem) clauses currently stored; satisfied ones are dropped.
    pub fn num_clauses(&self) -> usize {
        self.originals.len()
    }

    /// Number of learned clauses currently kept (units excluded).
    pub fn num_learnts(&self) -> usize {
        self.learnts.len()
    }

    /// Set the phase the next decision on `v` tries first (until the solver saves another).
    pub fn set_phase(&mut self, v: Var, positive: bool) {
        self.reserve_vars(v.index() + 1);
        self.phase[v.index()] = positive;
    }

    /// Raise `v` in the decision order.
    pub fn bump(&mut self, v: Var, times: u32) {
        self.reserve_vars(v.index() + 1);
        for _ in 0..times {
            self.bump_var(v.index());
        }
    }

    /// Counters.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// `false` once the clauses are known to be unsatisfiable without assumptions.
    pub fn is_ok(&self) -> bool {
        self.ok
    }

    /// The value of `l` fixed at decision level 0 (implied by the clauses alone), if any.
    pub fn fixed(&self, l: Lit) -> Option<bool> {
        if l.vi() >= self.nvars || self.vals[l.code()] == 0 || self.level[l.vi()] != 0 {
            return None;
        }
        Some(self.vals[l.code()] == 1)
    }

    // ----------------------------------------------------------------- proof

    /// Record a DRAT proof in memory from now on. Call before adding clauses.
    pub fn record_proof(&mut self, format: DratFormat) {
        self.proof = Proof::Buffer(DratBuffer::new(format));
    }

    /// Send proof steps to `sink` from now on. Call before adding clauses.
    pub fn set_proof_sink(&mut self, sink: Box<dyn ProofSink>) {
        self.proof = Proof::Sink(sink);
    }

    /// The proof recorded by [`Solver::record_proof`] so far.
    pub fn proof(&self) -> Option<&DratBuffer> {
        match &self.proof {
            Proof::Buffer(b) => Some(b),
            _ => None,
        }
    }

    /// Stop recording and hand back the in-memory proof.
    pub fn take_proof(&mut self) -> Option<DratBuffer> {
        match core::mem::replace(&mut self.proof, Proof::Off) {
            Proof::Buffer(b) => Some(b),
            other => {
                self.proof = other;
                None
            }
        }
    }

    /// Stop logging and hand back the sink given to [`Solver::set_proof_sink`].
    pub fn take_proof_sink(&mut self) -> Option<Box<dyn ProofSink>> {
        match core::mem::replace(&mut self.proof, Proof::Off) {
            Proof::Sink(s) => Some(s),
            other => {
                self.proof = other;
                None
            }
        }
    }

    #[inline]
    fn logging(&self) -> bool {
        !matches!(self.proof, Proof::Off)
    }

    fn log_add(&mut self, clause: &[Lit]) {
        match &mut self.proof {
            Proof::Off => {}
            Proof::Buffer(b) => b.add(clause),
            Proof::Sink(s) => s.add(clause),
        }
    }

    fn log_delete(&mut self, clause: &[Lit]) {
        match &mut self.proof {
            Proof::Off => {}
            Proof::Buffer(b) => b.delete(clause),
            Proof::Sink(s) => s.delete(clause),
        }
    }

    fn log_clause(&mut self, cref: u32, delete: bool) {
        if !self.logging() {
            return;
        }
        let c = cref as usize;
        let len = self.arena[c] as usize;
        let tmp: Vec<Lit> = self.arena[c + HDR..c + HDR + len].iter().map(|&x| Lit(x)).collect();
        if delete { self.log_delete(&tmp) } else { self.log_add(&tmp) }
    }

    fn set_unsat(&mut self) {
        self.ok = false;
        if !self.empty_logged {
            self.empty_logged = true;
            self.log_add(&[]);
        }
    }

    // ----------------------------------------------------------------- clauses

    /// Add a clause. Returns `false` when the clauses have become unsatisfiable (then every
    /// later call returns `false` too). Variables are created as needed. Can be called between
    /// solve calls (incremental solving).
    pub fn add_clause(&mut self, clause: &[Lit]) -> bool {
        if !self.ok {
            return false;
        }
        self.cancel_until(0);
        let mut tmp: Vec<Lit> = clause.to_vec();
        if let Some(m) = tmp.iter().map(|l| l.vi()).max() {
            self.reserve_vars(m + 1);
        }
        tmp.sort_unstable();
        tmp.dedup();
        for w in tmp.windows(2) {
            if w[0] == !w[1] {
                return true; // tautology
            }
        }
        let mut shortened = false;
        let mut j = 0;
        for i in 0..tmp.len() {
            match self.vals[tmp[i].code()] {
                1 => return true,
                -1 => shortened = true,
                _ => {
                    tmp[j] = tmp[i];
                    j += 1;
                }
            }
        }
        tmp.truncate(j);
        if shortened && !tmp.is_empty() {
            self.log_add(&tmp);
        }
        match tmp.len() {
            0 => {
                self.set_unsat();
                false
            }
            1 => {
                self.assign(tmp[0], NONE);
                if self.propagate() != NONE {
                    self.set_unsat();
                    return false;
                }
                true
            }
            _ => {
                let cref = self.alloc(&tmp, false, 0);
                self.attach(cref);
                self.originals.push(cref);
                true
            }
        }
    }

    /// Add a clause given in DIMACS numbers (`&[1, -2]`). Panics on 0.
    pub fn add_dimacs(&mut self, clause: &[i32]) -> bool {
        let lits = crate::lit::lits(clause);
        self.add_clause(&lits)
    }

    fn alloc(&mut self, lits: &[Lit], learnt: bool, lbd: u32) -> u32 {
        let cref = self.arena.len();
        assert!(cref + HDR + lits.len() < u32::MAX as usize, "clause arena full");
        let tier = if !learnt || lbd <= 2 {
            TIER_CORE
        } else if lbd <= 6 {
            TIER_MID
        } else {
            TIER_LOCAL
        };
        self.arena.push(lits.len() as u32);
        self.arena.push((learnt as u32) | (tier << TIER_SHIFT) | (lbd.min(0xff_ffff) << 8));
        self.arena.push(0f32.to_bits());
        self.arena.extend(lits.iter().map(|l| l.0));
        cref as u32
    }

    fn attach(&mut self, cref: u32) {
        let c = cref as usize;
        let len = self.arena[c] as usize;
        let l0 = Lit(self.arena[c + HDR]);
        let l1 = Lit(self.arena[c + HDR + 1]);
        if len == 2 {
            self.bins[l0.code()].push(BinWatch { other: l1, cref });
            self.bins[l1.code()].push(BinWatch { other: l0, cref });
        } else {
            self.watches[l0.code()].push(Watch { cref, blocker: l1 });
            self.watches[l1.code()].push(Watch { cref, blocker: l0 });
        }
    }

    #[inline]
    fn flags(&self, c: usize) -> u32 {
        self.arena[c + 1]
    }

    fn locked(&self, cref: u32) -> bool {
        let c = cref as usize;
        let len = self.arena[c] as usize;
        for k in 0..len.min(2) {
            let l = Lit(self.arena[c + HDR + k]);
            if self.vals[l.code()] == 1 && self.reason[l.vi()] == cref {
                return true;
            }
        }
        false
    }

    fn mark_deleted(&mut self, cref: u32) {
        let c = cref as usize;
        self.log_clause(cref, true);
        self.arena[c + 1] |= F_DELETED;
        self.wasted += HDR + self.arena[c] as usize;
        self.stats.deleted += 1;
    }

    // ----------------------------------------------------------------- assignment

    #[inline]
    fn decision_level(&self) -> usize {
        self.trail_lim.len()
    }

    #[inline]
    fn assign(&mut self, p: Lit, reason: u32) {
        let v = p.vi();
        self.vals[p.code()] = 1;
        self.vals[(!p).code()] = -1;
        self.level[v] = self.trail_lim.len() as u32;
        self.reason[v] = reason;
        self.trail.push(p);
    }

    fn cancel_until(&mut self, lvl: usize) {
        if self.trail_lim.len() <= lvl {
            return;
        }
        let start = self.trail_lim[lvl];
        for i in (start..self.trail.len()).rev() {
            let p = self.trail[i];
            let v = p.vi();
            self.vals[p.code()] = 0;
            self.vals[(!p).code()] = 0;
            self.reason[v] = NONE;
            self.phase[v] = p.is_positive();
            self.heap.insert(v, &self.activity);
        }
        self.trail.truncate(start);
        self.qhead = start;
        self.trail_lim.truncate(lvl);
    }

    /// Unit propagation. Returns the conflicting clause or `NONE`.
    fn propagate(&mut self) -> u32 {
        let Solver { vals, level, reason, trail, trail_lim, qhead, arena, watches, bins, stats, .. } = self;
        let dl = trail_lim.len() as u32;
        while *qhead < trail.len() {
            let p = trail[*qhead];
            *qhead += 1;
            stats.propagations += 1;
            let fl = !p;

            // Binary clauses.
            for bw in bins[fl.code()].iter() {
                let o = bw.other;
                match vals[o.code()] {
                    1 => {}
                    -1 => return bw.cref,
                    _ => {
                        vals[o.code()] = 1;
                        vals[(!o).code()] = -1;
                        level[o.vi()] = dl;
                        reason[o.vi()] = bw.cref;
                        trail.push(o);
                    }
                }
            }

            // Longer clauses.
            let mut ws = core::mem::take(&mut watches[fl.code()]);
            let n = ws.len();
            let (mut i, mut j) = (0usize, 0usize);
            let mut confl = NONE;
            'next: while i < n {
                let w = ws[i];
                i += 1;
                if vals[w.blocker.code()] == 1 {
                    ws[j] = w;
                    j += 1;
                    continue;
                }
                let c = w.cref as usize;
                let len = arena[c] as usize;
                let cl = &mut arena[c + HDR..c + HDR + len];
                if cl[0] == fl.0 {
                    cl[0] = cl[1];
                    cl[1] = fl.0;
                }
                let first = Lit(cl[0]);
                let nw = Watch { cref: w.cref, blocker: first };
                if first != w.blocker && vals[first.code()] == 1 {
                    ws[j] = nw;
                    j += 1;
                    continue;
                }
                for k in 2..len {
                    let lk = cl[k];
                    if vals[lk as usize] != -1 {
                        cl[1] = lk;
                        cl[k] = fl.0;
                        watches[lk as usize].push(nw);
                        continue 'next;
                    }
                }
                ws[j] = nw;
                j += 1;
                if vals[first.code()] == -1 {
                    confl = w.cref;
                    while i < n {
                        ws[j] = ws[i];
                        j += 1;
                        i += 1;
                    }
                } else {
                    vals[first.code()] = 1;
                    vals[(!first).code()] = -1;
                    level[first.vi()] = dl;
                    reason[first.vi()] = w.cref;
                    trail.push(first);
                }
            }
            ws.truncate(j);
            // Nothing was pushed onto fl's own list meanwhile (a new watch is never false).
            watches[fl.code()] = ws;
            if confl != NONE {
                return confl;
            }
        }
        NONE
    }

    // ----------------------------------------------------------------- activity

    fn bump_var(&mut self, v: usize) {
        self.activity[v] += self.var_inc;
        if self.activity[v] > 1e100 {
            for a in self.activity.iter_mut() {
                *a *= 1e-100;
            }
            self.var_inc *= 1e-100;
        }
        self.heap.increased(v, &self.activity);
    }

    fn bump_clause(&mut self, c: usize) {
        let a = f32::from_bits(self.arena[c + 2]) + self.cla_inc;
        self.arena[c + 2] = a.to_bits();
        if a > 1e20 {
            for &cr in &self.learnts {
                let x = f32::from_bits(self.arena[cr as usize + 2]) * 1e-20;
                self.arena[cr as usize + 2] = x.to_bits();
            }
            self.cla_inc *= 1e-20;
        }
    }

    fn lbd_of(&mut self, c: Option<usize>) -> u32 {
        self.stamp += 1;
        let need = self.trail_lim.len() + 1;
        if self.level_stamp.len() < need {
            self.level_stamp.resize(need, 0);
        }
        let mut n = 0;
        let (start, len) = match c {
            Some(c) => (c + HDR, self.arena[c] as usize),
            None => (0, self.learnt.len()),
        };
        for k in 0..len {
            let l = match c {
                Some(_) => Lit(self.arena[start + k]),
                None => self.learnt[k],
            };
            let lv = self.level[l.vi()] as usize;
            if self.level_stamp[lv] != self.stamp {
                self.level_stamp[lv] = self.stamp;
                n += 1;
            }
        }
        n
    }

    // ----------------------------------------------------------------- analysis

    /// First-UIP conflict analysis. Leaves the learned clause in `self.learnt` (asserting
    /// literal first, a literal of the backjump level second) and returns the backjump level
    /// and the LBD.
    fn analyze(&mut self, mut confl: u32) -> (usize, u32) {
        self.learnt.clear();
        self.learnt.push(Lit(0));
        let cur = self.decision_level() as u32;
        let mut path = 0u32;
        let mut p = Lit(NONE);
        let mut index = self.trail.len();
        loop {
            let c = confl as usize;
            let fl = self.flags(c);
            if fl & F_LEARNT != 0 {
                self.bump_clause(c);
                self.arena[c + 1] |= F_USED;
                let old = fl >> 8;
                if old > 2 {
                    let nl = self.lbd_of(Some(c));
                    if nl + 1 < old {
                        let tier = (self.arena[c + 1] & TIER_MASK) >> TIER_SHIFT;
                        let nt = if nl <= 2 {
                            TIER_CORE
                        } else if nl <= 6 {
                            TIER_MID
                        } else {
                            tier
                        };
                        let nt = nt.min(tier);
                        self.arena[c + 1] = (self.arena[c + 1] & 0xff & !TIER_MASK) | (nt << TIER_SHIFT) | (nl << 8);
                    }
                }
            }
            let len = self.arena[c] as usize;
            for k in 0..len {
                let q = Lit(self.arena[c + HDR + k]);
                if q == p {
                    continue;
                }
                let v = q.vi();
                if self.seen[v] == 0 && self.level[v] > 0 {
                    self.bump_var(v);
                    self.seen[v] = 1;
                    if self.level[v] >= cur {
                        path += 1;
                    } else {
                        self.learnt.push(q);
                    }
                }
            }
            loop {
                index -= 1;
                if self.seen[self.trail[index].vi()] != 0 {
                    break;
                }
            }
            p = self.trail[index];
            confl = self.reason[p.vi()];
            self.seen[p.vi()] = 0;
            path -= 1;
            if path == 0 {
                break;
            }
        }
        self.learnt[0] = !p;

        // Recursive minimization (MiniSat ccmin_mode 2).
        self.toclear.clear();
        self.toclear.extend_from_slice(&self.learnt);
        let mut abstract_levels = 0u32;
        for k in 1..self.learnt.len() {
            abstract_levels |= 1 << (self.level[self.learnt[k].vi()] & 31);
        }
        let before = self.learnt.len();
        let mut j = 1;
        for i in 1..self.learnt.len() {
            let l = self.learnt[i];
            if self.reason[l.vi()] == NONE || !self.redundant(l, abstract_levels) {
                self.learnt[j] = l;
                j += 1;
            }
        }
        self.learnt.truncate(j);
        self.stats.minimized_literals += (before - j) as u64;
        for k in 0..self.toclear.len() {
            let v = self.toclear[k].vi();
            self.seen[v] = 0;
        }

        // Backjump level: the highest level among the other literals, moved to index 1.
        let bt = if self.learnt.len() == 1 {
            0
        } else {
            let mut mi = 1;
            for k in 2..self.learnt.len() {
                if self.level[self.learnt[k].vi()] > self.level[self.learnt[mi].vi()] {
                    mi = k;
                }
            }
            self.learnt.swap(1, mi);
            self.level[self.learnt[1].vi()] as usize
        };
        let lbd = self.lbd_of(None);
        (bt, lbd)
    }

    /// Is `p` implied by the other literals of the learned clause (through reasons whose
    /// literals all have levels in the clause)?
    fn redundant(&mut self, p: Lit, abstract_levels: u32) -> bool {
        self.stack.clear();
        self.stack.push(p);
        let top = self.toclear.len();
        while let Some(q) = self.stack.pop() {
            let c = self.reason[q.vi()] as usize;
            let len = self.arena[c] as usize;
            for k in 0..len {
                let l = Lit(self.arena[c + HDR + k]);
                let v = l.vi();
                if v == q.vi() || self.seen[v] != 0 || self.level[v] == 0 {
                    continue;
                }
                if self.reason[v] != NONE && (1u32 << (self.level[v] & 31)) & abstract_levels != 0 {
                    self.seen[v] = 1;
                    self.stack.push(l);
                    self.toclear.push(l);
                } else {
                    for k in top..self.toclear.len() {
                        let v = self.toclear[k].vi();
                        self.seen[v] = 0;
                    }
                    self.toclear.truncate(top);
                    return false;
                }
            }
        }
        true
    }

    /// The assumptions responsible for `a` (an assumption) being false.
    fn analyze_final(&mut self, a: Lit) {
        self.failed.clear();
        self.failed.push(a);
        if self.decision_level() == 0 {
            return;
        }
        self.seen[a.vi()] = 1;
        let start = self.trail_lim[0];
        for i in (start..self.trail.len()).rev() {
            let x = self.trail[i].vi();
            if self.seen[x] == 0 {
                continue;
            }
            let r = self.reason[x];
            if r == NONE {
                // A decision below the assumption levels is an assumption.
                self.failed.push(self.trail[i]);
            } else {
                let c = r as usize;
                let len = self.arena[c] as usize;
                for k in 0..len {
                    let v = Lit(self.arena[c + HDR + k]).vi();
                    if v != x && self.level[v] > 0 {
                        self.seen[v] = 1;
                    }
                }
            }
            self.seen[x] = 0;
        }
        self.seen[a.vi()] = 0;
    }

    // ----------------------------------------------------------------- database

    fn reduce_db(&mut self) {
        self.stats.reductions += 1;
        let mut local: Vec<u32> = Vec::new();
        for &cr in &self.learnts {
            let f = self.flags(cr as usize);
            if f & F_DELETED == 0 && (f & TIER_MASK) >> TIER_SHIFT == TIER_LOCAL {
                local.push(cr);
            }
        }
        // Least active first; among equals, higher LBD first.
        local.sort_unstable_by(|&a, &b| {
            let fa = f32::from_bits(self.arena[a as usize + 2]);
            let fb = f32::from_bits(self.arena[b as usize + 2]);
            fa.partial_cmp(&fb)
                .unwrap_or(core::cmp::Ordering::Equal)
                .then_with(|| (self.arena[b as usize + 1] >> 8).cmp(&(self.arena[a as usize + 1] >> 8)))
        });
        let target = local.len() / 2;
        let mut removed = 0;
        for &cr in &local {
            if removed >= target {
                break;
            }
            if !self.locked(cr) {
                self.mark_deleted(cr);
                removed += 1;
            }
        }
        let arena = &self.arena;
        self.learnts.retain(|&cr| arena[cr as usize + 1] & F_DELETED == 0);
        self.collect_garbage();
    }

    /// Tier-2 clauses unused since the last check move to the local tier.
    fn tier_check(&mut self) {
        for &cr in &self.learnts {
            let c = cr as usize;
            let f = self.arena[c + 1];
            if (f & TIER_MASK) >> TIER_SHIFT == TIER_MID {
                if f & F_USED == 0 {
                    self.arena[c + 1] = (f & !TIER_MASK) | (TIER_LOCAL << TIER_SHIFT);
                } else {
                    self.arena[c + 1] = f & !F_USED;
                }
            }
        }
    }

    /// Remove satisfied clauses and false literals at level 0.
    fn simplify(&mut self) {
        debug_assert_eq!(self.decision_level(), 0);
        self.stats.simplifications += 1;
        let mut tmp: Vec<Lit> = Vec::new();
        for which in 0..2 {
            let list =
                if which == 0 { core::mem::take(&mut self.originals) } else { core::mem::take(&mut self.learnts) };
            let mut kept = Vec::with_capacity(list.len());
            for cr in list {
                let c = cr as usize;
                if self.arena[c + 1] & F_DELETED != 0 {
                    continue;
                }
                let len = self.arena[c] as usize;
                let mut sat = false;
                let mut nfalse = 0;
                for k in 0..len {
                    match self.vals[self.arena[c + HDR + k] as usize] {
                        1 => {
                            sat = true;
                            break;
                        }
                        -1 => nfalse += 1,
                        _ => {}
                    }
                }
                if sat {
                    self.mark_deleted(cr);
                    continue;
                }
                if nfalse > 0 {
                    tmp.clear();
                    for k in 0..len {
                        let l = Lit(self.arena[c + HDR + k]);
                        if self.vals[l.code()] == 0 {
                            tmp.push(l);
                        }
                    }
                    debug_assert!(tmp.len() >= 2, "a unit or empty clause survived propagation");
                    self.log_add(&tmp);
                    self.log_clause(cr, true);
                    for (k, l) in tmp.iter().enumerate() {
                        self.arena[c + HDR + k] = l.0;
                    }
                    self.arena[c] = tmp.len() as u32;
                    self.wasted += nfalse;
                }
                kept.push(cr);
            }
            if which == 0 {
                self.originals = kept;
            } else {
                self.learnts = kept;
            }
        }
        self.collect_garbage();
        self.simp_assigns = self.trail.len();
        self.simp_props = self.stats.propagations + self.arena.len() as u64;
    }

    /// Compact the arena and rebuild every watch list.
    fn collect_garbage(&mut self) {
        let lim = self.trail_lim.first().copied().unwrap_or(self.trail.len());
        for i in 0..lim {
            let v = self.trail[i].vi();
            self.reason[v] = NONE;
        }
        let mut fresh: Vec<u32> = Vec::with_capacity(self.arena.len().saturating_sub(self.wasted) + 16);
        for which in 0..2 {
            let list = if which == 0 { &mut self.originals } else { &mut self.learnts };
            for cr in list.iter_mut() {
                let c = *cr as usize;
                let len = self.arena[c] as usize;
                let nc = fresh.len() as u32;
                fresh.extend_from_slice(&self.arena[c..c + HDR + len]);
                self.arena[c] = nc; // forwarding address
                *cr = nc;
            }
        }
        for i in lim..self.trail.len() {
            let v = self.trail[i].vi();
            let r = self.reason[v];
            if r != NONE {
                self.reason[v] = self.arena[r as usize];
            }
        }
        self.arena = fresh;
        self.wasted = 0;
        for w in self.watches.iter_mut() {
            w.clear();
        }
        for w in self.bins.iter_mut() {
            w.clear();
        }
        for which in 0..2 {
            let n = if which == 0 { self.originals.len() } else { self.learnts.len() };
            for k in 0..n {
                let cr = if which == 0 { self.originals[k] } else { self.learnts[k] };
                self.attach(cr);
            }
        }
    }

    // ----------------------------------------------------------------- search

    /// Solve the clauses.
    pub fn solve(&mut self) -> Status {
        self.solve_limited(&[], Limits::default(), None)
    }

    /// Solve under assumptions: literals forced true for this call only. On `Unsat`,
    /// [`Solver::failed_assumptions`] holds a subset of the assumptions that is already
    /// contradictory (empty when the clauses alone are unsatisfiable).
    pub fn solve_with(&mut self, assumptions: &[Lit]) -> Status {
        self.solve_limited(assumptions, Limits::default(), None)
    }

    /// Solve with budgets and a terminate callback, polled about every 16 conflicts and at
    /// each restart; returning `true` stops the search with [`Status::Unknown`].
    pub fn solve_limited(
        &mut self,
        assumptions: &[Lit],
        limits: Limits,
        mut terminate: Option<&mut dyn FnMut() -> bool>,
    ) -> Status {
        self.stats.solves += 1;
        self.failed.clear();
        self.has_model = false;
        if !self.ok {
            return Status::Unsat;
        }
        if let Some(m) = assumptions.iter().map(|l| l.vi()).max() {
            self.reserve_vars(m + 1);
        }
        self.assumptions.clear();
        self.assumptions.extend_from_slice(assumptions);
        let conflict_limit = limits.conflicts.map(|c| self.stats.conflicts.saturating_add(c));
        let prop_limit = limits.propagations.map(|p| self.stats.propagations.saturating_add(p));
        let status = loop {
            if let Some(t) = terminate.as_mut() {
                if t() {
                    break Status::Unknown;
                }
            }
            match self.search(conflict_limit, prop_limit, &mut terminate) {
                Search::Sat => break Status::Sat,
                Search::Unsat => break Status::Unsat,
                Search::Stop => break Status::Unknown,
                Search::Restart => {
                    self.stats.restarts += 1;
                }
            }
        };
        if status == Status::Sat {
            self.model.clear();
            self.model.extend((0..self.nvars).map(|v| self.vals[2 * v] == 1));
            self.has_model = true;
        }
        self.cancel_until(0);
        status
    }

    fn restart_due(&mut self) -> bool {
        match self.config.restarts {
            Restarts::Glucose => {
                if self.lbd_window.full() && self.stats.conflicts > 0 {
                    let global = self.lbd_sum / self.stats.conflicts as f64;
                    if self.lbd_window.avg() * 0.8 > global {
                        self.lbd_window.clear();
                        return true;
                    }
                }
                false
            }
            Restarts::Luby => {
                let limit = (luby(2.0, self.luby_index) * 100.0) as u64;
                if self.restart_conflicts >= limit {
                    self.luby_index += 1;
                    self.restart_conflicts = 0;
                    return true;
                }
                false
            }
        }
    }

    fn search(
        &mut self,
        conflict_limit: Option<u64>,
        prop_limit: Option<u64>,
        terminate: &mut Option<&mut dyn FnMut() -> bool>,
    ) -> Search {
        loop {
            let confl = self.propagate();
            if confl != NONE {
                self.stats.conflicts += 1;
                self.restart_conflicts += 1;
                if self.decision_level() == 0 {
                    self.set_unsat();
                    return Search::Unsat;
                }
                self.trail_window.push(self.trail.len() as u32);
                if self.config.restarts == Restarts::Glucose
                    && self.stats.conflicts > 10_000
                    && self.lbd_window.full()
                    && self.trail.len() as f64 > 1.4 * self.trail_window.avg()
                {
                    self.lbd_window.clear();
                }
                let (bt, lbd) = self.analyze(confl);
                self.lbd_window.push(lbd);
                self.lbd_sum += lbd as f64;
                self.cancel_until(bt);
                self.stats.learned += 1;
                self.stats.learned_literals += self.learnt.len() as u64;
                if self.logging() {
                    let tmp = core::mem::take(&mut self.learnt);
                    self.log_add(&tmp);
                    self.learnt = tmp;
                }
                if self.learnt.len() == 1 {
                    let l = self.learnt[0];
                    self.assign(l, NONE);
                } else {
                    let tmp = core::mem::take(&mut self.learnt);
                    let cref = self.alloc(&tmp, true, lbd);
                    self.learnt = tmp;
                    self.attach(cref);
                    self.learnts.push(cref);
                    self.bump_clause(cref as usize);
                    let l = self.learnt[0];
                    self.assign(l, cref);
                }
                self.var_inc /= self.var_decay;
                self.cla_inc /= self.config.clause_decay;
                if self.stats.conflicts % 5000 == 0 && self.var_decay < self.config.var_decay {
                    self.var_decay = (self.var_decay + 0.01).min(self.config.var_decay);
                }
                if self.stats.conflicts >= self.next_tier_check {
                    self.next_tier_check += 10_000;
                    self.tier_check();
                }
                if conflict_limit.is_some_and(|l| self.stats.conflicts >= l)
                    || prop_limit.is_some_and(|l| self.stats.propagations >= l)
                {
                    return Search::Stop;
                }
                if self.stats.conflicts % 16 == 0 {
                    if let Some(t) = terminate.as_mut() {
                        if t() {
                            return Search::Stop;
                        }
                    }
                }
            } else {
                if self.restart_due() {
                    self.cancel_until(0);
                    return Search::Restart;
                }
                if prop_limit.is_some_and(|l| self.stats.propagations >= l) {
                    return Search::Stop;
                }
                if self.decision_level() == 0
                    && self.trail.len() > self.simp_assigns
                    && self.stats.propagations >= self.simp_props
                {
                    self.simplify();
                }
                if self.stats.conflicts >= self.next_reduce {
                    self.reduce_interval += self.config.reduce_increment;
                    self.next_reduce = self.stats.conflicts + self.reduce_interval;
                    self.reduce_db();
                }
                let mut next = None;
                while self.decision_level() < self.assumptions.len() {
                    let a = self.assumptions[self.decision_level()];
                    match self.vals[a.code()] {
                        1 => self.trail_lim.push(self.trail.len()),
                        -1 => {
                            self.analyze_final(a);
                            return Search::Unsat;
                        }
                        _ => {
                            next = Some(a);
                            break;
                        }
                    }
                }
                let next = match next {
                    Some(a) => a,
                    None => {
                        let mut pick = None;
                        while let Some(v) = self.heap.pop(&self.activity) {
                            if self.vals[2 * v] == 0 {
                                pick = Some(Var(v as u32).lit(self.phase[v]));
                                break;
                            }
                        }
                        match pick {
                            Some(l) => {
                                self.stats.decisions += 1;
                                l
                            }
                            None => return Search::Sat,
                        }
                    }
                };
                self.trail_lim.push(self.trail.len());
                self.assign(next, NONE);
            }
        }
    }

    // ----------------------------------------------------------------- results

    /// The model of the last `Sat` answer: `model()[v]` is the value of variable `v`.
    /// Empty after any other answer.
    pub fn model(&self) -> &[bool] {
        if self.has_model { &self.model } else { &[] }
    }

    /// Value of `l` in the last model (`None` without a model or for an unknown variable).
    pub fn model_value(&self, l: Lit) -> Option<bool> {
        if !self.has_model {
            return None;
        }
        self.model.get(l.vi()).map(|&b| b == l.is_positive())
    }

    /// The model as DIMACS literals (`1 -2 3 ...`).
    pub fn model_dimacs(&self) -> Vec<i32> {
        self.model().iter().enumerate().map(|(v, &b)| if b { v as i32 + 1 } else { -(v as i32 + 1) }).collect()
    }

    /// After `Unsat` under assumptions: assumptions that cannot all hold together with the
    /// clauses. Empty when the clauses alone are unsatisfiable.
    pub fn failed_assumptions(&self) -> &[Lit] {
        &self.failed
    }
}

/// The Luby sequence 1 1 2 1 1 2 4 ... as powers of `y`.
fn luby(y: f64, mut x: u64) -> f64 {
    let (mut size, mut seq) = (1u64, 0i32);
    while size < x + 1 {
        seq += 1;
        size = 2 * size + 1;
    }
    while size - 1 != x {
        size = (size - 1) >> 1;
        seq -= 1;
        x %= size;
    }
    let mut r = 1.0;
    for _ in 0..seq {
        r *= y;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luby_sequence() {
        let s: Vec<u64> = (0..15).map(|i| luby(2.0, i) as u64).collect();
        assert_eq!(s, [1, 1, 2, 1, 1, 2, 4, 1, 1, 2, 1, 1, 2, 4, 8]);
    }
}
