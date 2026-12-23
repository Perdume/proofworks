//! The assignment as clauses for [`satkit`] (stage 1: who proctors when, and whether in a
//! room or in which corridor). Which room each room proctor gets, and 정 or 부, is stage 2
//! ([`crate::rooms`]): a matching per slot that always exists because the model carries
//! Hall's condition for it (see [`hall_cuts`]).
//!
//! Variables: `room[t][s]` (teacher `t` watches a room in slot `s`), `hall[t][s][h]`
//! (corridor `h`), `busy[t][s]` (either). Every rule sits behind a selector literal, so a
//! failed solve names the rules that clash ([`Origin`]).
//!
//! Hard: exactly the posts of each slot are filled (`Need`), one place at a time,
//! days and periods off and exemptions (`Teacher`), the own-subject rule (`Subject`), the
//! homeroom rule and Hall's condition for the rooms (`Homeroom`, `Subject`), at most n a day
//! (`Daily`), at most n periods in a row (`Run`), duties fixed by hand (`Lock`).
//!
//! Soft (weighted MaxSAT): each duty over or under a teacher's fair share (the n-th extra
//! duty weighs n times the first, so the spread is evened out first), 1st and last periods
//! and corridor duties over their fair shares.

use satkit::encode::{self, Totalizer};
use satkit::{ClauseSink, Cnf, Lit, Var};

use crate::problem::{Place, Problem, Role, SubjectRule, Teacher};

/// What a selector stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Origin {
    /// Fill every post of slot `s`.
    Need(usize),
    /// Teacher `t`'s days and periods off (or exemption).
    Teacher(usize),
    /// The own-subject rule in slot `s`.
    Subject(usize),
    /// The homeroom rule in slot `s`.
    Homeroom(usize),
    /// At most n duties on day `d`.
    Daily(usize),
    /// At most n periods in a row on day `d`.
    Run(usize),
    /// Lock `i`.
    Lock(usize),
}

/// A sink that adds `¬g` for every guard `g`.
struct Guards<'a> {
    cnf: &'a mut Cnf,
    guards: Vec<Lit>,
    buf: Vec<Lit>,
}

impl ClauseSink for Guards<'_> {
    fn new_var(&mut self) -> Var {
        self.cnf.new_var()
    }
    fn add_clause(&mut self, clause: &[Lit]) {
        self.buf.clear();
        self.buf.extend_from_slice(clause);
        self.buf.extend(self.guards.iter().map(|g| !*g));
        self.cnf.push(&self.buf);
    }
}

/// The clauses and what their variables mean.
#[derive(Clone, Debug)]
pub struct Model {
    /// Hard clauses (rules guarded by selectors).
    pub cnf: Cnf,
    /// Selector literal of each rule.
    pub selectors: Vec<(Lit, Origin)>,
    /// `room[t][s]`.
    pub room: Vec<Vec<Option<Lit>>>,
    /// `hall[t][s][h]`.
    pub hall: Vec<Vec<Vec<Option<Lit>>>>,
    /// `busy[t][s]`.
    pub busy: Vec<Vec<Option<Lit>>>,
    /// Soft clauses and weights.
    pub soft: Vec<(Vec<Lit>, u64)>,
    /// What the soft clauses count: the cost of an assignment, read from the counts
    /// themselves (see [`Model::cost`]).
    pub terms: Vec<Term>,
    /// Fair share of each teacher (duties).
    pub target: Vec<f64>,
    /// Most duties each teacher can take (days off, daily and run limits).
    pub cap: Vec<usize>,
    /// Hall cuts added (stage-2 matchings that must exist).
    pub cuts: usize,
    /// 바뀐 곳만 고치기: each place variable and its value in the previous timetable
    /// ([`Problem::from`]), kept by a soft clause of weight [`Model::keep_weight`].
    pub keep: Vec<(Lit, bool)>,
    /// Weight of keeping one place as it was: more than all the fair-share soft clauses
    /// together, so the fewest changes come first and the fairest among them second.
    pub keep_weight: u64,
    /// Previous duties no variable can keep (no such post now): changes in any answer.
    pub forced: usize,
}

/// One counted quantity of the soft goals: how many of `lits` are true, against a share.
/// The n-th unit over `hi` weighs n × `weight`, and the n-th unit under `lo` likewise.
#[derive(Clone, Debug)]
pub struct Term {
    /// The literals counted.
    pub lits: Vec<Lit>,
    /// Units below this cost (0: no lower side).
    pub lo: usize,
    /// Units above this cost.
    pub hi: usize,
    /// Weight of the first unit off the share.
    pub weight: u64,
}

