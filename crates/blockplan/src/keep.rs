//! 수강 정정 뒤 다시 짜기: after the registration changed, a plan that keeps as much of the
//! earlier plan as the choices left out allow, and what moved.
//!
//! Two plans are weighed ([`solve_keeping`]). One keeps every earlier place that still
//! fits ([`Earlier::plan`] mends the earlier plan where the settings no longer allow it)
//! and puts the other choices (new students, changed choices, students of a closed
//! section) where they leave out the fewest: MaxSAT with those places fixed. The other
//! leaves out the fewest choices the search finds ([`solve`] from the mended earlier
//! plan), then moves as few earlier choices as it can: MaxSAT holding the left-out
//! choices to that many, with a soft clause for each earlier place and each section's
//! teacher, the first plan's places tried first. When moving fewer costs more left out,
//! the plan that leaves out fewer is shown first only when it moves at most
//! [`STAY_WORTH`] more choices for each; the other is offered beside it. In each plan the
//! students of a course's sections in one block are split so the most stay in the section
//! they were in (by teacher when the sections have teachers, else in order), the sections
//! in the earlier order so their labels ("물리학 2반") stay where the blocks allow.
//!
//! [`make_room`] lets a course whose number of sections the settings leave to the engine
//! keep the sections it had when fewer students now chose it. [`compare`] tells each
//! choice's fate.
//!
//! On a made-up school of 240 after 정정 (12 students fewer, 12 more, 8 with a choice
//! changed), solving afresh moves 926 of the 1,132 earlier choices to another block;
//! keeping moves 5 (see the tests).

use blockmodel::json::Value;
use blockmodel::{Decoder, Model, Plan, Report, Rule, Section, check, decode, encode};
use satkit::encode::Totalizer;
use satkit::maxsat::{self, Algorithm, Hooks, Options, Outcome};

use crate::export::labels;
use crate::solve::{SolveOptions, Solved, Status, pins_plan, solve};

/// A section of the earlier plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarlierSection {
    /// Course (index into the model).
    pub course: usize,
    /// Block (index into the model).
    pub block: usize,
    /// Teacher, as the earlier plan named them.
    pub teacher: Option<String>,
    /// Its label in the earlier plan ("물리학 2반").
    pub label: String,
}

/// An earlier plan read onto the current model by names: what of it still applies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Earlier {
    /// Its sections whose course and block the model has.
    pub sections: Vec<EarlierSection>,
    /// For each student and choice of the model, the earlier section they sat in (index
    /// into `sections`), if any.
    pub at: Vec<Vec<Option<usize>>>,
}

impl Earlier {
    /// Choices the earlier plan placed that the model still has.
    pub fn placed(&self) -> usize {
        self.at.iter().flatten().filter(|x| x.is_some()).count()
    }

