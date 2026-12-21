//! From a problem to an answer: counting checks in plain words first, then SAT with every
//! rule assumed, then (on failure) the smallest set of rules that cannot hold together with
//! a DRAT proof that they cannot, or (on success) MaxSAT for the fair shares (and, where it
//! stops short of a proof, a few teachers' places at a time solved again: [`improve`]) and
//! the room matching of stage 2.

use std::collections::BTreeMap;

use satkit::maxsat::{self, Hooks, Options};
use satkit::{Cnf, Config, DratFormat, Limits, Lit, Restarts, Solver, Status, Wcnf, check_drat};

use crate::model::{self, Model, Origin};
use crate::problem::{Duty, Place, Problem, Role, SubjectRule};
use crate::rooms;

/// Proof that a set of rules cannot hold together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proof {
    /// The proof was replayed to the empty clause by satkit's checker.
    pub verified: bool,
    /// Lemmas (learned clauses) in the proof.
    pub lemmas: u64,
    /// Size of the binary DRAT proof.
    pub bytes: usize,
}

/// Search statistics (deterministic: the same problem gives the same numbers).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Variables of the model.
    pub vars: u32,
    /// Hard clauses.
    pub clauses: usize,
    /// Soft clauses.
    pub soft: usize,
    /// Conflicts in the SAT phase (and the core shrinking).
    pub conflicts: u64,
    /// SAT calls (all phases).
    pub sat_calls: u64,
    /// Hall cuts added after a stage-2 matching failed.
    pub late_cuts: usize,
}

/// The answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Every rule holds.
    Assigned {
        /// The duties, by slot.
        duties: Vec<Duty>,
        /// `Some(true)`: the fair shares are met as well as possible; `Some(false)`: the
        /// best found within the budget; `None`: nothing to optimise.
        optimal: Option<bool>,
        /// Preference cost (weighted soft clauses broken).
        cost: u64,
        /// Proven lower bound on the cost.
        lower_bound: u64,
    },
    /// These rules cannot all hold.
    Conflict {
        /// The clashing rules.
        rules: Vec<Origin>,
        /// Plain words for a counting clash.
        reason: Option<String>,
        /// No rule can be dropped from `rules` and keep the clash (each was tested).
        minimal: bool,
        /// DRAT proof of the clash, checked.
        proof: Option<Proof>,
    },
    /// The work budget ran out before an answer.
    Unknown,
}

/// The SAT solver, with Luby restarts: satkit's default (Glucose) restarts can go a very
/// long way without a restart on these models (research/seatplan/README.md, and
/// research/proctor/README.md for this model).
fn solver() -> Solver {
    Solver::with_config(Config { restarts: Restarts::Luby, ..Config::default() })
}

/// Words for a rule.
pub fn origin_label(p: &Problem, o: Origin) -> String {
    match o {
        Origin::Need(s) => format!("{} 감독 {}자리 채우기", p.slot_label(s), p.posts(s)),
        Origin::Teacher(t) => {
            let x = &p.teachers[t];
            if x.parent {
                return parent_label(p, t);
            }
            if x.reduce >= 100 {
                format!("{} 감독 면제", x.name)
            } else {
                format!("{} 제외({})", x.name, x.off_text)
            }
        }
        Origin::Subject(s) => {
            let mut subs: Vec<String> = Vec::new();
            for e in &p.slots[s].exams {
                if !subs.contains(&e.1) {
                    subs.push(e.1.clone());
                }
            }
            let what = if p.own_subject == SubjectRule::Grade { "자기 과목 시험 학년 감독 안 함" } else { "자기 과목 시험 시간 감독 안 함" };
            format!("{} {what}({})", p.slot_label(s), subs.join(", "))
        }
        Origin::Homeroom(s) => format!("{} 담임 반 고사실 감독 안 함", p.slot_label(s)),
        Origin::Daily(d) => format!("{} 하루 최대 {}번", p.days[d].label, p.max_day),
        Origin::Run(d) => format!("{} 연속 최대 {}교시", p.days[d].label, p.max_run),
        Origin::Lock(i) => format!("고정: {}", p.duty_label(&p.locks[i])),
    }
}

/// A parent's own rule in words: `학부모 김민지(12/16 1,2교시에 2번, 자녀 반 2-3 고사실 피하기)`.
pub fn parent_label(p: &Problem, t: usize) -> String {
    let x = &p.teachers[t];
    let when = if x.off_text.is_empty() { String::new() } else { format!("{}에 ", x.off_text) };
    let mut parts = vec![format!("{when}{}번", p.need(t))];
    if let Some(c) = x.class {
        parts.push(format!("자녀 반 {} 고사실 피하기", crate::text::class_name(c)));
    }
    format!("학부모 {}({})", x.name, parts.join(", "))
}