impl Term {
    /// Cost of `count` true literals.
    pub fn cost(&self, count: usize) -> u64 {
        let over: u64 = (self.hi + 1..=count).map(|k| (k - self.hi) as u64).sum();
        let under: u64 = (count + 1..=self.lo.min(self.lits.len())).map(|k| (self.lo - k + 1) as u64).sum();
        self.weight * (over + under)
    }
}

impl Model {
    /// The cost of an assignment (indexed by variable) by the counts it makes: what the soft
    /// clauses mean. A MaxSAT model that is not optimal can leave a one-sided totalizer
    /// output true with fewer inputs true than it says, so its soft-clause cost can be
    /// higher than this; at the optimum the two agree.
    pub fn cost(&self, bits: &[bool]) -> u64 {
        let val = |l: Lit| bits.get(l.var().index()).copied().unwrap_or(false) == l.is_positive();
        self.terms.iter().map(|t| t.cost(t.lits.iter().filter(|&&l| val(l)).count())).sum()
    }

    /// Places changed from the previous timetable in an assignment: a teacher in a room,
    /// or in a corridor, in a slot who was not before, or the other way round (a teacher
    /// moved from a corridor to a room counts twice).
    pub fn changes(&self, bits: &[bool]) -> usize {
        let val = |l: Lit| bits.get(l.var().index()).copied().unwrap_or(false) == l.is_positive();
        self.forced + self.keep.iter().filter(|&&(l, was)| val(l) != was).count()
    }

    /// Selector of `o`.
    pub fn selector(&self, o: Origin) -> Option<Lit> {
        self.selectors.iter().find(|x| x.1 == o).map(|x| x.0)
    }
    fn sel(&mut self, o: Origin) -> Lit {
        if let Some(l) = self.selector(o) {
            return l;
        }
        let l = self.cnf.new_var().pos();
        self.selectors.push((l, o));
        l
    }
    fn guarded<F: FnOnce(&mut Guards<'_>)>(&mut self, guards: &[Lit], f: F) {
        let mut g = Guards { cnf: &mut self.cnf, guards: guards.to_vec(), buf: Vec::new() };
        f(&mut g);
    }
    /// Add "at most `bound` of `room[t][s]` for `t` in `who`", guarded by the rules that
    /// make it a consequence (a stage-2 matching must exist).
    pub fn add_cut(&mut self, s: usize, who: &[usize], bound: usize, origins: &[Origin]) {
        let lits: Vec<Lit> = who.iter().filter_map(|&t| self.room[t][s]).collect();
        if lits.len() <= bound {
            return;
        }
        let guards: Vec<Lit> = origins.iter().map(|&o| self.sel(o)).collect();
        self.guarded(&guards, |g| encode::at_most_k(g, &lits, bound));
        self.cuts += 1;
    }
    /// Which teachers are where in a model of the clauses: `(room[t][s], hall[t][s])`.
    pub fn decode(&self, bits: &[bool]) -> (Vec<Vec<bool>>, Vec<Vec<Option<usize>>>) {
        let val = |l: Lit| bits.get(l.var().index()).copied().unwrap_or(false) == l.is_positive();
        let room = self.room.iter().map(|row| row.iter().map(|l| l.is_some_and(val)).collect()).collect();
        let hall = self.hall.iter().map(|row| row.iter().map(|hs| hs.iter().position(|l| l.is_some_and(val))).collect()).collect();
        (room, hall)
    }
}

/// Exactly `k` of `lits`, counting the smaller side with a totalizer; the counter's
/// clauses are definitions (always satisfiable), only the bounds are guarded.
fn exactly(cnf: &mut Cnf, lits: &[Lit], k: usize, guard: Lit) {
    let n = lits.len();
    if k > n {
        cnf.push(&[!guard]);
        return;
    }
    let (inputs, m): (Vec<Lit>, usize) = if k <= n - k { (lits.to_vec(), k) } else { (lits.iter().map(|&l| !l).collect(), n - k) };
    if m == 0 {
        for &l in &inputs {
            cnf.push(&[!l, !guard]);
        }
        return;
    }
    let mut t = Totalizer::new(cnf, &inputs, m + 1, true);
    if let Some(l) = t.at_most(cnf, m) {
        cnf.push(&[l, !guard]);
    }
    if let Some(l) = t.at_least(cnf, m) {
        cnf.push(&[l, !guard]);
    }
}