    /// The earlier plan on the model, a start for [`solve`]: every choice it did not place
    /// left out, and mended where the settings no longer allow it. A section in a block its
    /// course may no longer use (or none of its teachers comes to), more sections than a
    /// course may have (in all, or in one block: no more than its teachers who come then) or
    /// a block has rooms for (classrooms, or special rooms its courses share), and fewer
    /// students than the smallest size allows close, the smallest first; students over the
    /// largest size are left out. The search places them again.
    pub fn plan(&self, m: &Model) -> Plan {
        let n = self.sections.len();
        let sec = &self.sections;
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (s, a) in self.at.iter().enumerate() {
            for &k in a.iter().flatten() {
                members[k].push(s);
            }
        }
        let staffed = m.staffed_blocks();
        let q = m.qualified();
        // sections a course may have in a block: per_block, and no more than its teachers then
        let per_block = |c: usize, b: usize| -> usize {
            let p = m.courses[c].per_block as usize;
            if q[c].is_empty() { p } else { p.min(q[c].iter().filter(|&&t| m.teachers[t].blocks.contains(&b)).count()) }
        };
        let mut open: Vec<bool> = sec.iter().map(|x| staffed[x.course].contains(&x.block)).collect();
        let count = |open: &[bool], f: &dyn Fn(usize) -> bool| (0..n).filter(|&k| open[k] && f(k)).count();
        let close = |open: &mut [bool], members: &[Vec<usize>], f: &dyn Fn(usize) -> bool| {
            if let Some(k) = (0..n).filter(|&k| open[k] && f(k)).min_by_key(|&k| members[k].len()) {
                open[k] = false;
            }
        };
        for (c, course) in m.courses.iter().enumerate() {
            for &b in &course.blocks {
                let here = |k: usize| sec[k].course == c && sec[k].block == b;
                while count(&open, &here) > per_block(c, b) {
                    close(&mut open, &members, &here);
                }
            }
            let of = |k: usize| sec[k].course == c;
            while count(&open, &of) > course.max_sections as usize {
                close(&mut open, &members, &of);
            }
        }
        for (b, block) in m.blocks.iter().enumerate() {
            let Some(rooms) = block.rooms else { continue };
            let at = |k: usize| sec[k].block == b;
            while count(&open, &at) > rooms as usize {
                close(&mut open, &members, &at);
            }
        }
        for r in &m.rules {
            let Rule::Rooms { courses, rooms, .. } = r else { continue };
            for b in 0..m.blocks.len() {
                let at = |k: usize| sec[k].block == b && courses.contains(&sec[k].course);
                while count(&open, &at) > *rooms as usize {
                    close(&mut open, &members, &at);
                }
            }
        }
        for (c, course) in m.courses.iter().enumerate() {
            for &b in &course.blocks {
                let here = |k: usize| sec[k].course == c && sec[k].block == b;
                loop {
                    let ks: Vec<usize> = (0..n).filter(|&k| open[k] && here(k)).collect();
                    let total: usize = ks.iter().map(|&k| members[k].len()).sum();
                    if ks.is_empty() || total >= course.min as usize * ks.len() {
                        if let Some(max) = course.max {
                            let mut over = total.saturating_sub(max as usize * ks.len());
                            while over > 0 {
                                let Some(&k) = ks.iter().max_by_key(|&&k| members[k].len()) else { break };
                                members[k].pop();
                                over -= 1;
                            }
                        }
                        break;
                    }
                    close(&mut open, &members, &here);
                }
            }
        }
        let mut placed: Vec<Vec<bool>> = m.students.iter().map(|s| vec![false; s.courses.len()]).collect();
        let mut sections = Vec::new();
        for (k, x) in sec.iter().enumerate() {
            if !open[k] {
                continue;
            }
            for &s in &members[k] {
                if let Some(i) = m.students[s].courses.iter().position(|&c| c == x.course) {
                    placed[s][i] = true;
                }
            }
            let students = core::mem::take(&mut members[k]);
            sections.push(Section { course: x.course, block: x.block, teacher: None, students });
        }
        let mut dropped = Vec::new();
        for (s, st) in m.students.iter().enumerate() {
            for (i, &c) in st.courses.iter().enumerate() {
                if !placed[s][i] {
                    dropped.push((s, c));
                }
            }
        }
        Plan { sections, dropped }
    }
}

/// Read `v`, a plan as the page and the CLI write it (sections with `course`, `block`,
/// `teacher` and `students` by name), or a 편성 파일 holding one under `plan`, onto `m`.
/// Sections of a course or block the model lacks, and students it lacks or who no longer
/// chose the course, are passed over.
pub fn earlier(m: &Model, v: &Value) -> Earlier {
    let v = match (v.get("sections"), v.get("plan")) {
        (None, Some(p)) => p,
        _ => v,
    };
    let str_of = |x: Option<&Value>| match x {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    };
    let mut e = Earlier { sections: Vec::new(), at: m.students.iter().map(|s| vec![None; s.courses.len()]).collect() };
    let mut members: Vec<Vec<usize>> = Vec::new();
    if let Some(Value::Arr(list)) = v.get("sections") {
        for x in list {
            let course = str_of(x.get("course")).and_then(|c| m.course_index(&c));
            let block = str_of(x.get("block")).and_then(|b| m.block_index(&b));
            let (Some(course), Some(block)) = (course, block) else { continue };
            let k = e.sections.len();
            e.sections.push(EarlierSection { course, block, teacher: str_of(x.get("teacher")), label: String::new() });
            let mut here = Vec::new();
            if let Some(Value::Arr(ids)) = x.get("students") {
                for id in ids {
                    let Some(s) = str_of(Some(id)).and_then(|id| m.student_index(&id)) else { continue };
                    let Some(i) = m.students[s].courses.iter().position(|&c| c == course) else { continue };
                    if e.at[s][i].is_none() {
                        e.at[s][i] = Some(k);
                        here.push(s);
                    }
                }
            }
            members.push(here);
        }
    }
    let plan = Plan {
        sections: e
            .sections
            .iter()
            .zip(members)
            .map(|(x, students)| Section { course: x.course, block: x.block, teacher: None, students })
            .collect(),
        dropped: Vec::new(),
    };
    for (x, l) in e.sections.iter_mut().zip(labels(m, &plan)) {
        x.label = l;
    }
    e
}