fn conflict(rules: Vec<Origin>, reason: String) -> Answer {
    let mut rules = rules;
    rules.sort();
    rules.dedup();
    Answer::Conflict { rules, reason: Some(reason), minimal: false, proof: None }
}

/// Solve `p`.
pub fn solve(p: &Problem) -> (Answer, Stats) {
    let mut stats = Stats::default();
    if let Some(a) = precheck(p) {
        return (a, stats);
    }
    let mut m = model::build(p);
    stats.soft = m.soft.len();
    for _round in 0..24 {
        stats.vars = m.cnf.num_vars();
        stats.clauses = m.cnf.len();
        let mut s = solver();
        m.cnf.load_into(&mut s);
        // 바뀐 곳만 고치기: the first decisions try the previous timetable
        for &(l, was) in &m.keep {
            s.set_phase(l.var(), was == l.is_positive());
        }
        let sel: Vec<Lit> = m.selectors.iter().map(|x| x.0).collect();
        let st = s.solve_limited(&sel, Limits { conflicts: Some(p.effort), propagations: None }, None);
        stats.sat_calls += 1;
        stats.conflicts += s.stats().conflicts;
        match st {
            Status::Unknown => return (Answer::Unknown, stats),
            Status::Unsat => {
                let a = explain(p, &m, &mut s);
                stats.conflicts = s.stats().conflicts;
                stats.sat_calls += s.stats().solves;
                return (a, stats);
            }
            Status::Sat => {
                let first = s.model().to_vec();
                let (mut bits, mut optimal, mut cost, lb, calls) = if m.soft.is_empty() { (first, None, 0, 0, 0) } else { optimise(p, &m, &first) };
                stats.sat_calls += calls;
                if optimal == Some(false) && m.keep.is_empty() {
                    let (b, c, calls) = improve(p, &m, bits, p.polls);
                    stats.sat_calls += calls;
                    (bits, cost) = (b, c);
                    if cost <= lb {
                        optimal = Some(true);
                    }
                }
                let (room, hall) = m.decode(&bits);
                match rooms::assign(p, &room, &hall) {
                    Ok(duties) => return (Answer::Assigned { duties, optimal, cost, lower_bound: lb }, stats),
                    Err(cut) => {
                        if cut.who.is_empty() {
                            return (Answer::Unknown, stats);
                        }
                        let mut origins = Vec::new();
                        if p.homeroom {
                            origins.push(Origin::Homeroom(cut.slot));
                        }
                        if p.own_subject == SubjectRule::Grade {
                            origins.push(Origin::Subject(cut.slot));
                        }
                        for (i, l) in p.locks.iter().enumerate() {
                            if l.slot == cut.slot && matches!(l.place, Place::Room(_)) {
                                origins.push(Origin::Lock(i));
                            }
                        }
                        // parents kept from their child's class's rooms
                        origins.extend(cut.who.iter().filter(|&&t| p.child_binds(t, cut.slot)).map(|&t| Origin::Teacher(t)));
                        let before = m.cuts;
                        m.add_cut(cut.slot, &cut.who, cut.bound, &origins);
                        stats.late_cuts += 1;
                        if m.cuts == before {
                            return (Answer::Unknown, stats);
                        }
                    }
                }
            }
        }
    }
    (Answer::Unknown, stats)
}

/// The MaxSAT instance: every rule hard, the soft clauses of the fair shares.
fn instance(m: &Model) -> Wcnf {
    let mut w = Wcnf::new();
    w.hard = m.cnf.clone();
    for (s, _) in &m.selectors {
        w.hard.push(&[*s]);
    }
    for (c, wt) in &m.soft {
        w.add_soft(c, *wt);
    }
    w
}

/// MaxSAT over the soft clauses with every rule hard. Returns the model, whether it is
/// optimal, its cost, the lower bound and the SAT calls made.
fn optimise(p: &Problem, m: &Model, fallback: &[bool]) -> (Vec<bool>, Option<bool>, u64, u64, u64) {
    let w = instance(m);
    // The terminate hook is polled about every 16 conflicts: a deterministic budget.
    let mut polls = 0u64;
    let polls_max = p.polls;
    let mut stop = || {
        polls += 1;
        polls > polls_max
    };
    // 바뀐 곳만 고치기 starts from the first model, found near the previous timetable
    let opts = if m.keep.is_empty() { Options::default() } else { Options { hint: fallback.to_vec(), ..Options::default() } };
    let r = maxsat::solve(&w, &opts, &mut Hooks { terminate: Some(&mut stop), improved: None });
    // Costs by the counts (Model::cost), not by the soft clauses: a model short of the
    // optimum can carry totalizer outputs that overstate its counts. Repairing, the places
    // changed come first (keep_weight each; 0 otherwise).
    let kept = |b: &[bool]| m.keep_weight.saturating_mul((m.changes(b) - m.forced) as u64);
    let total = |b: &[bool]| kept(b).saturating_add(m.cost(b));
    let (bits, cost, whole) = match r.outcome {
        maxsat::Outcome::Optimum | maxsat::Outcome::Feasible if total(&r.model) <= total(fallback) => {
            let (c, t) = (m.cost(&r.model), total(&r.model));
            (r.model, c, t)
        }
        _ => (fallback.to_vec(), m.cost(fallback), total(fallback)),
    };
    let optimal = (r.outcome == maxsat::Outcome::Optimum && r.cost == Some(whole)) || whole <= r.lower_bound;
    let lb = r.lower_bound.saturating_sub(kept(&bits));
    (bits, Some(optimal), cost, lb.min(cost), r.sat_calls)
}