/// Most duties `t` can take on the slots `day` (in period order): available slots, no more
/// than `max_run` in consecutive periods, at most `max_day`.
pub fn day_cap(p: &Problem, t: usize, day: &[usize]) -> usize {
    // a parent comes when they said, with no daily or run limit, for the duties they take
    if p.teachers[t].parent {
        return day.iter().filter(|&&s| p.can_work(t, s) && any_post(p, t, s)).count().min(p.need(t));
    }
    // DP over the day's slots: state = length of the current run of consecutive periods.
    let run_max = if p.max_run == 0 { usize::MAX } else { p.max_run };
    let mut best: Vec<Option<usize>> = vec![Some(0)]; // best[r] = most duties with current run r
    let mut prev_period: Option<u32> = None;
    for &s in day {
        let avail = p.can_work(t, s) && any_post(p, t, s);
        let consecutive = prev_period.is_some_and(|q| p.slots[s].period == q + 1);
        let mut next: Vec<Option<usize>> = vec![None; best.len() + 1];
        for (r, v) in best.iter().enumerate() {
            let Some(v) = *v else { continue };
            // skip this slot: the run ends
            next[0] = next[0].max(Some(v));
            if avail {
                let nr = if consecutive { r + 1 } else { 1 };
                if nr <= run_max {
                    if nr >= next.len() {
                        next.resize(nr + 1, None);
                    }
                    next[nr] = next[nr].max(Some(v + 1));
                }
            }
        }
        best = next;
        prev_period = Some(p.slots[s].period);
    }
    let m = best.iter().flatten().copied().max().unwrap_or(0);
    if p.max_day == 0 { m } else { m.min(p.max_day) }
}

/// `t` could fill some post of slot `s` under the subject rule (rooms or corridors; a parent,
/// a 부감독 post away from their child's class).
pub fn any_post(p: &Problem, t: usize, s: usize) -> bool {
    if p.teachers[t].parent {
        return p.parent_can(t, s);
    }
    (0..p.rooms.len()).any(|r| p.room_size(s, r) > 0 && !p.subject_blocks_room(t, s, r)) || (0..p.halls.len()).any(|h| p.hall_need(s, h) > 0 && !p.subject_blocks_hall(t, s, h))
}

/// Most duties each teacher can take over the whole exam.
pub fn caps(p: &Problem) -> Vec<usize> {
    let days: Vec<Vec<usize>> = (0..p.days.len()).map(|d| p.day_slots(d)).collect();
    (0..p.teachers.len()).map(|t| days.iter().map(|ds| day_cap(p, t, ds)).sum()).collect()
}

/// The posts the teachers fill: all of them but the parents' duties.
pub fn teacher_posts(p: &Problem) -> usize {
    let total: usize = (0..p.slots.len()).map(|s| p.posts(s)).sum();
    total.saturating_sub((0..p.teachers.len()).map(|t| p.need(t)).sum())
}

/// 지난 감독 as counted for the shares: as written; a teacher with none written while others
/// have one (new this term, say) as the others' average for their 감면, so that they take an
/// ordinary share; none written at all, none. Parents: none.
pub fn priors(p: &Problem) -> Vec<f64> {
    let w = |t: &Teacher| f64::from(100 - t.reduce.min(100)) / 100.0;
    let (mut sum, mut ws) = (0.0, 0.0);
    for t in p.teachers.iter().filter(|t| !t.parent && w(t) > 0.0) {
        if let Some(x) = t.prior {
            sum += x;
            ws += w(t);
        }
    }
    let per = if ws > 0.0 { sum / ws } else { 0.0 };
    p.teachers.iter().map(|t| if t.parent { 0.0 } else { t.prior.unwrap_or(per * w(t)) }).collect()
}

/// Fair shares: the teachers' posts spread in proportion to `100 - 감면%`, no one above what
/// they can take (water filling). A parent's share is the duties they take.
pub fn targets(p: &Problem, cap: &[usize]) -> Vec<f64> {
    shares(p, cap).0
}

/// [`targets`] and the level they fill to: a teacher without 감면 who is not held back by
/// what they can take ends the year with this many duties. With 지난 감독 ([`priors`]) the
/// year's duties are what is spread: a share is the year's share less those done before,
/// never below none, so whoever did more before takes less now.
pub fn shares(p: &Problem, cap: &[usize]) -> (Vec<f64>, f64) {
    let total = teacher_posts(p);
    let w: Vec<f64> = p.teachers.iter().map(|t| if t.parent { 0.0 } else { f64::from(100 - t.reduce.min(100)) / 100.0 }).collect();
    let prior = priors(p);
    let share = |lambda: f64, t: usize| (lambda * w[t] - prior[t]).clamp(0.0, cap[t] as f64);
    let fill = |lambda: f64| -> f64 { (0..w.len()).map(|t| share(lambda, t)).sum() };
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    while fill(hi) < total as f64 && hi < 1e9 {
        hi *= 2.0;
    }
    for _ in 0..100 {
        let mid = (lo + hi) / 2.0;
        if fill(mid) < total as f64 { lo = mid } else { hi = mid }
    }
    ((0..w.len()).map(|t| if p.teachers[t].parent { p.need(t) as f64 } else { share(hi, t) }).collect(), hi)
}

