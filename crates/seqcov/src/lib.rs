//! Sequence covering arrays: event-order test suites with a checkable claim.
//!
//! A sequence covering array SCA(N; t, v) is a list of N orderings (rows) of
//! v events such that every ordered choice of t distinct events
//! `(e1, ..., et)` appears, in that order, as a subsequence of some row. N is
//! the number of tests that exercise every order of every t events, which is
//! what an event-order bug needs to show up (install order, API call order,
//! UI step order, device plug-in order).
//!
//! * [`verify`] recounts every t-tuple from row positions alone.
//! * [`generate`] builds rows greedily (each event inserted where it covers
//!   the most uncovered tuples), then deletes rows and repairs the gap by
//!   simulated annealing while the move budget lasts. Seed rows (tests you
//!   already have) are kept unchanged, and order constraints ("a always
//!   before b") are respected by every row; tuples that no valid row can
//!   contain are left out of the coverage requirement.
//! * [`best`] returns a stored array for sizes in the catalog (the smallest
//!   this crate knows, with exact values for t = 3 and v <= 10).
//!
//! The core is `no_std` + `alloc` and builds for wasm32. Everything is
//! deterministic for a given seed and move budget.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

mod catalog;
pub use catalog::{best, catalog_sizes, CatalogEntry, CATALOG};

/// Largest supported number of events.
pub const MAX_EVENTS: usize = 512;
/// Largest supported coverage table, `v^t` entries (64 Mi).
pub const MAX_TABLE: usize = 1 << 26;

/// A problem: `v` events named `0..v`, strength `t`, and order constraints.
#[derive(Clone, Debug)]
pub struct Spec {
    v: usize,
    t: usize,
    /// reach[a * v + b]: a must come before b (transitive closure).
    reach: Vec<bool>,
    before: Vec<(u16, u16)>,
}

/// Why a problem or a row was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// t must be at least 1 and at most v.
    Strength { t: usize, v: usize },
    /// v must be at most [`MAX_EVENTS`] and v^t at most [`MAX_TABLE`].
    TooLarge { t: usize, v: usize },
    /// An event index is out of range.
    Event(usize),
    /// The order constraints contain a cycle through this event.
    Cycle(usize),
    /// Row `row` is not a permutation of the v events.
    NotPermutation { row: usize },
    /// Row `row` puts `b` before `a` although `a` must come first.
    Violates { row: usize, a: u16, b: u16 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Strength { t, v } => write!(f, "strength t = {t} needs 1 <= t <= v = {v}"),
            Error::TooLarge { t, v } => {
                write!(f, "v = {v}, t = {t} is too large (v <= {MAX_EVENTS}, v^t <= {MAX_TABLE})")
            }
            Error::Event(e) => write!(f, "event index {e} is out of range"),
            Error::Cycle(e) => write!(f, "the order constraints have a cycle through event {e}"),
            Error::NotPermutation { row } => write!(f, "row {row} is not a permutation of the events"),
            Error::Violates { row, a, b } => {
                write!(f, "row {row} puts event {b} before event {a}, which must come first")
            }
        }
    }
}

impl Spec {
    /// `v` events, strength `t`, and constraints `(a, b)`: a before b in every row.
    pub fn new(v: usize, t: usize, before: &[(u16, u16)]) -> Result<Spec, Error> {
        if t == 0 || t > v {
            return Err(Error::Strength { t, v });
        }
        if v > MAX_EVENTS || table_size(v, t).is_none_or(|n| n > MAX_TABLE) {
            return Err(Error::TooLarge { t, v });
        }
        let mut reach = vec![false; v * v];
        for &(a, b) in before {
            let (a, b) = (a as usize, b as usize);
            if a >= v {
                return Err(Error::Event(a));
            }
            if b >= v {
                return Err(Error::Event(b));
            }
            if a == b {
                return Err(Error::Cycle(a));
            }
            reach[a * v + b] = true;
        }
        // Warshall closure (v <= 512).
        for k in 0..v {
            for i in 0..v {
                if reach[i * v + k] {
                    for j in 0..v {
                        if reach[k * v + j] {
                            reach[i * v + j] = true;
                        }
                    }
                }
            }
        }
        for i in 0..v {
            if reach[i * v + i] {
                return Err(Error::Cycle(i));
            }
        }
        Ok(Spec { v, t, reach, before: before.to_vec() })
    }