/// Large-neighbourhood search after a MaxSAT search that stopped short of a proof: from the
/// best model, part of it is freed, everything else fixed as it is, and that part solved
/// again under a small budget; a model that costs less is kept. The parts take turns: the
/// places of a few teachers (one whose counts cost something, with others drawn at random;
/// more teachers when such parts stop paying), and every teacher's places in a few exam
/// periods (one where someone over a share of 1st or last periods is on duty, with others
/// drawn at random), where a 1st-period duty can change hands for a later one. Tight shares
/// (지난 감독 asking whoever did fewer before to take more now) can leave the whole search on
/// one hard SAT call that such a part solves at once. Deterministic: the draws come from the
/// problem's seed, the budget is `polls` terminate polls in all. Returns the model, its cost
/// by the counts ([`Model::cost`]) and the SAT calls made.
fn improve(p: &Problem, m: &Model, mut best: Vec<bool>, polls: u64) -> (Vec<bool>, u64, u64) {
    const PER: u64 = 64;
    let (nt, ns) = (p.teachers.len(), p.slots.len());
    let w = instance(m);
    // each teacher's place variables by slot, and the teacher each counted term belongs to
    let places: Vec<Vec<Vec<Lit>>> = (0..nt)
        .map(|t| {
            (0..ns)
                .map(|s| {
                    let mut v: Vec<Lit> = m.room[t][s].iter().copied().collect();
                    v.extend(m.hall[t][s].iter().flatten().copied());
                    v
                })
                .collect()
        })
        .collect();
    let mut owner = vec![usize::MAX; m.cnf.num_vars() as usize];
    for (t, (busy, place)) in m.busy.iter().zip(&places).enumerate() {
        for l in busy.iter().flatten().chain(place.iter().flatten()) {
            owner[l.var().index()] = t;
        }
    }
    let val = |b: &[bool], l: Lit| b.get(l.var().index()).copied().unwrap_or(false) == l.is_positive();
    let busy = |b: &[bool], t: usize, s: usize| m.busy[t][s].is_some_and(|l| val(b, l));
    let edge = |s: usize| p.is_first(s) || p.is_last(s);
    let mut cost = m.cost(&best);
    let mut rng = p.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = move |n: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % n.max(1) as u64) as usize
    };
    let (mut used, mut calls, mut idle, mut turn) = (0u64, 0u64, 0usize, 0usize);
    // parts of 8 teachers or 3 periods; when they stop paying, larger ones
    let (mut size, mut periods) = (8.min(nt), 3.min(ns));
    let give_up = (3 * nt / 8).max(12);
    while used < polls && cost > 0 && nt > 1 {
        if idle >= give_up {
            if size == nt && periods == ns {
                break;
            }
            (size, periods, idle) = ((size * 3 / 2).min(nt), (periods + 1).min(ns), 0);
        }
        // the teachers whose terms cost something now, dearest first
        let mut owes = vec![0u64; nt];
        for term in &m.terms {
            let Some(t) = term.lits.first().map(|l| owner[l.var().index()]).filter(|&t| t < nt) else { continue };
            owes[t] += term.cost(term.lits.iter().filter(|&&l| val(&best, l)).count());
        }
        let mut hot: Vec<usize> = (0..nt).filter(|&t| owes[t] > 0).collect();
        hot.sort_by(|&a, &b| owes[b].cmp(&owes[a]).then(a.cmp(&b)));
        let (mut free_t, mut free_s) = (vec![false; nt], vec![false; ns]);
        if turn % 2 == 0 {
            if !hot.is_empty() {
                free_t[hot[(turn / 2) % hot.len()]] = true;
                free_t[hot[next(hot.len())]] = true;
            }
            let mut n = free_t.iter().filter(|&&f| f).count();
            while n < size {
                let t = next(nt);
                if !free_t[t] {
                    free_t[t] = true;
                    n += 1;
                }
            }
        } else {
            // a 1st or last period where someone who owes is on duty, and others
            let owing: Vec<usize> = (0..ns).filter(|&s| edge(s) && hot.iter().any(|&t| busy(&best, t, s))).collect();
            if !owing.is_empty() {
                free_s[owing[next(owing.len())]] = true;
            }
            let mut n = free_s.iter().filter(|&&f| f).count();
            while n < periods {
                let s = next(ns);
                if !free_s[s] {
                    free_s[s] = true;
                    n += 1;
                }
            }
        }
        turn += 1;
        let mut part = w.clone();
        for t in 0..nt {
            for s in (0..ns).filter(|&s| !free_t[t] && !free_s[s]) {
                for &l in &places[t][s] {
                    part.hard.push(&[if val(&best, l) { l } else { !l }]);
                }
            }
        }
        let (mut spent, per) = (0u64, PER.min(polls - used));
        let mut stop = || {
            spent += 1;
            spent > per
        };
        let r = maxsat::solve(&part, &Options { hint: best.clone(), ..Options::default() }, &mut Hooks { terminate: Some(&mut stop), improved: None });
        used += spent;
        calls += r.sat_calls;
        let c = if matches!(r.outcome, maxsat::Outcome::Optimum | maxsat::Outcome::Feasible) { m.cost(&r.model) } else { u64::MAX };
        if c < cost {
            (best, cost, idle) = (r.model, c, 0);
        } else {
            idle += 1;
        }
    }
    (best, cost, calls)
}

