//! From a problem to an answer: counting checks first, then SAT with every rule assumed,
//! then (on failure) the smallest set of rules that cannot hold together with a DRAT proof
//! that they cannot, or (on success) MaxSAT for the preferences.

use std::collections::BTreeMap;

use satkit::maxsat::{self, Hooks, Options};
use satkit::{Cnf, Config, DratFormat, Limits, Lit, Restarts, Solver, Status, Wcnf, check_drat};

use crate::check::Arrangement;
use crate::model::{self, Model, Origin};
use crate::problem::{Mode, Problem, Rule};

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

/// Search statistics (deterministic: the same problem and seed give the same numbers).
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
}

/// The answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Every hard rule holds.
    Placed {
        /// Who sits where, or who is in which group.
        arrangement: Arrangement,
        /// `Some(true)`: the preferences are met as well as possible; `Some(false)`: the
        /// best found within the work budget; `None`: there were no preferences.
        optimal: Option<bool>,
        /// Preference cost (weighted soft clauses broken) and its proven lower bound.
        cost: u64,
        /// Lower bound on the cost.
        lower_bound: u64,
    },
    /// These rules cannot all hold.
    Conflict {
        /// The clashing rules.
        rules: Vec<Origin>,
        /// Plain words for a counting clash (more students than seats, ...).
        reason: Option<String>,
        /// No rule can be dropped from `rules` and keep the clash (each was tested).
        minimal: bool,
        /// DRAT proof of the clash, checked.
        proof: Option<Proof>,
    },
    /// The work budget ran out before an answer.
    Unknown,
}

/// Solve `p`.
pub fn solve(p: &Problem) -> (Answer, Stats) {
    let mut stats = Stats::default();
    if let Some(a) = precheck(p) {
        return (a, stats);
    }
    let m = model::build(p);
    stats.vars = m.cnf.num_vars();
    stats.clauses = m.cnf.len();
    stats.soft = m.soft.len();
    let mut solver = solver();
    m.cnf.load_into(&mut solver);
    let sel: Vec<Lit> = m.selectors.iter().map(|s| s.0).collect();
    let budget = Limits { conflicts: Some(p.effort), propagations: None };
    let st = solver.solve_limited(&sel, budget, None);
    stats.sat_calls += 1;
    match st {
        Status::Unknown => {
            stats.conflicts = solver.stats().conflicts;
            (Answer::Unknown, stats)
        }
        Status::Unsat => {
            let a = explain(p, &m, &mut solver);
            stats.conflicts = solver.stats().conflicts;
            stats.sat_calls = solver.stats().solves;
            (a, stats)
        }
        Status::Sat => {
            stats.conflicts = solver.stats().conflicts;
            let first = solver.model().to_vec();
            let (model_bits, optimal, cost, lb, calls) = if m.soft.is_empty() {
                (first, None, 0, 0, 0)
            } else {
                optimise(p, &m, &first)
            };
            stats.sat_calls += calls;
            let arrangement = arrangement(p, &m, &model_bits);
            (Answer::Placed { arrangement, optimal, cost, lower_bound: lb }, stats)
        }
    }
}

fn arrangement(p: &Problem, m: &Model, bits: &[bool]) -> Arrangement {
    let slot = model::slots_of(m, bits);
    match p.mode {
        Mode::Seats => Arrangement { seats: slot.iter().map(|&j| m.seats.get(j).copied().unwrap_or((usize::MAX, usize::MAX))).collect(), groups: Vec::new() },
        Mode::Groups => Arrangement { seats: Vec::new(), groups: slot },
    }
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
    // The terminate hook is polled about every 16 conflicts: a deterministic budget. The
    // best arrangement usually comes within the first few hundred polls; proving it best
    // can take far longer (counting arguments), so the optimisation gets 1/256 of the
    // effort: about 0.7 s native, 1 s in the browser, at the default effort.
    let polls_max = (p.effort / 256).max(64);
    let mut polls = 0u64;
    let mut stop = || {
        polls += 1;
        polls > polls_max
    };
    let r = maxsat::solve(&w, &Options::default(), &mut Hooks { terminate: Some(&mut stop), improved: None });
    match r.outcome {
        maxsat::Outcome::Optimum | maxsat::Outcome::Feasible => {
            let cost = r.cost.unwrap_or(0);
            (r.model, Some(r.outcome == maxsat::Outcome::Optimum), cost, r.lower_bound, r.sat_calls)
        }
        // No better answer in the budget (or never: the hard part was satisfiable): keep
        // the arrangement the SAT phase found, and say it was not optimised.
        _ => {
            let cost = w.cost(fallback).unwrap_or(0);
            (fallback.to_vec(), Some(false), cost, r.lower_bound, r.sat_calls)
        }
    }
}