/// Rooms `t` may watch in slot `s` (own subject by grade, homeroom), as a bit set over
/// the slot's active rooms.
pub fn allowed_rooms(p: &Problem, t: usize, s: usize, active: &[usize]) -> Vec<bool> {
    active.iter().map(|&r| p.room_ok(t, s, r)).collect()
}

/// Room `r` is open to `t` in slot `s` under the rules counted (`subject`: the by-grade
/// subject rule, `homeroom`: the homeroom rule). A parent: a room with a 부감독 post where
/// their child's class does not sit (that rule is theirs, always on).
fn open_to(p: &Problem, t: usize, s: usize, r: usize, subject: bool, homeroom: bool) -> bool {
    if p.teachers[t].parent {
        return p.room_need(s, r, Role::Assistant) > 0 && !p.is_homeroom(t, s, r);
    }
    !(subject && p.subject_blocks_room(t, s, r)) && !(homeroom && p.homeroom && p.is_homeroom(t, s, r))
}

/// Hall cuts of slot `s` for the parents alone: they take only 부감독 posts, so the parents
/// whose open rooms all lie in a set `Q` are at most the 부감독 posts in `Q`. The sets: every
/// room, and each parent's open rooms (all but those of their child's class).
pub fn parent_cuts(p: &Problem, s: usize) -> Vec<(Vec<usize>, usize)> {
    let parents: Vec<usize> = (0..p.teachers.len()).filter(|&t| p.teachers[t].parent).collect();
    let active: Vec<usize> = (0..p.rooms.len()).filter(|&r| p.room_need(s, r, Role::Assistant) > 0).collect();
    if parents.is_empty() || active.is_empty() {
        return Vec::new();
    }
    let open: Vec<Vec<bool>> = parents.iter().map(|&t| active.iter().map(|&r| !p.is_homeroom(t, s, r)).collect()).collect();
    let mut sets: Vec<Vec<bool>> = vec![vec![true; active.len()]];
    for o in &open {
        if !sets.contains(o) {
            sets.push(o.clone());
        }
    }
    let mut out = Vec::new();
    for q in sets {
        let bound: usize = active.iter().zip(&q).filter(|(_, b)| **b).map(|(&r, _)| p.room_need(s, r, Role::Assistant)).sum();
        let who: Vec<usize> = parents.iter().zip(&open).filter(|(_, o)| o.iter().zip(&q).all(|(a, b)| !*a || *b)).map(|(&t, _)| t).collect();
        if who.len() > bound {
            out.push((who, bound));
        }
    }
    out
}

/// Hall's condition for the stage-2 matching of slot `s`, as cuts: for each set `Q` of
/// rooms (all rooms but one; in the by-grade subject rule also the rooms of a set of grades,
/// with and without one room), the teachers who may only watch rooms in `Q` are at most
/// the posts in `Q`. With the homeroom rule alone (each teacher kept from at most one room)
/// these are exactly Hall's condition; other cases are caught when the matching is built,
/// and a cut is added then. A slot with rooms used slot by slot (a seating) has its own
/// sets (`seated_cuts`).
pub fn hall_cuts(p: &Problem, s: usize, subject: bool, homeroom: bool) -> Vec<(Vec<usize>, usize)> {
    let active: Vec<usize> = (0..p.rooms.len()).filter(|&r| p.room_size(s, r) > 0).collect();
    if active.is_empty() {
        return Vec::new();
    }
    if active.iter().any(|&r| !p.rooms[r].uses.is_empty()) {
        return seated_cuts(p, s, subject, homeroom, &active);
    }
    let posts = |q: &[bool]| -> usize { active.iter().enumerate().filter(|(i, _)| q[*i]).map(|(_, &r)| p.room_size(s, r)).sum() };
    let allowed: Vec<Vec<bool>> = (0..p.teachers.len()).map(|t| active.iter().map(|&r| open_to(p, t, s, r, subject, homeroom)).collect()).collect();
    let mut families: Vec<Vec<bool>> = Vec::new();
    let mut grades: Vec<u32> = active.iter().map(|&r| p.rooms[r].grade).collect();
    grades.sort();
    grades.dedup();
    let mut grade_sets: Vec<Vec<bool>> = vec![vec![true; active.len()]];
    if subject && p.own_subject == SubjectRule::Grade && grades.len() > 1 && grades.len() <= 6 {
        for mask in 1u32..(1 << grades.len()) - 1 {
            grade_sets.push(active.iter().map(|&r| mask >> grades.iter().position(|&g| g == p.rooms[r].grade).unwrap_or(0) & 1 == 1).collect());
        }
    }
    for q in grade_sets {
        if q.iter().any(|b| !*b) {
            families.push(q.clone());
        }
        if homeroom && p.homeroom {
            for i in 0..active.len() {
                if q[i] {
                    let mut q2 = q.clone();
                    q2[i] = false;
                    families.push(q2);
                }
            }
        }
    }
    let mut out = Vec::new();
    for q in families {
        let bound = posts(&q);
        let who: Vec<usize> = (0..p.teachers.len()).filter(|&t| allowed[t].iter().zip(&q).all(|(a, b)| !*a || *b)).collect();
        if who.len() > bound {
            out.push((who, bound));
        }
    }
    out
}