/// For each course of a project's JSON, whether its settings leave the number of sections
/// (`sections`) and the most in one block (`per_block`) to the engine; for [`make_room`].
pub fn free_sections(project: &Value) -> (Vec<bool>, Vec<bool>) {
    let (mut free, mut free_block) = (Vec::new(), Vec::new());
    if let Some(Value::Arr(list)) = project.get("courses") {
        for c in list {
            let unset = |k: &str| matches!(c.get(k), None | Some(Value::Null));
            free.push(unset("sections"));
            free_block.push(unset("per_block"));
        }
    }
    (free, free_block)
}

/// Let each course whose number of sections the settings leave to the engine (`free[c]`:
/// no `sections` in the project) have as many as the earlier plan gave it, when fewer
/// students now chose it than those sections were for; `free_block[c]` likewise for the
/// most in one block (`per_block`). Returns the courses raised, each with the most the
/// settings gave.
pub fn make_room(m: &mut Model, e: &Earlier, free: &[bool], free_block: &[bool]) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    for (c, course) in m.courses.iter_mut().enumerate() {
        if !free.get(c).copied().unwrap_or(false) {
            continue;
        }
        let had = e.sections.iter().filter(|x| x.course == c && course.blocks.contains(&x.block)).count() as u32;
        if had > course.max_sections {
            out.push((c, course.max_sections));
            course.max_sections = had;
            if free_block.get(c).copied().unwrap_or(false) {
                course.per_block = had;
            }
        }
    }
    out
}

/// How a choice the earlier plan placed, or the plan places now, fares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Same block, same section.
    Same,
    /// Same block, another section of the course.
    Section,
    /// Another block.
    Block,
    /// Placed before, left out now.
    Left,
    /// Placed now, not before (a new choice, or one left out before).
    Placed,
}

impl Fate {
    /// Short code: `same`, `section`, `block`, `left`, `placed`.
    pub fn code(self) -> &'static str {
        match self {
            Fate::Same => "same",
            Fate::Section => "section",
            Fate::Block => "block",
            Fate::Left => "left",
            Fate::Placed => "placed",
        }
    }

    /// In words, for the page, the CLI and the sheet.
    pub fn words(self) -> &'static str {
        match self {
            Fate::Same => "그대로",
            Fate::Section => "같은 블록 다른 반",
            Fate::Block => "블록이 바뀜",
            Fate::Left => "빠짐 (조정)",
            Fate::Placed => "새로 넣음",
        }
    }
}

/// A choice whose place changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Student (index into the model).
    pub student: usize,
    /// Course (index into the model).
    pub course: usize,
    /// What happened.
    pub fate: Fate,
    /// The earlier section (index into [`Earlier::sections`]).
    pub from: Option<usize>,
    /// The section now (index into the plan's sections).
    pub to: Option<usize>,
}

/// A plan beside the earlier one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// The choices the earlier plan placed (that the model still has), by fate: the same
    /// section, another section in the same block, another block, left out.
    pub counts: [usize; 4],
    /// Choices placed now that were not before.
    pub placed: usize,
    /// Every choice whose place changed, student by student.
    pub changes: Vec<Change>,
    /// Earlier sections that go on in the same block under another label: (earlier
    /// section, section now).
    pub renamed: Vec<(usize, usize)>,
}

impl Comparison {
    /// Students with a choice in another section, another block, or left out.
    pub fn moved_students(&self) -> usize {
        let mut s: Vec<usize> = self.changes.iter().filter(|c| c.fate != Fate::Placed).map(|c| c.student).collect();
        s.dedup();
        s.len()
    }
}