/// On UNSAT: shrink the failed selectors to a set where every member is needed, and prove
/// that set unsatisfiable with a DRAT proof checked by satkit's checker.
fn explain(p: &Problem, m: &Model, solver: &mut Solver) -> Answer {
    let origin: BTreeMap<Lit, Origin> = m.selectors.iter().map(|&(l, o)| (l, o)).collect();
    let mut core: Vec<Lit> = solver.failed_assumptions().to_vec();
    if core.is_empty() {
        return Answer::Conflict { rules: Vec::new(), reason: Some("감독 자리와 선생님 수가 맞지 않아요".into()), minimal: true, proof: None };
    }
    // Try dropping slots first (to point at as few exam times as possible), then
    // individual teachers' days off, then the general rules.
    core.sort_by_key(|l| match origin[l] {
        Origin::Need(s) => (0, s),
        Origin::Teacher(t) => (1, t),
        Origin::Lock(i) => (2, i),
        Origin::Homeroom(s) => (3, s),
        Origin::Subject(s) => (4, s),
        Origin::Run(d) => (5, d),
        Origin::Daily(d) => (6, d),
    });
    let step = Limits { conflicts: Some((p.effort / 8).max(2_000)), propagations: None };
    let mut minimal = true;
    let mut i = 0;
    while i < core.len() {
        let mut trial = core.clone();
        trial.remove(i);
        match solver.solve_limited(&trial, step, None) {
            Status::Unsat => {
                let failed: Vec<Lit> = solver.failed_assumptions().to_vec();
                core = trial.into_iter().filter(|l| failed.contains(l)).collect();
                if core.is_empty() {
                    break;
                }
            }
            Status::Sat => {
                // the model leaves the rooms to stage 2: confirm they can be given out under
                // the rules still on, else this rule may not be needed after all
                let on = |o: Origin| trial.iter().any(|l| origin[l] == o);
                let (room, _) = m.decode(solver.model());
                if !rooms::matchable(p, &room, &|s| on(Origin::Homeroom(s)), &|s| on(Origin::Subject(s)), &|k| on(Origin::Lock(k)), &|t| on(Origin::Teacher(t))) {
                    minimal = false;
                }
                i += 1;
            }
            Status::Unknown => {
                minimal = false;
                i += 1;
            }
        }
    }
    let proof = prove(&m.cnf, &core, step);
    let mut rules: Vec<Origin> = core.iter().map(|l| origin[l]).collect();
    rules.sort();
    Answer::Conflict { rules, reason: None, minimal, proof }
}

/// DRAT proof that `cnf` with `units` true is unsatisfiable, replayed by `check_drat`.
pub fn prove(cnf: &Cnf, units: &[Lit], step: Limits) -> Option<Proof> {
    let mut f = cnf.clone();
    for &u in units {
        f.push(&[u]);
    }
    let mut s = solver();
    s.record_proof(DratFormat::Binary);
    f.load_into(&mut s);
    if s.solve_limited(&[], step, None) != Status::Unsat {
        return None;
    }
    let proof = s.take_proof()?;
    let verified = check_drat(&f, &proof.bytes).is_ok();
    Some(Proof { verified, lemmas: proof.added, bytes: proof.bytes.len() })
}