/// A room's group under the by-grade subject rule: the rooms of a group are kept from the
/// same teachers. Its grade, or, for a room used slot by slot, the exams sat there.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Key<'a> {
    Grade(u32),
    Exams(Vec<&'a str>),
}

/// Hall cuts for a slot whose rooms come from a seating, where each room holds its own
/// exams and the homeroom rule keeps a teacher from every room their class sits in. The
/// sets `Q`: all rooms; under the by-grade subject rule the unions of rooms sitting the same
/// exams (up to six groups) and the rooms each teacher may watch; each of these without the
/// rooms of a class. Sets as bit words, so a school's few hundred sets stay cheap; what they
/// miss is caught when the matching is built.
fn seated_cuts(p: &Problem, s: usize, subject: bool, homeroom: bool, active: &[usize]) -> Vec<(Vec<usize>, usize)> {
    let words = active.len().div_ceil(64);
    let bits = |f: &dyn Fn(usize) -> bool| -> Vec<u64> {
        let mut v = vec![0u64; words];
        for (i, &r) in active.iter().enumerate() {
            if f(r) {
                v[i / 64] |= 1 << (i % 64);
            }
        }
        v
    };
    let size: Vec<usize> = active.iter().map(|&r| p.room_size(s, r)).collect();
    let posts = |q: &[u64]| -> usize { (0..active.len()).filter(|i| q[i / 64] >> (i % 64) & 1 == 1).map(|i| size[i]).sum() };
    let by_subject = subject && p.own_subject == SubjectRule::Grade;
    let by_home = homeroom && p.homeroom;
    let nt = p.teachers.len();
    let allowed: Vec<Vec<u64>> = (0..nt).map(|t| bits(&|r| open_to(p, t, s, r, by_subject, by_home))).collect();
    let all = bits(&|_| true);
    let mut sets: Vec<Vec<u64>> = vec![all.clone()];
    let mut subject_sets: Vec<Vec<u64>> = Vec::new();
    if by_subject {
        // groups in the order they first appear (the exams as the room's use lists them)
        let key = |r: usize| -> Key<'_> { if p.rooms[r].uses.is_empty() { Key::Grade(p.rooms[r].grade) } else { Key::Exams(p.room_exams(s, r)) } };
        let keys_of: Vec<Key<'_>> = active.iter().map(|&r| key(r)).collect();
        let mut keys: Vec<&Key<'_>> = Vec::new();
        for k in &keys_of {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        if keys.len() > 1 && keys.len() <= 6 {
            for mask in 1u32..(1 << keys.len()) - 1 {
                let mut q = vec![0u64; words];
                for (i, k) in keys_of.iter().enumerate() {
                    if mask >> keys.iter().position(|x| *x == k).unwrap_or(0) & 1 == 1 {
                        q[i / 64] |= 1 << (i % 64);
                    }
                }
                sets.push(q);
            }
        }
        for t in 0..nt {
            let q = bits(&|r| !p.subject_blocks_room(t, s, r));
            if !subject_sets.contains(&q) {
                subject_sets.push(q);
            }
        }
    }
    let mut homes: Vec<Vec<u64>> = Vec::new();
    if by_home {
        for t in 0..nt {
            let b = bits(&|r| p.is_homeroom(t, s, r));
            if b.iter().any(|w| *w != 0) && !homes.contains(&b) {
                homes.push(b);
            }
        }
    }
    let mut families: Vec<Vec<u64>> = Vec::new();
    let push = |q: Vec<u64>, families: &mut Vec<Vec<u64>>| {
        if q != all && !families.contains(&q) {
            families.push(q);
        }
    };
    for q in &sets {
        push(q.clone(), &mut families);
    }
    // a teacher's own rooms, and those of each, all rooms too, without a class's rooms
    let mut base = vec![all.clone()];
    for q in subject_sets {
        push(q.clone(), &mut families);
        base.push(q);
    }
    for q in &base {
        for b in &homes {
            if q.iter().zip(b).any(|(x, y)| x & y != 0) {
                push(q.iter().zip(b).map(|(x, y)| x & !y).collect(), &mut families);
            }
        }
    }
    let mut out = Vec::new();
    for q in families {
        let bound = posts(&q);
        let who: Vec<usize> = (0..nt).filter(|&t| allowed[t].iter().zip(&q).all(|(a, b)| a & !b == 0)).collect();
        if who.len() > bound {
            out.push((who, bound));
        }
    }
    out
}

/// Small deterministic shuffle of teacher order for variable creation (variety per seed).
fn order(n: usize, seed: u64) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    if seed == 0 {
        return v;
    }
    let mut x = seed ^ 0x9E37_79B9_7F4A_7C15;
    for i in (1..n).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
    v
}