/// A plan kept close to an earlier one.
#[derive(Clone, Debug)]
pub struct Kept {
    /// The search and the plan shown first (see [`solve_keeping`]).
    pub solved: Solved,
    /// That plan beside the earlier one.
    pub cmp: Comparison,
    /// The other of the two plans the search weighs, when neither is better on both
    /// counts: it leaves out fewer choices and moves more, or the other way round.
    pub other: Option<Other>,
    /// Whether the plan shown first is the one that keeps the earlier places.
    pub stays: bool,
}

/// A plan beside the earlier one.
#[derive(Clone, Debug)]
pub struct Other {
    /// The plan.
    pub plan: Plan,
    /// Its check.
    pub report: Report,
    /// The plan beside the earlier one.
    pub cmp: Comparison,
}

/// Solve `m` keeping the most of `e`; `now` and `progress` as for [`solve`] (`progress`
/// hears of the search for the fewest left out only).
///
/// Two plans are weighed. One keeps every earlier place [`Earlier::plan`] keeps and puts
/// the other choices where they leave out the fewest (15% of the time or the polls); the
/// other leaves out the fewest choices the search finds (45%) and then moves as few
/// earlier choices as it can (40%, trying the first plan's places first). When one is no
/// worse on both counts it is the answer. Otherwise the one that leaves out fewer is shown
/// first when it moves at most [`STAY_WORTH`] more choices for each choice fewer left out,
/// and the one that moves fewer otherwise; the other is [`Kept::other`].
pub fn solve_keeping(
    m: &Model,
    e: &Earlier,
    opts: &SolveOptions,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(u64, &Plan),
) -> Result<Kept, String> {
    let t0 = now();
    let total = opts.seconds.max(0.1) * 1000.0;
    let polls = |n: u64| opts.polls.map(|p| p * n / 20);
    let start = e.plan(m);
    let finish = |m: &Model, p: Plan| {
        let (plan, report) = sections_kept(m, e, p);
        let cmp = compare(m, e, &plan);
        Other { plan, report, cmp }
    };
    let stay = if m.allow_drop {
        let stop = Stop { polls: polls(3), end: t0 + total * 0.15 };
        near(m, e, &start, None, Aim::Stay, stop, now).map(|p| finish(m, p))
    } else {
        None
    };
    let left = (t0 + total - now()).max(0.0) / 1000.0;
    let first = SolveOptions { seconds: left * 0.53, polls: polls(9), start: Some(start) };
    let mut solved = solve(m, &first, now, progress)?;
    let fewest = solved.plan.take().map(|plan| {
        let sm = &solved.model;
        let guide = stay.as_ref().map(|s| &s.plan);
        let stop = Stop { polls: polls(8), end: t0 + total };
        let p = near(sm, e, &plan, guide, Aim::Keep, stop, now).unwrap_or(plan);
        finish(sm, p)
    });
    let (shown, other, stays) = match (fewest, stay) {
        (Some(a), s) => choose(a, s),
        (None, Some(s)) => (s, None, true),
        (None, None) => {
            solved.elapsed_ms = now() - t0;
            return Ok(Kept { solved, cmp: Comparison::default(), other: None, stays: false });
        }
    };
    if stays && solved.cost.is_some_and(|c| shown.report.cost > c) {
        solved.status = Status::Best;
    }
    solved.cost = Some(shown.report.cost);
    solved.plan = Some(shown.plan);
    solved.report = Some(shown.report);
    solved.elapsed_ms = now() - t0;
    Ok(Kept { solved, cmp: shown.cmp, other, stays })
}

/// The plan to show first of `a` (the fewest left out) and `s` (the earlier places kept),
/// the other when neither is better on both counts, and whether the first is `s`.
fn choose(a: Other, s: Option<Other>) -> (Other, Option<Other>, bool) {
    let Some(s) = s else { return (a, None, false) };
    let key = |x: &Other| (x.report.cost, moved(&x.cmp) as u64);
    let ((da, ma), (ds, ms)) = (key(&a), key(&s));
    if ds <= da && ms <= ma {
        return (s, None, true);
    }
    if da <= ds && ma <= ms {
        return (a, None, false);
    }
    // one leaves out fewer, the other moves fewer
    let a_fewer = da < ds;
    let (fewer_left, fewer_moved) = if a_fewer { (a, s) } else { (s, a) };
    let ((d1, m1), (d2, m2)) = (key(&fewer_left), key(&fewer_moved));
    if m1 - m2 <= STAY_WORTH * (d2 - d1) {
        (fewer_left, Some(fewer_moved), !a_fewer)
    } else {
        (fewer_moved, Some(fewer_left), a_fewer)
    }
}

