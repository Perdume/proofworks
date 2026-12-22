//! Solving a project: `blockmodel`'s weighted MaxSAT with `satkit`, then large-neighbourhood
//! steps that re-solve part of the best plan.
//!
//! The search starts from a [`crate::first`] plan made without search, so its first answer
//! is that plan's count, not every choice left out.
//!
//! Measured on made-up schools of 240 students with as many blocks as choices (the tight
//! case, where every student's courses must use every block), thirty seconds of plain
//! linear search leave 38 choices out where these steps leave 22, and 9 on another school
//! (16 to 19 without starting each step from the best plan). With a spare block the same
//! schools solve to 0 in under a second, proven.

use blockmodel::{Bound, Decoder, Model, Plan, Report, Wcnf, bound, check, decode, encode};
use satkit::maxsat::{self, Algorithm, Hooks, Options, Outcome};

use crate::first::first_plan;

/// How long to search, and from where.
#[derive(Clone, Debug, PartialEq)]
pub struct SolveOptions {
    /// Time limit in seconds.
    pub seconds: f64,
    /// Deterministic budget instead of the clock: about this many polls of the stop check
    /// in all (the solver polls about every 16 conflicts). The tests use it to compare the
    /// native build with the WebAssembly in the page.
    pub polls: Option<u64>,
    /// A plan to start from, for example the one on screen before a course was fixed to its
    /// block. When the solver can complete it (its sections, places and left-out choices
    /// kept; teachers may change) it is the first plan, so the answer leaves out no more
    /// choices than it does. A plan that no longer fits the project is ignored.
    pub start: Option<Plan>,
}

impl Default for SolveOptions {
    fn default() -> Self {
        SolveOptions { seconds: 30.0, polls: None, start: None }
    }
}

/// How the search ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// No plan leaves fewer choices out.
    Optimal,
    /// The best plan found in the time; one with fewer choices left out may exist.
    Best,
    /// Every choice had to be placed (`allow_drop: false`), which no plan can do; the plan
    /// leaves out as few choices as it could find.
    Relaxed,
    /// The fixed settings contradict each other (sections that must open, teachers'
    /// loads, rooms): no plan exists even leaving choices out.
    NoPlan,
    /// No plan found in the time.
    NotFound,
}

impl Status {
    /// Short code for the page.
    pub fn code(self) -> &'static str {
        match self {
            Status::Optimal => "optimal",
            Status::Best => "best",
            Status::Relaxed => "relaxed",
            Status::NoPlan => "noplan",
            Status::NotFound => "notfound",
        }
    }

    /// For people.
    pub fn words(self) -> &'static str {
        match self {
            Status::Optimal => "조정이 가장 적은 편성이에요 (더 줄일 수 없음을 확인했어요)",
            Status::Best => "찾은 것 중 가장 좋은 편성이에요 (시간을 더 주면 줄어들 수 있어요)",
            Status::Relaxed => "모든 선택을 넣는 편성은 없어서, 조정이 가장 적은 편성을 찾았어요",
            Status::NoPlan => "정한 조건끼리 맞지 않아 편성이 없어요 (반 수, 교사, 교실 조건을 확인해 주세요)",
            Status::NotFound => "시간 안에 편성을 찾지 못했어요 (시간을 늘려 주세요)",
        }
    }
}

/// A solve's answer.
#[derive(Clone, Debug)]
pub struct Solved {
    /// How it ended.
    pub status: Status,
    /// The model the plan answers: the project's, or with `allow_drop` turned on for
    /// [`Status::Relaxed`].
    pub model: Model,
    /// The plan (absent for [`Status::NoPlan`] and [`Status::NotFound`]).
    pub plan: Option<Plan>,
    /// The checker's verdict on `plan` (under `model`).
    pub report: Option<Report>,
    /// Choices left out (the checker's cost).
    pub cost: Option<u64>,
    /// Proven lower bound on the choices any plan leaves out.
    pub lower_bound: u64,
    /// Reasons a person can check before solving ([`blockmodel::bound()`]).
    pub bound: Bound,
    /// Encoding size: variables, hard clauses, soft clauses.
    pub size: (u32, usize, usize),
    /// Milliseconds spent (by the clock given).
    pub elapsed_ms: f64,
    /// Better plans found.
    pub improvements: usize,
    /// Re-solving steps taken.
    pub steps: u64,
    /// The choices the start plan left out, when the search began from it.
    pub started: Option<u64>,
}