/// Clashes in plain words before any search: locks that break a rule on their own, slots
/// with more posts than teachers free, days with more posts than the daily and run limits
/// let the teachers take.
pub fn precheck(p: &Problem) -> Option<Answer> {
    if let Some(a) = lock_check(p) {
        return Some(a);
    }
    let nt = p.teachers.len();
    let teachers: Vec<usize> = (0..nt).filter(|&t| !p.teachers[t].parent).collect();
    let parents: Vec<usize> = (0..nt).filter(|&t| p.teachers[t].parent).collect();
    // a parent down for more duties than the slots they come in can give
    for &t in &parents {
        let can = p.parent_slots(t).len();
        if p.need(t) > can {
            return Some(conflict(
                vec![Origin::Teacher(t)],
                format!("학부모 {}은(는) {}번 맡기로 했는데, 오는 시간 가운데 맡을 수 있는 부감독 자리(자녀 반 고사실 말고)가 있는 때는 {can}번이에요", p.teachers[t].name, p.need(t)),
            ));
        }
    }
    for s in 0..p.slots.len() {
        let posts = p.posts(s);
        if posts == 0 {
            continue;
        }
        let away: Vec<usize> = teachers.iter().copied().filter(|&t| p.away(t, s)).collect();
        let subj: Vec<usize> = teachers.iter().copied().filter(|&t| !p.away(t, s) && (p.subject_blocks_slot(t, s) || !model_any_post(p, t, s))).collect();
        let free = teachers.len() - away.len() - subj.len();
        let assistant: usize = (0..p.rooms.len()).map(|r| p.room_need(s, r, Role::Assistant)).sum();
        // parents who come and may take a 부감독 post; those kept away by their own rule
        let come: Vec<usize> = parents.iter().copied().filter(|&t| !p.away(t, s) && p.parent_can(t, s)).collect();
        let kept: Vec<usize> = if assistant > 0 { parents.iter().copied().filter(|t| !come.contains(t)).collect() } else { Vec::new() };
        let mut why = Vec::new();
        if !away.is_empty() {
            why.push(format!("빠지는 선생님 {}명", away.len()));
        }
        if !subj.is_empty() {
            why.push(format!("자기 과목 시험이라 빠지는 선생님 {}명", subj.len()));
        }
        let why = if why.is_empty() { String::new() } else { format!(" ({})", why.join(", ")) };
        let mut rules = vec![Origin::Need(s)];
        rules.extend(away.iter().map(|&t| Origin::Teacher(t)));
        if !subj.is_empty() {
            rules.push(Origin::Subject(s));
        }
        if free + come.len() < posts {
            rules.extend(kept.iter().map(|&t| Origin::Teacher(t)));
            let who = if parents.is_empty() { format!("감독할 수 있는 선생님은 {free}명이에요") } else { format!("감독할 수 있는 사람은 선생님 {free}명과 학부모 {}명이에요", come.len()) };
            return Some(conflict(rules, format!("{}에는 감독 자리가 {posts}개인데 {who}{why}. 선생님을 더하거나 감독 자리를 줄여 주세요", p.slot_label(s))));
        }
        if !parents.is_empty() {
            // 정감독 and corridors are the teachers' alone
            let theirs = posts - assistant;
            if free < theirs {
                return Some(conflict(rules, format!("{}에는 정감독·복도 감독 자리가 {theirs}개인데 맡을 수 있는 선생님은 {free}명이에요{why}. 학부모는 부감독만 맡아요", p.slot_label(s))));
            }
            // parents who take every slot they come in, all of them in this one
            let all: Vec<usize> = come.iter().copied().filter(|&t| p.need(t) == p.parent_slots(t).len()).collect();
            if all.len() > assistant {
                return Some(conflict(
                    all.iter().map(|&t| Origin::Teacher(t)).collect(),
                    format!("{}에는 부감독 자리가 {assistant}개인데 그때 오는 학부모가 {}명이에요. 학부모가 오는 시간이나 맡을 횟수를 줄여 주세요", p.slot_label(s), all.len()),
                ));
            }
        }
        // a corridor no one may take (own subject by grade)
        for h in 0..p.halls.len() {
            let k = p.hall_need(s, h);
            if k == 0 {
                continue;
            }
            let ok = teachers.iter().filter(|&&t| p.can_work(t, s) && !p.subject_blocks_hall(t, s, h)).count();
            if ok < k {
                // those away then could have taken it: their days off are part of the clash
                let away: Vec<usize> = teachers.iter().copied().filter(|&t| p.away(t, s) && !p.subject_blocks_slot(t, s) && !p.subject_blocks_hall(t, s, h)).collect();
                let mut rules = vec![Origin::Need(s), Origin::Subject(s)];
                rules.extend(away.iter().map(|&t| Origin::Teacher(t)));
                let who = if away.is_empty() { "자기 과목 시험이 아닌 선생님이" } else { "자기 과목 시험이 아니면서 그 시간에 빠지지 않는 선생님이" };
                return Some(conflict(rules, format!("{} {}에는 {k}명이 필요한데, {who} {ok}명뿐이에요", p.slot_label(s), p.halls[h].name)));
            }
        }
        // the slot on its own: who may take which post (rooms kept from by subject, homeroom
        // or a child's class; a parent only as 부감독)
        if let Some(a) = slot_matching(p, s) {
            return Some(a);
        }
    }
    // days: posts against what the daily and run limits let everyone take
    for d in 0..p.days.len() {
        let ds = p.day_slots(d);
        let posts: usize = ds.iter().map(|&s| p.posts(s)).sum();
        let can: usize = (0..nt).map(|t| model::day_cap(p, t, &ds)).sum();
        if can < posts {
            let mut rules: Vec<Origin> = ds.iter().filter(|&&s| p.posts(s) > 0).map(|&s| Origin::Need(s)).collect();
            if p.max_day > 0 && p.max_day < ds.len() {
                rules.push(Origin::Daily(d));
            }
            if p.max_run > 0 && p.max_run < ds.len() {
                rules.push(Origin::Run(d));
            }
            for t in 0..nt {
                // a parent's own rule (when they come, how many, their child's class) bounds
                // what they take that day
                if p.teachers[t].parent || ds.iter().any(|&s| p.away(t, s)) {
                    rules.push(Origin::Teacher(t));
                }
            }
            if p.own_subject != SubjectRule::Off {
                for &s in &ds {
                    if (0..nt).any(|t| !p.away(t, s) && (p.subject_blocks_slot(t, s) || !model_any_post(p, t, s))) {
                        rules.push(Origin::Subject(s));
                    }
                }
            }
            let mut limits = Vec::new();
            if p.max_day > 0 {
                limits.push(format!("하루 최대 {}번", p.max_day));
            }
            if p.max_run > 0 {
                limits.push(format!("연속 최대 {}교시", p.max_run));
            }
            let lim = if limits.is_empty() { String::new() } else { format!("{}이면 ", limits.join(", ")) };
            let who = if parents.is_empty() { "선생님들이" } else { "선생님과 학부모가" };
            return Some(conflict(rules, format!("{}에는 감독 자리가 모두 {posts}개인데, {lim}{who} 그날 맡을 수 있는 감독은 모두 {can}번이에요", p.days[d].label)));
        }
    }
    None
}