/// Moved choices worth one choice fewer left out, at most: the plan that leaves out fewer
/// is shown first when it moves no more than this many more for each (leaving a student's
/// choice out weighs more than moving a few).
pub const STAY_WORTH: u64 = 5;

/// Earlier choices placed elsewhere: another section, another block, or left out.
pub fn moved(c: &Comparison) -> usize {
    c.counts[1] + c.counts[2] + c.counts[3]
}

/// `plan` with each block's sections split by [`keep_sections`] when the checker agrees,
/// and its check.
fn sections_kept(m: &Model, e: &Earlier, plan: Plan) -> (Plan, Report) {
    let mut split = plan.clone();
    keep_sections(m, e, &mut split);
    let fine = |p: &Plan| check(m, p).ok().filter(|r| r.feasible());
    match (fine(&split), fine(&plan)) {
        (Some(r), Some(q)) if r.cost <= q.cost => (split, r),
        (_, Some(q)) => (plan, q),
        (Some(r), None) => (split, r),
        (None, None) => {
            let r = check(m, &plan).unwrap_or_default();
            (plan, r)
        }
    }
}

/// What the second search aims at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Aim {
    /// No more left out than the plan it starts from, then the most of the earlier plan.
    Keep,
    /// The places of the plan it starts from stay; the fewest left out, and the most of
    /// the rest of the earlier plan, weighed alike.
    Stay,
}

/// When a search ends: after `polls` polls when given, else at `end` (ms, as `now`).
#[derive(Clone, Copy)]
struct Stop {
    polls: Option<u64>,
    end: f64,
}

/// A plan of `m` from `from` (its first answer) that keeps as many choices in their
/// earlier block, and teachers in theirs, as the search finds, as `aim` weighs it against
/// the left-out choices; none when the search fails.
fn near(
    m: &Model,
    e: &Earlier,
    from: &Plan,
    guide: Option<&Plan>,
    aim: Aim,
    until: Stop,
    now: &mut dyn FnMut() -> f64,
) -> Option<Plan> {
    let before = check(m, from).ok()?;
    let (w, dec) = encode(m).ok()?;
    let mut sub = satkit::Wcnf::new();
    sub.hard.reserve_vars(w.num_vars);
    for c in w.hard.iter() {
        sub.add_hard(&satkit::lits(c));
    }
    // `guide`'s values are the first each variable tries (they need not fit what is
    // added below)
    let guided = guide.map(|g| answer_of(&sub, m, &dec, g)).filter(|h| !h.is_empty());
    let weight = match aim {
        Aim::Keep => {
            // no more left out than the plan
            let drops: Vec<satkit::Lit> = m
                .students
                .iter()
                .enumerate()
                .flat_map(|(s, st)| (0..st.courses.len()).map(move |i| (s, i)))
                .filter_map(|(s, i)| dec.drop_var(s, i))
                .filter_map(satkit::Lit::from_dimacs)
                .collect();
            if !drops.is_empty() {
                let cap = before.cost as usize;
                let mut t = Totalizer::new(&mut sub, &drops, cap + 1, false);
                if let Some(l) = t.at_most(&mut sub, cap) {
                    sub.add_hard(&[l]);
                }
            }
            1
        }
        Aim::Stay => {
            // the places of `from` stay; each left-out choice weighs 1
            for sec in &from.sections {
                for &s in &sec.students {
                    let i = m.students.get(s).and_then(|st| st.courses.iter().position(|&c| c == sec.course));
                    if let Some(v) = i.and_then(|i| dec.take_var(s, i, sec.block)) {
                        sub.add_hard(&satkit::lits(&[v]));
                    }
                }
            }
            for (wt, c) in w.soft_iter() {
                sub.add_soft(&satkit::lits(c), wt);
            }
            1
        }
    };
    // a soft clause for each earlier place and teacher
    let mut keeps = 0;
    for (s, st) in m.students.iter().enumerate() {
        for i in 0..st.courses.len() {
            let Some(k) = e.at[s][i] else { continue };
            if let Some(v) = dec.take_var(s, i, e.sections[k].block) {
                sub.add_soft(&satkit::lits(&[v]), weight);
                keeps += 1;
            }
        }
    }
    for x in &e.sections {
        let t = x.teacher.as_deref().and_then(|t| m.teachers.iter().position(|y| y.id == t));
        if let Some(v) = t.and_then(|t| dec.teach_var(t, x.course, x.block)) {
            sub.add_soft(&satkit::lits(&[v]), weight);
            keeps += 1;
        }
    }
    if keeps == 0 {
        return None;
    }
    // else `from` as the first answer
    let hint = guided.unwrap_or_else(|| answer_of(&sub, m, &dec, from));
    let mut count = 0u64;
    let mut stop = || {
        count += 1;
        match until.polls {
            Some(b) => count >= b,
            None => now() >= until.end,
        }
    };
    let o = Options { algorithm: Algorithm::Linear, hint, ..Options::default() };
    let r = maxsat::solve(&sub, &o, &mut Hooks { terminate: Some(&mut stop), improved: None });
    if !matches!(r.outcome, Outcome::Optimum | Outcome::Feasible) {
        return None;
    }
    let bits: Vec<bool> = r.model.iter().take(w.num_vars as usize).copied().collect();
    let p = decode(&dec, &bits).ok()?;
    let rep = check(m, &p).ok()?;
    (rep.feasible() && (aim == Aim::Stay || rep.cost <= before.cost)).then_some(p)
}