/// The engine's instance as satkit's.
pub fn to_satkit(w: &Wcnf) -> satkit::Wcnf {
    let mut s = satkit::Wcnf::new();
    s.hard.reserve_vars(w.num_vars);
    for c in w.hard.iter() {
        s.add_hard(&satkit::lits(c));
    }
    for (wt, c) in w.soft_iter() {
        s.add_soft(&satkit::lits(c), wt);
    }
    s
}

/// Solve `m`. `now` returns milliseconds; `progress` gets each better plan with the number
/// of choices it leaves out. Fails only when the model is invalid or too large to encode
/// (the message says which, in Korean).
///
/// The search begins from `opts.start` when it fits, else from the [`first_plan`] when
/// there is one (reported as the first plan found). The time is shared by:
/// 1. linear MaxSAT search on the whole school, until it proves the optimum, stops
///    improving, or half the time is gone;
/// 2. large-neighbourhood steps on the best plan: keep the sections of every course but two
///    or three (a left-out choice's course and the student's other courses, more when
///    steps keep proving there is nothing better) and the places of every student who
///    chose none of them and has nothing left out, and solve the rest starting from the
///    best plan; or free two blocks whole. A step's plan is kept only if the checker
///    confirms it leaves fewer choices out;
/// 3. core-guided search (OLL) in the last 10% of the time, which can prove that some
///    choices must be left out (a lower bound) and sometimes finds the optimum.
///
/// When every choice must be placed (`allow_drop: false`) and no plan does that, the same
/// search runs again with leaving out allowed, and the answer says so
/// ([`Status::Relaxed`]).
pub fn solve(
    m: &Model,
    opts: &SolveOptions,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(u64, &Plan),
) -> Result<Solved, String> {
    let t0 = now();
    let limit_ms = opts.seconds.max(0.1) * 1000.0;
    let b = bound(m).map_err(|e| e.to_string())?;
    let (w, dec) = encode(m).map_err(|e| e.msg)?;
    let size = (w.num_vars, w.hard.len(), w.soft.len());
    let mut run = Run::new(m, &w, &dec, b.drops, opts.polls);
    drop(w); // the run has its own copy; one less in memory while it searches
    if let Some(p) = &opts.start {
        run.start_from(p, progress);
    }
    if run.started.is_none() {
        if let Some(p) = first_plan(m) {
            run.pin(&p, progress);
        }
    }
    let first = run.go(t0, t0 + limit_ms, now, progress);
    // stopped before the search found anything: the first plan, if there is one, is the answer
    let strict_failed = first == Outcome::HardUnsat || (first == Outcome::Unknown && run.plan.is_none());
    if !strict_failed || m.allow_drop {
        let status = match first {
            Outcome::HardUnsat => Status::NoPlan,
            Outcome::Unknown if run.plan.is_none() => Status::NotFound,
            _ if run.cost <= run.lb => Status::Optimal,
            _ => Status::Best,
        };
        return Ok(run.finish(status, m.clone(), b, size, now() - t0));
    }
    // Every choice had to be placed, and no plan doing that exists (or none turned up in
    // the time): the fewest left out instead.
    let mut relaxed = m.clone();
    relaxed.allow_drop = true;
    let b2 = bound(&relaxed).map_err(|e| e.to_string())?;
    // the first run's formula goes before the second is made
    let (improvements, steps, started) = (run.improvements, run.steps, run.started);
    drop(run);
    let (w2, dec2) = encode(&relaxed).map_err(|e| e.msg)?;
    let proven = first == Outcome::HardUnsat;
    let mut run2 = Run::new(&relaxed, &w2, &dec2, if proven { b2.drops.max(1) } else { b2.drops }, opts.polls);
    drop(w2);
    if let Some(p) = &opts.start {
        run2.start_from(p, progress);
    }
    if run2.started.is_none() {
        if let Some(p) = first_plan(&relaxed) {
            run2.pin(&p, progress);
        }
    }
    let t1 = now();
    let second = run2.go(t1, (t0 + limit_ms).max(t1 + 0.3 * limit_ms), now, progress);
    let status = match second {
        Outcome::HardUnsat => Status::NoPlan,
        Outcome::Unknown if run2.plan.is_none() => Status::NotFound,
        _ if run2.cost == 0 => Status::Optimal,
        _ if proven => Status::Relaxed,
        _ => Status::Best,
    };
    let el = now() - t0;
    // A plan leaving nothing out answers the project as given.
    let model = if status == Status::Optimal { m.clone() } else { relaxed.clone() };
    let mut out = run2.finish(status, model, b2, size, el);
    out.improvements += improvements;
    out.steps += steps;
    out.started = out.started.or(started);
    Ok(out)
}