/// A maximum matching of posts to people (Kuhn, after a greedy start): `adj[j]` lists the
/// people who may take post `j`; the post each person takes.
fn max_matching(adj: &[Vec<usize>], people: usize) -> Vec<Option<usize>> {
    let mut owner: Vec<Option<usize>> = vec![None; people];
    let mut open: Vec<usize> = Vec::new();
    for (j, a) in adj.iter().enumerate() {
        match a.iter().find(|&&i| owner[i].is_none()) {
            Some(&i) => owner[i] = Some(j),
            None => open.push(j),
        }
    }
    fn augment(j: usize, adj: &[Vec<usize>], owner: &mut [Option<usize>], seen: &mut [bool]) -> bool {
        for &i in &adj[j] {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            if owner[i].is_none_or(|k| augment(k, adj, owner, seen)) {
                owner[i] = Some(j);
                return true;
            }
        }
        false
    }
    for j in open {
        let mut seen = vec![false; people];
        augment(j, adj, &mut owner, &mut seen);
    }
    owner
}

/// With only `rules` holding (all but `lift`), every post of slot `s` can be filled: a
/// parent still takes 부감독 posts only, everything else any rule outside `rules` forbids is
/// allowed. Tells whether a clash of `slot_matching` is minimal.
fn fills_without(p: &Problem, s: usize, posts: &[(Place, Role)], rules: &[Origin], lift: Origin) -> bool {
    let on = |o: Origin| o != lift && rules.contains(&o);
    let nt = p.teachers.len();
    let ok = |t: usize, (place, role): (Place, Role)| {
        let x = &p.teachers[t];
        if x.parent && role != Role::Assistant {
            return false;
        }
        if on(Origin::Teacher(t)) && p.away(t, s) {
            return false;
        }
        if on(Origin::Subject(s)) {
            let blocked = p.subject_blocks_slot(t, s)
                || match place {
                    Place::Room(r) => p.subject_blocks_room(t, s, r),
                    Place::Hall(h) => p.subject_blocks_hall(t, s, h),
                };
            if blocked {
                return false;
            }
        }
        !matches!(place, Place::Room(r) if on(Origin::Homeroom(s)) && p.homeroom && !x.parent && p.is_homeroom(t, s, r))
    };
    let adj: Vec<Vec<usize>> = posts.iter().map(|&x| (0..nt).filter(|&t| ok(t, x)).collect()).collect();
    max_matching(&adj, nt).iter().flatten().count() == posts.len()
}