/// The values of `plan` on `w`: its pins, the counters filled in by a short search; empty
/// when they do not fit.
fn answer_of(w: &satkit::Wcnf, m: &Model, dec: &Decoder, plan: &Plan) -> Vec<bool> {
    let mut pinned = w.clone();
    for p in pins_plan(m, dec, plan) {
        pinned.add_hard(&satkit::lits(&[p]));
    }
    let mut n = 0u64;
    let mut stop = || {
        n += 1;
        n >= 200
    };
    let o = Options { algorithm: Algorithm::Linear, ..Options::default() };
    let r = maxsat::solve(&pinned, &o, &mut Hooks { terminate: Some(&mut stop), improved: None });
    match r.outcome {
        Outcome::Optimum | Outcome::Feasible => r.model,
        _ => Vec::new(),
    }
}

/// For each section of the plan, the earlier section of the same course and block it goes
/// on from: by teacher when both name one, else in order.
fn pairs(m: &Model, e: &Earlier, plan: &Plan) -> Vec<Option<usize>> {
    let mut out = vec![None; plan.sections.len()];
    let mut taken = vec![false; e.sections.len()];
    let name = |t: Option<usize>| t.and_then(|t| m.teachers.get(t)).map(|t| t.id.as_str());
    for by_teacher in [true, false] {
        for (j, sec) in plan.sections.iter().enumerate() {
            let t = name(sec.teacher);
            if out[j].is_some() || (by_teacher && t.is_none()) {
                continue;
            }
            let found = (0..e.sections.len()).find(|&k| {
                let x = &e.sections[k];
                !taken[k]
                    && x.course == sec.course
                    && x.block == sec.block
                    && (!by_teacher || x.teacher.as_deref() == t)
            });
            if let Some(k) = found {
                taken[k] = true;
                out[j] = Some(k);
            }
        }
    }
    out
}