/// Build the model of `p`.
pub fn build(p: &Problem) -> Model {
    let nt = p.teachers.len();
    let ns = p.slots.len();
    let nh = p.halls.len();
    let mut m = Model {
        cnf: Cnf::new(),
        selectors: Vec::new(),
        room: vec![vec![None; ns]; nt],
        hall: vec![vec![vec![None; nh]; ns]; nt],
        busy: vec![vec![None; ns]; nt],
        soft: Vec::new(),
        terms: Vec::new(),
        target: Vec::new(),
        cap: Vec::new(),
        cuts: 0,
        keep: Vec::new(),
        keep_weight: 0,
        forced: 0,
    };
    // variables, teacher order shuffled by the seed; a parent only where a 부감독 post is
    // open, never in a corridor
    for s in 0..ns {
        let rp = p.room_posts(s);
        let ap: usize = (0..p.rooms.len()).map(|r| p.room_need(s, r, Role::Assistant)).sum();
        for &t in &order(nt, p.seed.wrapping_add(s as u64)) {
            let parent = p.teachers[t].parent;
            if rp > 0 && (!parent || ap > 0) {
                m.room[t][s] = Some(m.cnf.new_var().pos());
            }
            for h in 0..nh {
                if p.hall_need(s, h) > 0 && !parent {
                    m.hall[t][s][h] = Some(m.cnf.new_var().pos());
                }
            }
        }
    }
    // busy <-> one of them; at most one place per slot
    for t in 0..nt {
        for s in 0..ns {
            let places: Vec<Lit> = m.room[t][s].into_iter().chain(m.hall[t][s].iter().flatten().copied()).collect();
            match places.len() {
                0 => {}
                1 => m.busy[t][s] = Some(places[0]),
                _ => {
                    let b = m.cnf.new_var().pos();
                    for &x in &places {
                        m.cnf.push(&[!x, b]);
                    }
                    let mut c = places.clone();
                    c.push(!b);
                    m.cnf.push(&c);
                    encode::at_most_one(&mut m.cnf, &places);
                    m.busy[t][s] = Some(b);
                }
            }
        }
    }
    // Need(s): exactly the posts
    for s in 0..ns {
        if p.posts(s) == 0 {
            continue;
        }
        let g = m.sel(Origin::Need(s));
        let rp = p.room_posts(s);
        if rp > 0 {
            let lits: Vec<Lit> = (0..nt).filter_map(|t| m.room[t][s]).collect();
            exactly(&mut m.cnf, &lits, rp, g);
        }
        for h in 0..nh {
            let k = p.hall_need(s, h);
            if k > 0 {
                let lits: Vec<Lit> = (0..nt).filter_map(|t| m.hall[t][s][h]).collect();
                exactly(&mut m.cnf, &lits, k, g);
            }
        }
    }
    // Teacher(t): days off, exemption; for a parent also the child rule where it leaves no
    // room, and exactly the duties they take
    for t in 0..nt {
        let away: Vec<usize> = (0..ns).filter(|&s| p.away(t, s) && m.busy[t][s].is_some()).collect();
        let parent = p.teachers[t].parent;
        if away.is_empty() && !parent {
            continue;
        }
        let g = m.sel(Origin::Teacher(t));
        for s in away {
            let b = m.busy[t][s].unwrap_or(g);
            m.cnf.push(&[!g, !b]);
        }
        if parent {
            let mut come: Vec<Lit> = Vec::new();
            for s in (0..ns).filter(|&s| !p.away(t, s)) {
                let Some(x) = m.room[t][s] else { continue };
                if p.parent_can(t, s) {
                    come.push(x);
                } else {
                    m.cnf.push(&[!g, !x]);
                }
            }
            exactly(&mut m.cnf, &come, p.need(t), g);
        }
    }
    // Subject(s)
    if p.own_subject != SubjectRule::Off {
        for s in 0..ns {
            let mut clauses: Vec<Lit> = Vec::new();
            for t in 0..nt {
                if p.subject_blocks_slot(t, s) {
                    clauses.extend(m.busy[t][s]);
                    continue;
                }
                if p.own_subject == SubjectRule::Grade {
                    for h in 0..nh {
                        if p.subject_blocks_hall(t, s, h) {
                            clauses.extend(m.hall[t][s][h]);
                        }
                    }
                    let active: Vec<usize> = (0..p.rooms.len()).filter(|&r| p.room_active(s, r)).collect();
                    if !active.is_empty() && active.iter().all(|&r| p.subject_blocks_room(t, s, r)) {
                        clauses.extend(m.room[t][s]);
                    }
                }
            }
            if !clauses.is_empty() {
                let g = m.sel(Origin::Subject(s));
                for l in clauses {
                    m.cnf.push(&[!g, !l]);
                }
            }
        }
    }
    // Hall's condition for the rooms: under each rule alone (guarded by it alone) and under
    // both together, so that a clash names only the rules it needs
    for s in 0..ns {
        let hr = p.homeroom && (0..nt).any(|t| (0..p.rooms.len()).any(|r| p.room_active(s, r) && p.is_homeroom(t, s, r)));
        let sj = p.own_subject == SubjectRule::Grade;
        let mut seen: Vec<(Vec<usize>, usize)> = Vec::new();
        let mut modes: Vec<(bool, bool, Vec<Origin>)> = Vec::new();
        if hr {
            modes.push((false, true, vec![Origin::Homeroom(s)]));
        }
        if sj {
            modes.push((true, false, vec![Origin::Subject(s)]));
        }
        if hr && sj {
            modes.push((true, true, vec![Origin::Homeroom(s), Origin::Subject(s)]));
        }
        // a parent's open rooms come from their own rule (the child's class): it guards
        // the cuts they are in as well
        let with_parents = |origins: &[Origin], who: &[usize]| -> Vec<Origin> {
            let mut v = origins.to_vec();
            v.extend(who.iter().filter(|&&t| p.child_binds(t, s)).map(|&t| Origin::Teacher(t)));
            v
        };
        for (subject, homeroom, origins) in modes {
            for cut in hall_cuts(p, s, subject, homeroom) {
                if !seen.contains(&cut) {
                    m.add_cut(s, &cut.0, cut.1, &with_parents(&origins, &cut.0));
                    seen.push(cut);
                }
            }
        }
        for cut in parent_cuts(p, s) {
            if !seen.contains(&cut) {
                m.add_cut(s, &cut.0, cut.1, &with_parents(&[], &cut.0));
                seen.push(cut);
            }
        }
    }
    // Daily(d) and Run(d)
    for d in 0..p.days.len() {
        let ds = p.day_slots(d);
        if p.max_day > 0 && ds.len() > p.max_day {
            let g = m.sel(Origin::Daily(d));
            for t in (0..nt).filter(|&t| !p.teachers[t].parent) {
                let lits: Vec<Lit> = ds.iter().filter_map(|&s| m.busy[t][s]).collect();
                if lits.len() > p.max_day {
                    m.guarded(&[g], |c| encode::at_most_k(c, &lits, p.max_day));
                }
            }
        }
        if p.max_run > 0 {
            let k = p.max_run + 1;
            let windows: Vec<Vec<usize>> = (0..ds.len())
                .filter_map(|i| {
                    let w: Vec<usize> = ds[i..].iter().take(k).copied().collect();
                    let consecutive = w.len() == k && w.windows(2).all(|x| p.slots[x[1]].period == p.slots[x[0]].period + 1);
                    consecutive.then_some(w)
                })
                .collect();
            if !windows.is_empty() {
                let g = m.sel(Origin::Run(d));
                for t in (0..nt).filter(|&t| !p.teachers[t].parent) {
                    for w in &windows {
                        let mut c: Vec<Lit> = w.iter().filter_map(|&s| m.busy[t][s].map(|b| !b)).collect();
                        if c.len() == k {
                            c.push(!g);
                            m.cnf.push(&c);
                        }
                    }
                }
            }
        }
    }
    // Lock(i)
    for (i, l) in p.locks.iter().enumerate() {
        let g = m.sel(Origin::Lock(i));
        let lit = match l.place {
            Place::Room(_) => m.room[l.teacher][l.slot],
            Place::Hall(h) => m.hall[l.teacher][l.slot][h],
        };
        match lit {
            Some(x) => m.cnf.push(&[!g, x]),
            None => m.cnf.push(&[!g]),
        }
    }
    soft(p, &mut m);
    if !p.from.is_empty() {
        keep(p, &mut m);
    }
    m
}