/// One search over one encoding.
struct Run<'a> {
    m: &'a Model,
    dec: &'a Decoder,
    base: satkit::Wcnf,
    budget: Option<u64>,
    best: Vec<bool>,
    plan: Option<Plan>,
    cost: u64,
    lb: u64,
    improvements: usize,
    steps: u64,
    started: Option<u64>,
}

impl<'a> Run<'a> {
    /// A search over `w`, which it copies: the caller may drop it.
    fn new(m: &'a Model, w: &Wcnf, dec: &'a Decoder, lb: u64, budget: Option<u64>) -> Self {
        Run {
            m,
            dec,
            base: to_satkit(w),
            budget,
            best: Vec::new(),
            plan: None,
            cost: u64::MAX,
            lb,
            improvements: 0,
            steps: 0,
            started: None,
        }
    }

    /// Begin with the caller's `plan` ([`Run::pin`]), and say so in the answer.
    fn start_from(&mut self, plan: &Plan, progress: &mut dyn FnMut(u64, &Plan)) -> bool {
        let ok = self.pin(plan, progress);
        if ok {
            self.started = Some(self.cost);
        }
        ok
    }

    /// Begin with `plan`: pin its sections, places and left-out choices, let the solver
    /// fill in the rest (teachers, counters) within a small budget, and keep the result if
    /// the checker agrees. Every later search starts from it.
    fn pin(&mut self, plan: &Plan, progress: &mut dyn FnMut(u64, &Plan)) -> bool {
        // the pins go on the formula for this one solve and come off after it
        let n = self.base.hard.len();
        for p in pins_plan(self.m, self.dec, plan) {
            self.base.add_hard(&satkit::lits(&[p]));
        }
        let mut polls = 0u64;
        let mut stop = || {
            polls += 1;
            polls >= 200
        };
        let o = Options { algorithm: Algorithm::Linear, ..Options::default() };
        let r = maxsat::solve(&self.base, &o, &mut Hooks { terminate: Some(&mut stop), improved: None });
        self.base.hard.truncate(n);
        matches!(r.outcome, Outcome::Optimum | Outcome::Feasible) && self.offer(&r.model, progress)
    }

    /// Keep `bits` if the checker agrees they leave fewer choices out.
    fn offer(&mut self, bits: &[bool], progress: &mut dyn FnMut(u64, &Plan)) -> bool {
        let Ok(plan) = decode(self.dec, bits) else { return false };
        let Ok(rep) = check(self.m, &plan) else { return false };
        if !rep.feasible() || rep.cost >= self.cost {
            return false;
        }
        // (during the first phase the formula is lent to the solver and empty here)
        debug_assert!(
            self.base.hard.is_empty() || self.base.cost(bits) == Some(rep.cost),
            "solver cost differs from the checker's"
        );
        self.cost = rep.cost;
        self.best = bits.to_vec();
        self.improvements += 1;
        progress(rep.cost, &plan);
        self.plan = Some(plan);
        true
    }