/// Split the students of each course's sections in a block so the most stay in the section
/// that goes on from their earlier one, sizes within the course's limits, and order those
/// sections as the earlier ones were.
fn keep_sections(m: &Model, e: &Earlier, plan: &mut Plan) {
    let pair = pairs(m, e, plan);
    let mut done = vec![false; plan.sections.len()];
    for j0 in 0..plan.sections.len() {
        if done[j0] {
            continue;
        }
        let (c, b) = (plan.sections[j0].course, plan.sections[j0].block);
        let idx: Vec<usize> = (j0..plan.sections.len())
            .filter(|&j| plan.sections[j].course == c && plan.sections[j].block == b)
            .collect();
        for &j in &idx {
            done[j] = true;
        }
        if idx.len() < 2 {
            continue;
        }
        let course = &m.courses[c];
        let (lo, hi) = (course.min as usize, course.max.map_or(usize::MAX, |x| x as usize));
        let all: Vec<usize> = idx.iter().flat_map(|&j| plan.sections[j].students.iter().copied()).collect();
        // the section (position in `idx`) that goes on from the student's earlier one
        let want = |s: usize| -> Option<usize> {
            let i = m.students[s].courses.iter().position(|&x| x == c)?;
            let k = e.at[s][i]?;
            idx.iter().position(|&j| pair[j] == Some(k))
        };
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); idx.len()];
        let mut pool = Vec::new();
        for &s in &all {
            match want(s) {
                Some(g) if groups[g].len() < hi => groups[g].push(s),
                _ => pool.push(s),
            }
        }
        for s in pool {
            let Some(g) = (0..groups.len()).filter(|&g| groups[g].len() < hi).min_by_key(|&g| groups[g].len()) else {
                return; // the plan seated them all, so there is room
            };
            groups[g].push(s);
        }
        // a section under the smallest size takes students from the largest, those away
        // from their earlier section first
        while let Some(g) = (0..groups.len()).find(|&g| groups[g].len() < lo) {
            let Some(d) = (0..groups.len()).filter(|&d| groups[d].len() > lo).max_by_key(|&d| groups[d].len()) else {
                return;
            };
            let at = groups[d].iter().rposition(|&s| want(s) != Some(d)).unwrap_or(groups[d].len() - 1);
            let s = groups[d].remove(at);
            groups[g].push(s);
        }
        let mut secs: Vec<(Option<usize>, Section)> = idx
            .iter()
            .zip(groups)
            .map(|(&j, mut students)| {
                students.sort_unstable();
                let x = &plan.sections[j];
                (pair[j], Section { course: c, block: b, teacher: x.teacher, students })
            })
            .collect();
        secs.sort_by_key(|(k, _)| k.unwrap_or(usize::MAX));
        for (&j, (_, x)) in idx.iter().zip(secs) {
            plan.sections[j] = x;
        }
    }
}

/// The plan beside the earlier one: each choice's fate, counted, and the changed ones.
pub fn compare(m: &Model, e: &Earlier, plan: &Plan) -> Comparison {
    let pair = pairs(m, e, plan);
    let mut now: Vec<Vec<Option<usize>>> = m.students.iter().map(|s| vec![None; s.courses.len()]).collect();
    for (j, sec) in plan.sections.iter().enumerate() {
        for &s in &sec.students {
            if let Some(i) = m.students.get(s).and_then(|st| st.courses.iter().position(|&c| c == sec.course)) {
                now[s][i].get_or_insert(j);
            }
        }
    }
    let mut out = Comparison::default();
    for (s, st) in m.students.iter().enumerate() {
        for (i, &c) in st.courses.iter().enumerate() {
            let (from, to) = (e.at.get(s).and_then(|a| a.get(i)).copied().flatten(), now[s][i]);
            let fate = match (from, to) {
                (Some(k), Some(j)) if pair[j] == Some(k) => Fate::Same,
                (Some(k), Some(j)) if e.sections[k].block == plan.sections[j].block => Fate::Section,
                (Some(_), Some(_)) => Fate::Block,
                (Some(_), None) => Fate::Left,
                (None, Some(_)) => Fate::Placed,
                (None, None) => continue,
            };
            match fate {
                Fate::Same => out.counts[0] += 1,
                Fate::Section => out.counts[1] += 1,
                Fate::Block => out.counts[2] += 1,
                Fate::Left => out.counts[3] += 1,
                Fate::Placed => out.placed += 1,
            }
            if fate != Fate::Same {
                out.changes.push(Change { student: s, course: c, fate, from, to });
            }
        }
    }
    let label = labels(m, plan);
    out.renamed = (0..plan.sections.len())
        .filter_map(|j| pair[j].map(|k| (k, j)))
        .filter(|&(k, j)| e.sections[k].label != label[j])
        .collect();
    out
}