/// A slot whose posts cannot all be filled at once even taken alone: a maximum matching of
/// the people free then to the posts they may take, when a rule keeps someone from some
/// rooms (by grade the subject rule, the homeroom rule, a parent). Slots with locks are left
/// to the search.
fn slot_matching(p: &Problem, s: usize) -> Option<Answer> {
    let nt = p.teachers.len();
    let parents = p.has_parents();
    let homeroom = p.homeroom && (0..nt).any(|t| !p.teachers[t].parent && (0..p.rooms.len()).any(|r| p.room_size(s, r) > 0 && p.is_homeroom(t, s, r)));
    let subject = p.own_subject == SubjectRule::Grade;
    if !(parents || homeroom || subject) || p.locks.iter().any(|l| l.slot == s) {
        return None;
    }
    let mut posts: Vec<(Place, Role)> = Vec::new();
    for r in 0..p.rooms.len() {
        for k in 0..p.room_size(s, r) {
            posts.push((Place::Room(r), model::post_role(p, s, r, k)));
        }
    }
    for h in 0..p.halls.len() {
        for _ in 0..p.hall_need(s, h) {
            posts.push((Place::Hall(h), Role::Hall));
        }
    }
    let people: Vec<usize> = (0..nt).filter(|&t| p.can_work(t, s)).collect();
    let ok = |t: usize, (place, role): (Place, Role)| match place {
        Place::Room(r) => p.post_ok(t, s, r, role),
        Place::Hall(h) => !p.teachers[t].parent && !p.subject_blocks_hall(t, s, h),
    };
    let adj: Vec<Vec<usize>> = posts.iter().map(|&x| people.iter().enumerate().filter(|&(_, &t)| ok(t, x)).map(|(i, _)| i).collect()).collect();
    let owner = max_matching(&adj, people.len());
    let j0 = (0..posts.len()).find(|j| !owner.contains(&Some(*j)))?;
    // Hall's violator (König): the posts reached from an unfilled one by alternating paths,
    // and the people who may take them, one fewer
    let mut in_x = vec![false; posts.len()];
    let mut reach = vec![false; people.len()];
    let mut stack = vec![j0];
    in_x[j0] = true;
    while let Some(j) = stack.pop() {
        for &i in &adj[j] {
            if !reach[i] {
                reach[i] = true;
                if let Some(k) = owner[i] {
                    if !in_x[k] {
                        in_x[k] = true;
                        stack.push(k);
                    }
                }
            }
        }
    }
    let x: Vec<(Place, Role)> = (0..posts.len()).filter(|&j| in_x[j]).map(|j| posts[j]).collect();
    let can: usize = reach.iter().filter(|b| **b).count();
    // everyone else is kept from every post of the set: by being away, by a rule (one already
    // named if it can), or as a parent by the role
    let mut rules = vec![Origin::Need(s)];
    let mut away = 0;
    let mut role = false;
    for t in (0..nt).filter(|&t| !people.iter().zip(&reach).any(|(&u, &b)| u == t && b)) {
        for &(place, r) in &x {
            if p.teachers[t].parent && r != Role::Assistant {
                role = true;
                continue;
            }
            let mut why: Vec<Origin> = Vec::new();
            if p.subject_blocks_slot(t, s) || matches!(place, Place::Room(q) if p.subject_blocks_room(t, s, q)) || matches!(place, Place::Hall(h) if p.subject_blocks_hall(t, s, h)) {
                why.push(Origin::Subject(s));
            }
            if let Place::Room(q) = place {
                if p.teachers[t].parent && p.is_homeroom(t, s, q) {
                    why.push(Origin::Teacher(t));
                } else if p.homeroom && !p.teachers[t].parent && p.is_homeroom(t, s, q) {
                    why.push(Origin::Homeroom(s));
                }
            }
            if p.away(t, s) {
                why.push(Origin::Teacher(t));
            }
            if why.iter().any(|o| rules.contains(o)) || why.is_empty() {
                continue;
            }
            if p.away(t, s) && why.len() == 1 {
                away += 1;
            }
            rules.push(why[0]);
        }
    }
    let mut places: Vec<&str> = Vec::new();
    for &(place, _) in &x {
        let n = p.place_name(place);
        if !places.contains(&n) {
            places.push(n);
        }
    }
    let at = if places.len() <= 6 { places.join("·") } else { format!("{} 등 {}곳", places[..6].join("·"), places.len()) };
    let mut what = Vec::new();
    if away > 0 {
        what.push(format!("빠지는 선생님 {away}명"));
    }
    if rules.contains(&Origin::Subject(s)) {
        what.push("자기 과목 시험".to_string());
    }
    if rules.contains(&Origin::Homeroom(s)) {
        what.push("담임 반".to_string());
    }
    if rules.iter().any(|o| matches!(o, Origin::Teacher(t) if p.teachers[*t].parent)) {
        what.push("학부모의 자녀 반".to_string());
    }
    if role {
        what.push("학부모는 부감독만".to_string());
    }
    let why = if what.is_empty() { String::new() } else { format!(" ({})", what.join(", ")) };
    let who = if can == 0 { "맡을 수 있는 사람이 없어요".to_string() } else { format!("맡을 수 있는 사람이 {can}명뿐이에요") };
    let reason = format!("{} {at} 감독 {}자리를 {who}{why}. 선생님을 더하거나 감독 자리를 줄여 주세요", p.slot_label(s), x.len());
    // minimal when lifting any one of the rules fills the slot; a parent's own rule also
    // counts their duties over the week, so a clash naming one is not called minimal
    let minimal = !rules.iter().any(|o| matches!(o, Origin::Teacher(t) if p.teachers[*t].parent))
        && rules.iter().all(|&o| o == Origin::Need(s) || fills_without(p, s, &posts, &rules, o));
    let Answer::Conflict { rules, reason, proof, .. } = conflict(rules, reason) else { unreachable!() };
    Some(Answer::Conflict { rules, reason, minimal, proof })
}