    /// Number of events.
    pub fn events(&self) -> usize {
        self.v
    }
    /// Strength.
    pub fn strength(&self) -> usize {
        self.t
    }
    /// The constraints as given.
    pub fn constraints(&self) -> &[(u16, u16)] {
        &self.before
    }
    /// True when `a` must come before `b` (directly or through other events).
    pub fn must_precede(&self, a: usize, b: usize) -> bool {
        self.reach[a * self.v + b]
    }

    /// True when some valid row contains the tuple in this order: no event
    /// later in the tuple is forced before an earlier one.
    pub fn feasible(&self, tuple: &[u16]) -> bool {
        for j in 0..tuple.len() {
            for i in 0..j {
                if tuple[i] == tuple[j] || self.must_precede(tuple[j] as usize, tuple[i] as usize) {
                    return false;
                }
            }
        }
        true
    }

    /// Number of feasible ordered t-tuples (the coverage requirement).
    pub fn feasible_tuples(&self) -> u64 {
        let mut n = 0u64;
        let mut tup = vec![0u16; self.t];
        each_tuple(self.v, self.t, &mut tup, 0, &mut |tp| {
            if self.feasible(tp) {
                n += 1;
            }
        });
        n
    }

    /// Checks that `row` is a permutation of the events that respects every
    /// constraint. `index` is only used in the error.
    pub fn check_row(&self, row: &[u16], index: usize) -> Result<(), Error> {
        if row.len() != self.v {
            return Err(Error::NotPermutation { row: index });
        }
        let mut seen = vec![false; self.v];
        for &e in row {
            let e = e as usize;
            if e >= self.v || seen[e] {
                return Err(Error::NotPermutation { row: index });
            }
            seen[e] = true;
        }
        let pos = positions(row);
        for &(a, b) in &self.before {
            if pos[a as usize] > pos[b as usize] {
                return Err(Error::Violates { row: index, a, b });
            }
        }
        Ok(())
    }

    fn idx(&self, tup: &[u16]) -> usize {
        let mut k = 0usize;
        for &e in tup {
            k = k * self.v + e as usize;
        }
        k
    }
}

fn table_size(v: usize, t: usize) -> Option<usize> {
    let mut n = 1usize;
    for _ in 0..t {
        n = n.checked_mul(v)?;
    }
    Some(n)
}

/// Every ordered tuple of `t` distinct events out of `v`, in lexicographic order.
fn each_tuple(v: usize, t: usize, tup: &mut [u16], depth: usize, f: &mut impl FnMut(&[u16])) {
    if depth == t {
        f(tup);
        return;
    }
    for e in 0..v as u16 {
        if tup[..depth].contains(&e) {
            continue;
        }
        tup[depth] = e;
        each_tuple(v, t, tup, depth + 1, f);
    }
}

/// `pos[e]` = index of event e in `row`.
pub fn positions(row: &[u16]) -> Vec<usize> {
    let mut pos = vec![0usize; row.len()];
    for (i, &e) in row.iter().enumerate() {
        pos[e as usize] = i;
    }
    pos
}

/// Result of [`verify`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Number of rows.
    pub rows: usize,
    /// Feasible ordered t-tuples (what must be covered).
    pub required: u64,
    /// Feasible t-tuples that no row contains.
    pub uncovered: u64,
    /// The first uncovered tuple in lexicographic order.
    pub first_missing: Option<Vec<u16>>,
}