    /// The three phases between `start` and `end` (milliseconds by `now`).
    fn go(
        &mut self,
        start: f64,
        end: f64,
        now: &mut dyn FnMut() -> f64,
        progress: &mut dyn FnMut(u64, &Plan),
    ) -> Outcome {
        let span = (end - start).max(1.0);
        let budget = self.budget;
        // A plan to begin from that leaves out no more than the bound: nothing to search.
        if self.plan.is_some() && self.cost <= self.lb {
            return Outcome::Optimum;
        }

        // Phase 1: linear search on everything. The instance is lent out of `self` so the
        // improvement hook can keep each better plan as it comes.
        let base = core::mem::take(&mut self.base);
        // From the start plan when there is one: its cost is the first bound to beat.
        let hint = self.best.clone();
        let found = core::cell::Cell::new(0u64);
        let (mut polls, mut seen, mut seen_at) = (0u64, 0u64, start);
        let stall_ms = (0.15 * span).max(1500.0);
        let r1 = {
            let mut stop = || {
                polls += 1;
                let f = found.get();
                if let Some(b) = budget {
                    return polls >= b / 2 || (f == 0 && polls >= b * 2 / 5);
                }
                let t = now();
                if f != seen {
                    seen = f;
                    seen_at = t;
                }
                let el = t - start;
                el >= 0.5 * span || (f == 0 && el >= 0.4 * span) || (f > 0 && t - seen_at >= stall_ms)
            };
            let mut imp = |_: u64, bits: &[bool]| {
                found.set(found.get() + 1);
                self.offer(bits, progress);
            };
            let o = Options { algorithm: Algorithm::Linear, hint, ..Options::default() };
            maxsat::solve(&base, &o, &mut Hooks { terminate: Some(&mut stop), improved: Some(&mut imp) })
        };
        self.base = base;
        if matches!(r1.outcome, Outcome::Optimum | Outcome::Feasible) {
            self.offer(&r1.model, progress);
        }
        self.lb = self.lb.max(r1.lower_bound);
        match r1.outcome {
            Outcome::HardUnsat | Outcome::Unknown => return r1.outcome,
            Outcome::Optimum => {
                self.lb = self.lb.max(self.cost);
                return Outcome::Optimum;
            }
            Outcome::Feasible => {}
        }

        // Phase 2: large-neighbourhood steps.
        let lns_end = start + 0.9 * span;
        let lns_steps = budget.map(|b| (b / 600).max(4));
        let step_cap = (0.04 * span).clamp(300.0, 1500.0);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ ((self.m.students.len() as u64) << 16) ^ self.m.courses.len() as u64);
        let mut grow = 0usize;
        loop {
            if self.cost <= self.lb {
                break;
            }
            match lns_steps {
                Some(n) if self.steps >= n => break,
                None if now() >= lns_end => break,
                _ => {}
            }
            self.steps += 1;
            let pins = if self.steps % 4 == 0 {
                let nb = self.m.blocks.len();
                let free = rng.subset(nb, 2.min(nb));
                pins_blocks(self.m, self.dec, &self.best, &free)
            } else {
                let free = self.pick_courses(&mut rng, grow);
                let students = self.pick_students(&mut rng, &free);
                let mut p = pins_structure(self.m, self.dec, &self.best, &free);
                p.extend(pins_students(self.m, self.dec, &self.best, &students));
                p
            };
            let n = self.base.hard.len();
            for p in &pins {
                self.base.add_hard(&satkit::lits(core::slice::from_ref(p)));
            }
            let (mut sp, ts) = (0u64, now());
            let mut stop = || {
                sp += 1;
                match budget {
                    Some(_) => sp >= 300,
                    None => {
                        let t = now();
                        t >= lns_end || t - ts >= step_cap
                    }
                }
            };
            // Start from the best plan: the first answer is as good, and the search looks
            // for better ones from there.
            let o = Options { algorithm: Algorithm::Linear, hint: self.best.clone(), ..Options::default() };
            let r = maxsat::solve(&self.base, &o, &mut Hooks { terminate: Some(&mut stop), improved: None });
            self.base.hard.truncate(n);
            let better = matches!(r.outcome, Outcome::Optimum | Outcome::Feasible)
                && r.cost.is_some_and(|c| c < self.cost)
                && self.offer(&r.model, progress);
            // An exact answer with no gain asks for a bigger neighbourhood, a step cut off
            // by its time cap for a smaller one.
            match r.outcome {
                Outcome::Optimum if !better => grow = (grow + 1).min(12),
                Outcome::Optimum => {}
                _ => grow = grow.saturating_sub(2),
            }
        }