fn model_any_post(p: &Problem, t: usize, s: usize) -> bool {
    model::any_post(p, t, s)
}

/// Locks that break a rule by themselves, or clash with each other.
fn lock_check(p: &Problem) -> Option<Answer> {
    for (i, l) in p.locks.iter().enumerate() {
        let who = &p.teachers[l.teacher].name;
        let at = format!("{} {}", p.slot_label(l.slot), p.place_name(l.place));
        let need = match l.place {
            Place::Room(r) => p.room_need(l.slot, r, l.role),
            Place::Hall(h) => p.hall_need(l.slot, h),
        };
        if need == 0 {
            let what = if l.role == Role::Assistant { "부감독 자리가 없어요" } else { "그 시간에 시험이 없어요" };
            return Some(conflict(vec![Origin::Lock(i)], format!("고정한 칸 {who} {at}: {what}")));
        }
        let parent = p.teachers[l.teacher].parent;
        if parent && l.role != Role::Assistant {
            return Some(conflict(vec![Origin::Lock(i)], format!("학부모 {who}은(는) 부감독만 맡는데 {at} {}(으)로 고정했어요", l.role.word())));
        }
        if parent && p.away(l.teacher, l.slot) {
            return Some(conflict(vec![Origin::Lock(i), Origin::Teacher(l.teacher)], format!("학부모 {who}은(는) {}에 오지 않는데 감독으로 고정했어요", p.slot_label(l.slot))));
        }
        if let (true, Place::Room(r)) = (parent, l.place) {
            if p.is_homeroom(l.teacher, l.slot, r) {
                let c = p.teachers[l.teacher].class.map(crate::text::class_name).unwrap_or_default();
                return Some(conflict(vec![Origin::Lock(i), Origin::Teacher(l.teacher)], format!("학부모 {who}의 자녀 반({c}) 학생이 {}에서 시험을 보는데 그 고사실 감독으로 고정했어요", p.rooms[r].name)));
            }
        }
        if p.away(l.teacher, l.slot) {
            return Some(conflict(vec![Origin::Lock(i), Origin::Teacher(l.teacher)], format!("{who} 선생님은 {}에 빠지는데 감독으로 고정했어요", p.slot_label(l.slot))));
        }
        let subj_block = p.subject_blocks_slot(l.teacher, l.slot)
            || match l.place {
                Place::Room(r) => p.subject_blocks_room(l.teacher, l.slot, r),
                Place::Hall(h) => p.subject_blocks_hall(l.teacher, l.slot, h),
            };
        if subj_block {
            return Some(conflict(
                vec![Origin::Lock(i), Origin::Subject(l.slot)],
                format!("{who} 선생님의 과목({}) 시험 시간인데 {at} 감독으로 고정했어요", p.own_exams(l.teacher, l.slot).join(", ")),
            ));
        }
        if let Place::Room(r) = l.place {
            if p.homeroom && !parent && p.is_homeroom(l.teacher, l.slot, r) {
                let words = match (p.use_of(l.slot, r), p.teachers[l.teacher].class) {
                    (Some(u), Some(c)) if u.classes.contains(&c) => format!("{who} 선생님 담임 반({}) 학생이 {}에서 시험을 보는데 그 고사실 감독으로 고정했어요", crate::text::class_name(c), p.rooms[r].name),
                    _ => format!("{who} 선생님은 {} 담임인데 그 고사실 감독으로 고정했어요", p.rooms[r].name),
                };
                return Some(conflict(vec![Origin::Lock(i), Origin::Homeroom(l.slot)], words));
            }
        }
        for (j, k) in p.locks.iter().enumerate().take(i) {
            if k.slot == l.slot && k.teacher == l.teacher {
                return Some(conflict(vec![Origin::Lock(j), Origin::Lock(i)], format!("{who} 선생님을 {}에 두 곳에 고정했어요", p.slot_label(l.slot))));
            }
        }
        let same: Vec<usize> = (0..=i).filter(|&j| p.locks[j].slot == l.slot && p.locks[j].place == l.place && p.locks[j].role == l.role).collect();
        if same.len() > need {
            return Some(conflict(same.iter().map(|&j| Origin::Lock(j)).collect(), format!("{at} {}는 {need}자리인데 {}명을 고정했어요", l.role.word(), same.len())));
        }
    }
    None
}