/// 바뀐 곳만 고치기: a soft clause for every place variable to keep its value in the
/// previous timetable, each heavier than all the fair-share clauses together.
fn keep(p: &Problem, m: &mut Model) {
    let fair: u64 = m.soft.iter().fold(0u64, |a, x| a.saturating_add(x.1));
    m.keep_weight = fair.saturating_add(1);
    let (nt, ns, nh) = (p.teachers.len(), p.slots.len(), p.halls.len());
    let mut was_room = vec![vec![false; ns]; nt];
    let mut was_hall = vec![vec![None; ns]; nt];
    for d in &p.from {
        match d.place {
            Place::Room(_) => was_room[d.teacher][d.slot] = true,
            Place::Hall(h) => was_hall[d.teacher][d.slot] = Some(h),
        }
    }
    for t in 0..nt {
        for s in 0..ns {
            match m.room[t][s] {
                Some(l) => m.keep.push((l, was_room[t][s])),
                None => m.forced += usize::from(was_room[t][s]),
            }
            for h in 0..nh {
                let was = was_hall[t][s] == Some(h);
                match m.hall[t][s][h] {
                    Some(l) => m.keep.push((l, was)),
                    None => m.forced += usize::from(was),
                }
            }
        }
    }
    let w = m.keep_weight;
    for i in 0..m.keep.len() {
        let (l, was) = m.keep[i];
        m.soft.push((vec![if was { l } else { !l }], w));
    }
}