impl Report {
    /// Every feasible t-tuple is covered.
    pub fn ok(&self) -> bool {
        self.uncovered == 0
    }
}

/// Checks that the rows are valid (permutations that keep every constraint)
/// and counts the feasible t-tuples that no row contains. The count uses only
/// a position table per row: tuple `(e1..et)` is covered when some row has
/// `pos[e1] < pos[e2] < ... < pos[et]`.
pub fn verify(spec: &Spec, rows: &[Vec<u16>]) -> Result<Report, Error> {
    for (i, r) in rows.iter().enumerate() {
        spec.check_row(r, i)?;
    }
    let pos: Vec<Vec<usize>> = rows.iter().map(|r| positions(r)).collect();
    let mut required = 0u64;
    let mut uncovered = 0u64;
    let mut first_missing = None;
    let mut tup = vec![0u16; spec.t];
    each_tuple(spec.v, spec.t, &mut tup, 0, &mut |tp| {
        if !spec.feasible(tp) {
            return;
        }
        required += 1;
        let hit = pos.iter().any(|p| tp.windows(2).all(|w| p[w[0] as usize] < p[w[1] as usize]));
        if !hit {
            uncovered += 1;
            if first_missing.is_none() {
                first_missing = Some(tp.to_vec());
            }
        }
    });
    Ok(Report { rows: rows.len(), required, uncovered, first_missing })
}

/// Deterministic generator (SplitMix64).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    /// A generator seeded with `seed`.
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x6a09_e667_f3bc_c909)
    }
    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// Uniform in `0..n` (n > 0).
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next_u64() >> 11) % n as u64) as usize
    }
    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Options for [`generate`].
#[derive(Clone, Debug)]
pub struct Options {
    /// Random seed.
    pub seed: u64,
    /// Candidate rows built per greedy step (the best is kept).
    pub candidates: usize,
    /// Annealing moves for the row-deletion phase (0 = greedy only).
    pub moves: u64,
}

impl Default for Options {
    fn default() -> Options {
        Options { seed: 1, candidates: 8, moves: 2_000_000 }
    }
}

/// Coverage counts of the current rows.
struct Cover<'a> {
    spec: &'a Spec,
    count: Vec<u16>,
    feasible: Vec<bool>,
    uncovered: u64,
}