/// The SAT solver, with Luby restarts. Glucose restarts (satkit's default) can go a
/// hundred thousand conflicts without one on these models: a class of 12 in 46 seats
/// with no rule at all took 102,741 conflicts and 0 restarts, against 101 conflicts with
/// Luby (`research/seatplan/README.md`).
fn solver() -> Solver {
    Solver::with_config(Config { restarts: Restarts::Luby, ..Config::default() })
}

/// On UNSAT: shrink the failed selectors to a set where every member is needed, and prove
/// that set unsatisfiable with a DRAT proof checked by satkit's checker.
fn explain(p: &Problem, m: &Model, solver: &mut Solver) -> Answer {
    let origin: BTreeMap<Lit, Origin> = m.selectors.iter().copied().collect();
    let mut core: Vec<Lit> = solver.failed_assumptions().to_vec();
    if core.is_empty() {
        // The base constraints alone (cannot happen after the counting checks).
        return Answer::Conflict { rules: Vec::new(), reason: Some("학생 수와 자리(모둠) 수가 맞지 않아요".into()), minimal: true, proof: None };
    }
    // Try dropping the rules the teacher did not type first (unused seats at the back,
    // previous pairs), so the explanation is in their own rules when it can be.
    core.sort_by_key(|l| match origin[l] {
        Origin::Fill => 0,
        Origin::Previous(_) => 1,
        Origin::Rule(i) => 2 + i,
    });
    let step = Limits { conflicts: Some((p.effort / 4).max(1_000)), propagations: None };
    let mut minimal = true;
    let mut i = 0;
    while i < core.len() {
        let mut trial = core.clone();
        trial.remove(i);
        match solver.solve_limited(&trial, step, None) {
            Status::Unsat => {
                let failed: Vec<Lit> = solver.failed_assumptions().to_vec();
                // keep the order of `trial`, restricted to what failed
                core = trial.into_iter().filter(|l| failed.contains(l)).collect();
                if core.is_empty() {
                    break;
                }
            }
            Status::Sat => i += 1,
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

/// Counting clashes a SAT solver is slow to prove (pigeonhole): more students than seats,
/// and (Hall's condition) a set of students whose allowed seats are fewer than they are,
/// or more students named for a group than it holds.
fn precheck(p: &Problem) -> Option<Answer> {
    let n = p.students.len();
    match p.mode {
        Mode::Seats => {
            let seats = p.layout.seats();
            if seats.len() < n {
                return Some(Answer::Conflict {
                    rules: Vec::new(),
                    reason: Some(format!("학생은 {n}명인데 쓸 수 있는 자리는 {}개예요. 줄이나 칸을 늘리거나 빈자리를 줄여 주세요", seats.len())),
                    minimal: true,
                    proof: None,
                });
            }
            // allowed seats per student from Front and Seat rules
            let mut restricted: Vec<Vec<usize>> = vec![Vec::new(); n];
            for (k, r) in p.rules.iter().enumerate() {
                match *r {
                    Rule::Front { student, .. } | Rule::Seat { student, .. } => restricted[student].push(k),
                    _ => {}
                }
            }
            let allowed: Vec<Vec<usize>> = (0..n)
                .map(|s| {
                    (0..seats.len())
                        .filter(|&j| {
                            let (r, c) = seats[j];
                            restricted[s].iter().all(|&k| match p.rules[k] {
                                Rule::Front { rows, .. } => r < rows,
                                Rule::Seat { row, col, .. } => (row, col) == (r, c),
                                _ => true,
                            })
                        })
                        .collect()
                })
                .collect();
            let (size, owner) = matching(&allowed, seats.len());
            if size == n {
                return fill_check(p, &seats, &allowed, &restricted);
            }
            // König: students reachable from an unmatched student by alternating paths
            // have fewer allowed seats than they are.
            let free = (0..n).find(|s| !owner.contains(&Some(*s)))?;
            let mut in_z = vec![false; n];
            let mut seat_seen = vec![false; seats.len()];
            let mut stack = vec![free];
            in_z[free] = true;
            while let Some(s) = stack.pop() {
                for &j in &allowed[s] {
                    if !seat_seen[j] {
                        seat_seen[j] = true;
                        if let Some(t) = owner[j] {
                            if !in_z[t] {
                                in_z[t] = true;
                                stack.push(t);
                            }
                        }
                    }
                }
            }
            let z: Vec<usize> = (0..n).filter(|&s| in_z[s]).collect();
            let room = seat_seen.iter().filter(|b| **b).count();
            let mut rules: Vec<Origin> = z.iter().flat_map(|&s| restricted[s].iter().map(|&k| Origin::Rule(k))).collect();
            rules.sort();
            rules.dedup();
            let names: Vec<String> = z.iter().map(|&s| p.who(s)).collect();
            Some(Answer::Conflict {
                rules,
                reason: Some(format!("{}({}명)이 앉을 수 있는 자리가 {}개뿐이에요", names.join(", "), z.len(), room)),
                minimal: false,
                proof: None,
            })
        }
        Mode::Groups => {
            for (g, &size) in p.group_sizes.iter().enumerate() {
                // one rule per student (a student named twice for the same group counts once)
                let mut named: Vec<usize> = Vec::new();
                let mut who: Vec<usize> = Vec::new();
                for (k, r) in p.rules.iter().enumerate() {
                    if let Rule::Group { student, group } = *r {
                        if group == g && !who.contains(&student) {
                            who.push(student);
                            named.push(k);
                        }
                    }
                }
                if named.len() > size {
                    return Some(Answer::Conflict {
                        rules: named.iter().map(|&k| Origin::Rule(k)).collect(),
                        reason: Some(format!("{}모둠은 {}명인데 {}명을 넣으라고 했어요", g + 1, size, named.len())),
                        minimal: false,
                        proof: None,
                    });
                }
            }
            None
        }
    }
}

/// With "unused seats at the back", every seat in front of the back zone must be taken.
/// The students can all be seated (checked before) and, by Mendelsohn–Dulmage, both sides
/// can be covered at once exactly when the front seats can be covered on their own: a
/// matching from those seats to the students who may sit there.
fn fill_check(p: &Problem, seats: &[(usize, usize)], allowed: &[Vec<usize>], restricted: &[Vec<usize>]) -> Option<Answer> {
    let n = p.students.len();
    let spare = seats.len() - n;
    if !p.fill_front || spare == 0 {
        return None;
    }
    let mut zone = 0;
    let mut first = p.layout.rows;
    while zone < spare && first > 0 {
        first -= 1;
        zone += seats.iter().filter(|s| s.0 == first).count();
    }
    let must: Vec<usize> = (0..seats.len()).filter(|&j| seats[j].0 < first).collect();
    if must.is_empty() {
        return None;
    }
    // seat -> students who may sit there
    let takers: Vec<Vec<usize>> = must.iter().map(|&j| (0..n).filter(|&s| allowed[s].contains(&j)).collect()).collect();
    let (size, owner) = matching(&takers, n);
    if size == must.len() {
        return None;
    }
    // König from an uncovered front seat: the seats reachable have fewer takers than seats.
    let free = (0..must.len()).find(|&k| !owner.contains(&Some(k)))?;
    let mut in_y = vec![false; must.len()];
    let mut seen = vec![false; n];
    let mut stack = vec![free];
    in_y[free] = true;
    while let Some(k) = stack.pop() {
        for &s in &takers[k] {
            if !seen[s] {
                seen[s] = true;
                if let Some(t) = owner[s] {
                    if !in_y[t] {
                        in_y[t] = true;
                        stack.push(t);
                    }
                }
            }
        }
    }
    let y = in_y.iter().filter(|b| **b).count();
    let takers_n = seen.iter().filter(|b| **b).count();
    // the students kept out of those seats by their own rules
    let mut rules: Vec<Origin> = vec![Origin::Fill];
    for s in (0..n).filter(|&s| !seen[s]) {
        rules.extend(restricted[s].iter().map(|&k| Origin::Rule(k)));
    }
    rules.sort();
    rules.dedup();
    Some(Answer::Conflict {
        rules,
        reason: Some(format!(
            "빈자리를 뒤쪽에 두면 앞쪽 {}줄의 자리 {}개를 모두 채워야 하는데, 정해 둔 자리·줄 때문에 그 가운데 {}개 자리에 앉을 수 있는 학생이 {}명뿐이에요",
            first, must.len(), y, takers_n
        )),
        minimal: false,
        proof: None,
    })
}

/// Maximum bipartite matching (augmenting paths): returns its size and the owner of each
/// seat.
fn matching(allowed: &[Vec<usize>], seats: usize) -> (usize, Vec<Option<usize>>) {
    let mut owner: Vec<Option<usize>> = vec![None; seats];
    let mut size = 0;
    for s in 0..allowed.len() {
        let mut seen = vec![false; seats];
        if augment(s, allowed, &mut owner, &mut seen) {
            size += 1;
        }
    }
    (size, owner)
}

fn augment(s: usize, allowed: &[Vec<usize>], owner: &mut [Option<usize>], seen: &mut [bool]) -> bool {
    for &j in &allowed[s] {
        if seen[j] {
            continue;
        }
        seen[j] = true;
        if owner[j].is_none_or(|t| augment(t, allowed, owner, seen)) {
            owner[j] = Some(s);
            return true;
        }
    }
    false
}