        // Phase 3: core-guided search for a lower bound (and sometimes the optimum).
        if self.cost > self.lb {
            let mut polls = 0u64;
            let mut stop = || {
                polls += 1;
                match budget {
                    Some(b) => polls >= b / 5,
                    None => now() >= end,
                }
            };
            let o = Options { algorithm: Algorithm::Oll, ..Options::default() };
            let r = maxsat::solve(&self.base, &o, &mut Hooks { terminate: Some(&mut stop), improved: None });
            if matches!(r.outcome, Outcome::Optimum | Outcome::Feasible) {
                self.offer(&r.model, progress);
            }
            self.lb = self.lb.max(r.lower_bound);
            if r.outcome == Outcome::Optimum {
                self.lb = self.lb.max(r.cost.unwrap_or(0));
            }
        }
        self.lb = self.lb.min(self.cost);
        Outcome::Feasible
    }

    /// Courses whose sections a structure step frees, `2 + grow / 3` to `3 + grow / 3` in
    /// all: the course of a left-out choice (when there is one) with other courses of the
    /// same student (what stands in its way), the rest at random.
    fn pick_courses(&self, rng: &mut Rng, grow: usize) -> Vec<usize> {
        let nc = self.m.courses.len();
        let want = (2 + grow / 3 + rng.below(2)).min(nc).max(1);
        let mut out: Vec<usize> = Vec::with_capacity(want);
        if let Some(plan) = &self.plan {
            if !plan.dropped.is_empty() {
                let (s, c) = plan.dropped[rng.below(plan.dropped.len())];
                out.push(c);
                // The student's other courses are what stands in the way.
                let others: Vec<usize> = self.m.students[s].courses.iter().copied().filter(|&x| x != c).collect();
                for _ in 0..4 {
                    if out.len() >= want || others.is_empty() {
                        break;
                    }
                    let x = others[rng.below(others.len())];
                    if !out.contains(&x) {
                        out.push(x);
                    }
                }
            }
        }
        while out.len() < want {
            let c = rng.below(nc);
            if !out.contains(&c) {
                out.push(c);
            }
        }
        out
    }

    /// Students a structure step frees: everyone who chose a freed course, everyone with a
    /// left-out choice, and about one in ten of the rest.
    fn pick_students(&self, rng: &mut Rng, courses: &[usize]) -> Vec<bool> {
        let mut free: Vec<bool> = self
            .m
            .students
            .iter()
            .map(|s| s.courses.iter().any(|c| courses.contains(c)) || rng.below(10) == 0)
            .collect();
        if let Some(plan) = &self.plan {
            for &(s, _) in &plan.dropped {
                free[s] = true;
            }
        }
        free
    }

    fn finish(self, status: Status, model: Model, b: Bound, size: (u32, usize, usize), el: f64) -> Solved {
        let has = matches!(status, Status::Optimal | Status::Best | Status::Relaxed) && self.plan.is_some();
        let plan = if has { self.plan } else { None };
        let report = plan.as_ref().and_then(|p| check(&model, p).ok());
        let cost = report.as_ref().map(|r| r.cost);
        let lower_bound = if has { self.lb } else { b.drops };
        Solved {
            status,
            model,
            plan,
            report,
            cost,
            lower_bound,
            bound: b,
            size,
            elapsed_ms: el,
            improvements: self.improvements,
            steps: self.steps,
            started: self.started,
        }
    }
}

fn val(bits: &[bool], v: i32) -> bool {
    bits.get(v as usize - 1).copied().unwrap_or(false)
}

fn lit(bits: &[bool], v: i32) -> i32 {
    if val(bits, v) { v } else { -v }
}

/// Unit clauses that give a plan's sections (how many of each course in each block), each
/// student's place for each choice, and the choices it leaves out (a choice in no section);
/// teachers are free. A plan the encoding cannot express (a section in a block its course
/// may not use, more sections in a block than the course may have there, a choice left out
/// where none may be) makes these clauses unsatisfiable rather than wrong.
pub fn pins_plan(m: &Model, dec: &Decoder, plan: &Plan) -> Vec<i32> {
    let (nb, nc) = (m.blocks.len(), m.courses.len());
    let mut count = vec![vec![0usize; nb]; nc];
    let mut at: Vec<Vec<Option<usize>>> = m.students.iter().map(|s| vec![None; s.courses.len()]).collect();
    let mut out = Vec::new();
    for sec in &plan.sections {
        if sec.course >= nc || sec.block >= nb {
            continue;
        }
        count[sec.course][sec.block] += 1;
        if !m.courses[sec.course].blocks.contains(&sec.block) {
            out.push(1);
            out.push(-1); // a section where its course may not go
        }
        for &s in &sec.students {
            if let Some(i) = m.students.get(s).and_then(|st| st.courses.iter().position(|&c| c == sec.course)) {
                at[s][i].get_or_insert(sec.block);
            }
        }
    }
    for (c, course) in m.courses.iter().enumerate() {
        for &b in &course.blocks {
            if count[c][b] > course.per_block as usize {
                out.push(1);
                out.push(-1);
            }
            for k in 0..course.per_block as usize {
                if let Some(v) = dec.sec_var(c, b, k) {
                    out.push(if k < count[c][b] { v } else { -v });
                }
            }
        }
    }
    for (s, st) in m.students.iter().enumerate() {
        for (i, &c) in st.courses.iter().enumerate() {
            for &b in &m.courses[c].blocks {
                if let Some(v) = dec.take_var(s, i, b) {
                    out.push(if at[s][i] == Some(b) { v } else { -v });
                }
            }
            match dec.drop_var(s, i) {
                Some(v) => out.push(if at[s][i].is_none() { v } else { -v }),
                None if at[s][i].is_none() => {
                    out.push(1);
                    out.push(-1);
                }
                None => {}
            }
        }
    }
    out
}