impl<'a> Cover<'a> {
    fn new(spec: &'a Spec) -> Cover<'a> {
        let n = table_size(spec.v, spec.t).unwrap_or(0);
        let mut feasible = vec![false; n];
        let mut uncovered = 0u64;
        let mut tup = vec![0u16; spec.t];
        each_tuple(spec.v, spec.t, &mut tup, 0, &mut |tp| {
            if spec.feasible(tp) {
                feasible[spec.idx(tp)] = true;
                uncovered += 1;
            }
        });
        Cover { spec, count: vec![0; n], feasible, uncovered }
    }

    /// Adds (+1) or removes (-1) every tuple of a row.
    fn row(&mut self, row: &[u16], d: i32) {
        let t = self.spec.t;
        let mut ix = vec![0usize; t];
        let mut tup = vec![0u16; t];
        combos(row.len(), t, &mut ix, |ix| {
            for (k, &i) in ix.iter().enumerate() {
                tup[k] = row[i];
            }
            let id = self.spec.idx(&tup);
            self.bump(id, d);
        });
    }

    #[inline]
    fn bump(&mut self, id: usize, d: i32) {
        let c = &mut self.count[id];
        if d > 0 {
            if *c == 0 && self.feasible[id] {
                self.uncovered -= 1;
            }
            *c = c.saturating_add(1);
        } else {
            *c -= 1;
            if *c == 0 && self.feasible[id] {
                self.uncovered += 1;
            }
        }
    }

    /// Adds or removes the tuples of `row` that contain the event at index `at`.
    fn event(&mut self, row: &[u16], at: usize, d: i32) {
        let t = self.spec.t;
        let n = row.len();
        let mut ix = vec![0usize; t - 1];
        let mut tup = vec![0u16; t];
        // choose t-1 other positions
        combos(n - 1, t - 1, &mut ix, |ix| {
            // map 0..n-1 to positions skipping `at`, and insert `at`
            let mut k = 0;
            let mut placed = false;
            for &j in ix {
                let p = if j >= at { j + 1 } else { j };
                if !placed && p > at {
                    tup[k] = row[at];
                    k += 1;
                    placed = true;
                }
                tup[k] = row[p];
                k += 1;
            }
            if !placed {
                tup[k] = row[at];
            }
            let id = self.spec.idx(&tup);
            self.bump(id, d);
        });
    }

    /// Tuples covered by this row and by no other row.
    fn unique(&self, row: &[u16]) -> u64 {
        let t = self.spec.t;
        let mut ix = vec![0usize; t];
        let mut tup = vec![0u16; t];
        let mut n = 0;
        combos(row.len(), t, &mut ix, |ix| {
            for (k, &i) in ix.iter().enumerate() {
                tup[k] = row[i];
            }
            if self.count[self.spec.idx(&tup)] == 1 {
                n += 1;
            }
        });
        n
    }
}

/// Calls `f` with every increasing index tuple `0 <= i1 < ... < ik < n`.
fn combos(n: usize, k: usize, ix: &mut [usize], mut f: impl FnMut(&[usize])) {
    if k == 0 {
        f(&ix[..0]);
        return;
    }
    if k > n {
        return;
    }
    for (i, x) in ix.iter_mut().enumerate().take(k) {
        *x = i;
    }
    loop {
        f(&ix[..k]);
        // advance
        let mut i = k;
        loop {
            if i == 0 {
                return;
            }
            i -= 1;
            if ix[i] < n - k + i {
                ix[i] += 1;
                for j in i + 1..k {
                    ix[j] = ix[j - 1] + 1;
                }
                break;
            }
        }
    }
}

/// A random order of the events in which every constrained event comes after
/// the events it must follow.
fn random_topo(spec: &Spec, rng: &mut Rng) -> Vec<u16> {
    let v = spec.v;
    let mut indeg = vec![0usize; v];
    for a in 0..v {
        for b in 0..v {
            if spec.reach[a * v + b] {
                indeg[b] += 1;
            }
        }
    }
    let mut ready: Vec<usize> = (0..v).filter(|&e| indeg[e] == 0).collect();
    let mut out = Vec::with_capacity(v);
    while !ready.is_empty() {
        let k = rng.below(ready.len());
        let e = ready.swap_remove(k);
        out.push(e as u16);
        for b in 0..v {
            if spec.reach[e * v + b] {
                indeg[b] -= 1;
                if indeg[b] == 0 {
                    ready.push(b);
                }
            }
        }
    }
    out
}

/// Greedy row: insert events in a random constraint-respecting order, each at
/// the allowed position that completes the most uncovered tuples.
fn greedy_row(cov: &Cover, rng: &mut Rng) -> (Vec<u16>, u64) {
    let spec = cov.spec;
    let t = spec.t;
    let order = random_topo(spec, rng);
    let mut row: Vec<u16> = Vec::with_capacity(spec.v);
    let mut gain_total = 0u64;
    let mut tup = vec![0u16; t];
    let mut ix = vec![0usize; t.saturating_sub(1)];
    let mut diff: Vec<i64> = Vec::new();
    for &e in &order {
        let n = row.len();
        // all placed predecessors of e must stay before it; successors are not placed yet
        let lo = row.iter().rposition(|&x| spec.must_precede(x as usize, e as usize)).map_or(0, |p| p + 1);
        diff.clear();
        diff.resize(n + 2, 0);
        if t == 1 {
            // nothing to gain from position
        } else if n >= t - 1 {
            combos(n, t - 1, &mut ix, |ix| {
                // e at rank r among the chosen: positions p with ix[r-1] < p <= ix[r]
                for r in 0..t {
                    let mut k = 0;
                    for (j, &i) in ix.iter().enumerate() {
                        if j == r {
                            tup[k] = e;
                            k += 1;
                        }
                        tup[k] = row[i];
                        k += 1;
                    }
                    if r == t - 1 {
                        tup[k] = e;
                    }
                    let id = spec.idx(&tup);
                    if cov.count[id] == 0 && cov.feasible[id] {
                        let from = if r == 0 { 0 } else { ix[r - 1] + 1 };
                        let to = if r == t - 1 { n } else { ix[r] };
                        diff[from] += 1;
                        diff[to + 1] -= 1;
                    }
                }
            });
        }
        let mut best_p = lo;
        let mut best_g = i64::MIN;
        let mut acc = 0i64;
        let mut ties = 0usize;
        for p in 0..=n {
            acc += diff[p];
            if p < lo {
                continue;
            }
            if acc > best_g {
                best_g = acc;
                best_p = p;
                ties = 1;
            } else if acc == best_g {
                ties += 1;
                if rng.below(ties) == 0 {
                    best_p = p;
                }
            }
        }
        gain_total += best_g.max(0) as u64;
        row.insert(best_p, e);
    }
    (row, gain_total)
}

/// A valid row containing `tuple` in order (the tuple must be feasible).
fn row_for(spec: &Spec, tuple: &[u16]) -> Vec<u16> {
    let v = spec.v;
    let mut extra = vec![false; v * v];
    for w in tuple.windows(2) {
        extra[w[0] as usize * v + w[1] as usize] = true;
    }
    let edge = |a: usize, b: usize| spec.reach[a * v + b] || extra[a * v + b];
    let mut indeg = vec![0usize; v];
    for a in 0..v {
        for b in 0..v {
            if edge(a, b) {
                indeg[b] += 1;
            }
        }
    }
    let mut ready: Vec<usize> = (0..v).filter(|&e| indeg[e] == 0).collect();
    let mut out = Vec::with_capacity(v);
    while let Some(e) = ready.pop() {
        out.push(e as u16);
        for b in 0..v {
            if edge(e, b) {
                indeg[b] -= 1;
                if indeg[b] == 0 {
                    ready.push(b);
                }
            }
        }
    }
    out
}

/// Builds a sequence covering array for `spec` that keeps `seeds` (existing
/// tests, unchanged, first) and adds rows until every feasible t-tuple is
/// covered, then spends `opts.moves` annealing moves deleting added rows.
/// Returns all rows, seeds first.
pub fn generate(spec: &Spec, seeds: &[Vec<u16>], opts: &Options) -> Result<Vec<Vec<u16>>, Error> {
    for (i, r) in seeds.iter().enumerate() {
        spec.check_row(r, i)?;
    }
    let mut rng = Rng::new(opts.seed);
    let mut cov = Cover::new(spec);
    for r in seeds {
        cov.row(r, 1);
    }
    let mut rows: Vec<Vec<u16>> = Vec::new();
    while cov.uncovered > 0 {
        let mut best: Option<(Vec<u16>, u64)> = None;
        for _ in 0..opts.candidates.max(1) {
            let (r, g) = greedy_row(&cov, &mut rng);
            if best.as_ref().is_none_or(|b| g > b.1) {
                best = Some((r, g));
            }
        }
        let (mut r, g) = best.unwrap_or_default();
        if g == 0 {
            // greedy found nothing new: take a row through the first uncovered tuple
            let mut tup = vec![0u16; spec.t];
            let mut target = None;
            each_tuple(spec.v, spec.t, &mut tup, 0, &mut |tp| {
                if target.is_none() {
                    let id = spec.idx(tp);
                    if cov.feasible[id] && cov.count[id] == 0 {
                        target = Some(tp.to_vec());
                    }
                }
            });
            match target {
                Some(tp) => r = row_for(spec, &tp),
                None => break,
            }
        }
        cov.row(&r, 1);
        rows.push(r);
    }
    if opts.moves > 0 && !rows.is_empty() {
        rows = reduce(spec, &mut cov, rows, opts.moves, &mut rng);
    }
    let mut out = seeds.to_vec();
    out.extend(rows);
    Ok(out)
}

/// Row deletion with annealing repair. `cov` holds seeds + `rows`, fully covered.
fn reduce(spec: &Spec, cov: &mut Cover, mut rows: Vec<Vec<u16>>, budget: u64, rng: &mut Rng) -> Vec<Vec<u16>> {
    let mut best = rows.clone();
    let mut left = budget;
    while left > 0 && rows.len() > 1 {
        // delete the row with the fewest uniquely covered tuples
        let (k, _) = rows
            .iter()
            .enumerate()
            .map(|(k, r)| (k, cov.unique(r)))
            .min_by_key(|&(k, u)| (u, k))
            .unwrap_or((0, 0));
        let gone = rows.swap_remove(k);
        cov.row(&gone, -1);
        let (ok, used) = anneal(spec, cov, &mut rows, left, rng);
        left -= used.min(left);
        if ok {
            best = rows.clone();
        } else {
            break;
        }
    }
    best
}

/// Simulated annealing over insertion moves until nothing is uncovered or the
/// budget is spent. Returns (covered, moves used).
fn anneal(spec: &Spec, cov: &mut Cover, rows: &mut [Vec<u16>], budget: u64, rng: &mut Rng) -> (bool, u64) {
    if rows.is_empty() {
        return (cov.uncovered == 0, 0);
    }
    let v = spec.v;
    let t0 = 0.6f64;
    let period = 200_000u64;
    let mut used = 0u64;
    while cov.uncovered > 0 && used < budget {
        used += 1;
        let temp = t0 * pow_frac(0.02, (used % period) as f64 / period as f64);
        let r = rng.below(rows.len());
        let from = rng.below(v);
        let e = rows[r][from];
        // allowed window: after every predecessor, before every successor
        let row = &rows[r];
        let mut lo = 0usize;
        let mut hi = v - 1;
        for (p, &x) in row.iter().enumerate() {
            if p < from && spec.must_precede(x as usize, e as usize) {
                lo = p + 1;
            }
            if p > from && spec.must_precede(e as usize, x as usize) && p - 1 < hi {
                hi = p - 1;
                break;
            }
        }
        if hi < lo {
            continue;
        }
        let to = lo + rng.below(hi - lo + 1);
        if to == from {
            continue;
        }
        let before = cov.uncovered as i64;
        cov.event(&rows[r], from, -1);
        move_event(&mut rows[r], from, to);
        cov.event(&rows[r], to, 1);
        let delta = cov.uncovered as i64 - before;
        if delta > 0 && rng.unit() >= exp_neg(delta as f64 / temp) {
            cov.event(&rows[r], to, -1);
            move_event(&mut rows[r], to, from);
            cov.event(&rows[r], from, 1);
        }
    }
    (cov.uncovered == 0, used)
}

fn move_event(row: &mut [u16], from: usize, to: usize) {
    if from < to {
        row[from..=to].rotate_left(1);
    } else {
        row[to..=from].rotate_right(1);
    }
}

/// e^-x for x >= 0 without std (enough precision for acceptance tests).
fn exp_neg(x: f64) -> f64 {
    if x > 40.0 {
        return 0.0;
    }
    // e^-x = (e^-(x/2^k))^(2^k), series for the small argument
    let mut k = 0;
    let mut y = x;
    while y > 0.5 {
        y /= 2.0;
        k += 1;
    }
    let mut term = 1.0;
    let mut sum = 1.0;
    for i in 1..12 {
        term *= -y / i as f64;
        sum += term;
    }
    for _ in 0..k {
        sum *= sum;
    }
    sum
}

/// base^f for 0 < base, 0 <= f <= 1 (via exp/ln series is overkill: use
/// repeated square roots on the binary expansion of f).
fn pow_frac(base: f64, f: f64) -> f64 {
    let mut out = 1.0;
    let mut b = base;
    let mut f = f;
    for _ in 0..30 {
        b = sqrt(b);
        f *= 2.0;
        if f >= 1.0 {
            out *= b;
            f -= 1.0;
        }
    }
    out
}

fn sqrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut g = if x > 1.0 { x } else { 1.0 };
    for _ in 0..60 {
        let n = 0.5 * (g + x / g);
        if (n - g).abs() < 1e-15 * g {
            return n;
        }
        g = n;
    }
    g
}