/// Add the soft clauses (fair shares).
fn soft(p: &Problem, m: &mut Model) {
    let nt = p.teachers.len();
    let ns = p.slots.len();
    m.cap = caps(p);
    m.target = targets(p, &m.cap);
    let total: f64 = (0..ns).map(|s| p.posts(s) as f64).sum();
    if total == 0.0 {
        return;
    }
    let first: f64 = (0..ns).filter(|&s| p.is_first(s)).map(|s| p.posts(s) as f64).sum();
    let last: f64 = (0..ns).filter(|&s| p.is_last(s)).map(|s| p.posts(s) as f64).sum();
    let halls: f64 = (0..ns).map(|s| (0..p.halls.len()).map(|h| p.hall_need(s, h)).sum::<usize>() as f64).sum();
    // corridors are the teachers' alone: their share is of the teachers' posts
    let teachers = teacher_posts(p) as f64;
    let w = p.weights;
    for t in 0..nt {
        if p.teachers[t].reduce >= 100 || p.teachers[t].parent {
            continue;
        }
        let tau = m.target[t];
        // total duties: under and over the share
        let lits: Vec<Lit> = (0..ns).filter(|&s| !p.away(t, s)).filter_map(|s| m.busy[t][s]).collect();
        if w.fair > 0 && !lits.is_empty() {
            let tot = Totalizer::new(&mut m.cnf, &lits, lits.len(), true);
            let o = tot.outputs().to_vec();
            let hi = (tau - 1e-9).ceil().max(0.0) as usize;
            let lo = (tau + 1e-9).floor().max(0.0) as usize;
            for k in hi + 1..=o.len() {
                m.soft.push((vec![!o[k - 1]], w.fair * (k - hi) as u64));
            }
            for k in 1..=lo.min(o.len()) {
                m.soft.push((vec![o[k - 1]], w.fair * (lo - k + 1) as u64));
            }
            m.terms.push(Term { lits, lo, hi, weight: w.fair });
        }
        let over = |m: &mut Model, lits: Vec<Lit>, share: f64, weight: u64| {
            if weight == 0 || lits.is_empty() {
                return;
            }
            let hi = (share - 1e-9).ceil().max(0.0) as usize;
            if hi >= lits.len() {
                return;
            }
            let tot = Totalizer::new(&mut m.cnf, &lits, lits.len(), false);
            let o = tot.outputs().to_vec();
            for k in hi + 1..=o.len() {
                m.soft.push((vec![!o[k - 1]], weight * (k - hi) as u64));
            }
            m.terms.push(Term { lits, lo: 0, hi, weight });
        };
        let f: Vec<Lit> = (0..ns).filter(|&s| p.is_first(s) && !p.away(t, s)).filter_map(|s| m.busy[t][s]).collect();
        over(m, f, tau * first / total, w.edge);
        let l: Vec<Lit> = (0..ns).filter(|&s| p.is_last(s) && !p.away(t, s)).filter_map(|s| m.busy[t][s]).collect();
        over(m, l, tau * last / total, w.edge);
        let h: Vec<Lit> = (0..ns).flat_map(|s| m.hall[t][s].iter().flatten().copied().collect::<Vec<_>>()).collect();
        over(m, h, if teachers > 0.0 { tau * halls / teachers } else { 0.0 }, w.hall);
    }
}

/// Role of a room post index in slot `s`: the first `chief` posts of a room are 정, then 부.
pub fn post_role(p: &Problem, s: usize, r: usize, k: usize) -> Role {
    if k < p.room_need(s, r, Role::Chief) { Role::Chief } else { Role::Assistant }
}