/// Unit clauses that keep the sections (how many in each block) of every course outside
/// `free` as in `bits`; students and teachers are all free.
pub fn pins_structure(m: &Model, dec: &Decoder, bits: &[bool], free: &[usize]) -> Vec<i32> {
    let mut out = Vec::new();
    for (c, course) in m.courses.iter().enumerate() {
        if free.contains(&c) {
            continue;
        }
        for &b in &course.blocks {
            for k in 0..course.per_block as usize {
                if let Some(v) = dec.sec_var(c, b, k) {
                    out.push(lit(bits, v));
                }
            }
        }
    }
    out
}

/// Unit clauses that keep where every student not marked in `free` takes each choice (or
/// leaves it out) as in `bits`.
pub fn pins_students(m: &Model, dec: &Decoder, bits: &[bool], free: &[bool]) -> Vec<i32> {
    let mut out = Vec::new();
    for (s, st) in m.students.iter().enumerate() {
        if free.get(s).copied().unwrap_or(true) {
            continue;
        }
        for (i, &c) in st.courses.iter().enumerate() {
            for &b in &m.courses[c].blocks {
                if let Some(v) = dec.take_var(s, i, b) {
                    out.push(lit(bits, v));
                }
            }
            if let Some(v) = dec.drop_var(s, i) {
                out.push(lit(bits, v));
            }
        }
    }
    out
}

/// Unit clauses that keep everything outside the blocks `free` as in `bits`: sections and
/// teachers in other blocks, and every choice placed in another block. A choice placed in
/// a free block (or left out) may move to another free block or be left out.
pub fn pins_blocks(m: &Model, dec: &Decoder, bits: &[bool], free: &[usize]) -> Vec<i32> {
    let mut out = Vec::new();
    let qualified = m.qualified();
    for (c, course) in m.courses.iter().enumerate() {
        for &b in &course.blocks {
            if free.contains(&b) {
                continue;
            }
            for k in 0..course.per_block as usize {
                if let Some(v) = dec.sec_var(c, b, k) {
                    out.push(lit(bits, v));
                }
            }
            for &t in &qualified[c] {
                if let Some(v) = dec.teach_var(t, c, b) {
                    out.push(lit(bits, v));
                }
            }
        }
    }
    for (s, st) in m.students.iter().enumerate() {
        for (i, &c) in st.courses.iter().enumerate() {
            let blocks = &m.courses[c].blocks;
            let at = blocks.iter().copied().find(|&b| dec.take_var(s, i, b).is_some_and(|v| val(bits, v)));
            let movable = match at {
                Some(b) => free.contains(&b),
                None => true,
            };
            if movable {
                for &b in blocks {
                    if !free.contains(&b) {
                        if let Some(v) = dec.take_var(s, i, b) {
                            out.push(-v);
                        }
                    }
                }
            } else {
                for &b in blocks {
                    if let Some(v) = dec.take_var(s, i, b) {
                        out.push(lit(bits, v));
                    }
                }
                if let Some(v) = dec.drop_var(s, i) {
                    out.push(lit(bits, v));
                }
            }
        }
    }
    out
}

/// xorshift64* (the same neighbourhoods in the page and the CLI).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }

    /// `k` distinct indices below `n`.
    fn subset(&mut self, n: usize, k: usize) -> Vec<usize> {
        let mut out = Vec::with_capacity(k);
        while out.len() < k.min(n) {
            let x = self.below(n);
            if !out.contains(&x) {
                out.push(x);
            }
        }
        out
    }
}