/// Parses rows written one per line, events separated by commas, tabs or
/// spaces; `#` starts a comment. Event names are mapped to indices in order
/// of first appearance unless `names` is given (then unknown names are an
/// error, reported as `Err(name)`).
pub fn parse_rows(text: &str, names: &mut Vec<String>, fixed: bool) -> Result<Vec<Vec<u16>>, String> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut row = Vec::new();
        for tok in line.split(|c: char| c == ',' || c == '\t' || c == ' ' || c == ';') {
            let tok = tok.trim();
            if tok.is_empty() {
                continue;
            }
            let k = match names.iter().position(|n| n == tok) {
                Some(k) => k,
                None if fixed => return Err(String::from(tok)),
                None => {
                    names.push(String::from(tok));
                    names.len() - 1
                }
            };
            row.push(k as u16);
        }
        rows.push(row);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_count() {
        let mut ix = [0usize; 3];
        let mut n = 0;
        combos(7, 3, &mut ix, |_| n += 1);
        assert_eq!(n, 35);
    }

    #[test]
    fn exp_and_pow() {
        assert!((exp_neg(1.0) - 0.36787944117).abs() < 1e-9);
        assert!((exp_neg(7.5) - 0.00055308437).abs() < 1e-9);
        assert!((pow_frac(0.02, 0.5) - 0.14142135623).abs() < 1e-8);
    }

    #[test]
    fn identity_and_reverse_cover_pairs() {
        let s = Spec::new(5, 2, &[]).unwrap();
        let rows = vec![vec![0, 1, 2, 3, 4], vec![4, 3, 2, 1, 0]];
        assert!(verify(&s, &rows).unwrap().ok());
        assert_eq!(verify(&s, &rows[..1]).unwrap().uncovered, 10);
    }

    #[test]
    fn event_update_matches_full_recount() {
        let s = Spec::new(7, 3, &[]).unwrap();
        let mut rng = Rng::new(9);
        let mut rows: Vec<Vec<u16>> = (0..4).map(|_| random_topo(&s, &mut rng)).collect();
        let mut cov = Cover::new(&s);
        for r in &rows {
            cov.row(r, 1);
        }
        for _ in 0..500 {
            let r = rng.below(4);
            let (from, to) = (rng.below(7), rng.below(7));
            cov.event(&rows[r], from, -1);
            move_event(&mut rows[r], from, to);
            cov.event(&rows[r], to, 1);
            let rep = verify(&s, &rows).unwrap();
            assert_eq!(rep.uncovered, cov.uncovered);
        }
    }

    #[test]
    fn constraints_cut_tuples() {
        // a before b: (b, a) is infeasible, and so is every tuple with b before a
        let s = Spec::new(4, 2, &[(0, 1)]).unwrap();
        assert_eq!(s.feasible_tuples(), 11);
        let s = Spec::new(3, 3, &[(0, 1), (1, 2)]).unwrap();
        assert_eq!(s.feasible_tuples(), 1);
        assert!(Spec::new(3, 2, &[(0, 1), (1, 0)]).is_err());
    }
}
