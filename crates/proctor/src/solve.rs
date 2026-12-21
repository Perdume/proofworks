//! From a problem to an answer: counting checks in plain words first, then SAT with every
//! rule assumed, then (on failure) the smallest set of rules that cannot hold together with
//! a DRAT proof that they cannot, or (on success) MaxSAT for the fair shares and the room
//! matching of stage 2.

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
                let (bits, optimal, cost, lb, calls) = if m.soft.is_empty() { (first, None, 0, 0, 0) } else { optimise(p, &m, &first) };
                stats.sat_calls += calls;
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

/// MaxSAT over the soft clauses with every rule hard. Returns the model, whether it is
/// optimal, its cost, the lower bound and the SAT calls made.
fn optimise(p: &Problem, m: &Model, fallback: &[bool]) -> (Vec<bool>, Option<bool>, u64, u64, u64) {
    let mut w = Wcnf::new();
    w.hard = m.cnf.clone();
    for (s, _) in &m.selectors {
        w.hard.push(&[*s]);
    }
    for (c, wt) in &m.soft {
        w.add_soft(c, *wt);
    }
    // The terminate hook is polled about every 16 conflicts: a deterministic budget.
    let mut polls = 0u64;
    let polls_max = p.polls;
    let mut stop = || {
        polls += 1;
        polls > polls_max
    };
    let r = maxsat::solve(&w, &Options::default(), &mut Hooks { terminate: Some(&mut stop), improved: None });
    // Costs by the counts (Model::cost), not by the soft clauses: a model short of the
    // optimum can carry totalizer outputs that overstate its counts.
    let fb = m.cost(fallback);
    let (bits, cost) = match r.outcome {
        maxsat::Outcome::Optimum | maxsat::Outcome::Feasible if m.cost(&r.model) <= fb => {
            let c = m.cost(&r.model);
            (r.model, c)
        }
        _ => (fallback.to_vec(), fb),
    };
    let optimal = (r.outcome == maxsat::Outcome::Optimum && r.cost == Some(cost)) || cost <= r.lower_bound;
    (bits, Some(optimal), cost, r.lower_bound.min(cost), r.sat_calls)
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
                if !rooms::matchable(p, &room, &|s| on(Origin::Homeroom(s)), &|s| on(Origin::Subject(s)), &|k| on(Origin::Lock(k))) {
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
    for s in 0..p.slots.len() {
        let posts = p.posts(s);
        if posts == 0 {
            continue;
        }
        let away: Vec<usize> = (0..nt).filter(|&t| p.away(t, s)).collect();
        let subj: Vec<usize> = (0..nt).filter(|&t| !p.away(t, s) && (p.subject_blocks_slot(t, s) || !model_any_post(p, t, s))).collect();
        let free = nt - away.len() - subj.len();
        if free < posts {
            let mut rules = vec![Origin::Need(s)];
            rules.extend(away.iter().map(|&t| Origin::Teacher(t)));
            if !subj.is_empty() {
                rules.push(Origin::Subject(s));
            }
            let mut why = Vec::new();
            if !away.is_empty() {
                why.push(format!("빠지는 선생님 {}명", away.len()));
            }
            if !subj.is_empty() {
                why.push(format!("자기 과목 시험이라 빠지는 선생님 {}명", subj.len()));
            }
            let why = if why.is_empty() { String::new() } else { format!(" ({})", why.join(", ")) };
            return Some(conflict(
                rules,
                format!("{}에는 감독 자리가 {posts}개인데 감독할 수 있는 선생님은 {free}명이에요{why}. 선생님을 더하거나 감독 자리를 줄여 주세요", p.slot_label(s)),
            ));
        }
        // a corridor no one may take (own subject by grade)
        for h in 0..p.halls.len() {
            let k = p.hall_need(s, h);
            if k == 0 {
                continue;
            }
            let ok = (0..nt).filter(|&t| p.can_work(t, s) && !p.subject_blocks_hall(t, s, h)).count();
            if ok < k {
                // those away then could have taken it: their days off are part of the clash
                let away: Vec<usize> = (0..nt).filter(|&t| p.away(t, s) && !p.subject_blocks_slot(t, s) && !p.subject_blocks_hall(t, s, h)).collect();
                let mut rules = vec![Origin::Need(s), Origin::Subject(s)];
                rules.extend(away.iter().map(|&t| Origin::Teacher(t)));
                let who = if away.is_empty() { "자기 과목 시험이 아닌 선생님이" } else { "자기 과목 시험이 아니면서 그 시간에 빠지지 않는 선생님이" };
                return Some(conflict(rules, format!("{} {}에는 {k}명이 필요한데, {who} {ok}명뿐이에요", p.slot_label(s), p.halls[h].name)));
            }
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
                if ds.iter().any(|&s| p.away(t, s)) {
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
            return Some(conflict(
                rules,
                format!("{}에는 감독 자리가 모두 {posts}개인데, {lim}선생님들이 그날 맡을 수 있는 감독은 모두 {can}번이에요", p.days[d].label),
            ));
        }
    }
    None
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
            if p.homeroom && p.is_homeroom(l.teacher, l.slot, r) {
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
