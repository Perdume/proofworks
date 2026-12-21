//! What one change of the settings would buy (바꿔 보기): one more section of a course, one
//! more student in each of its sections, or one more classroom in a block, each tried alone.
//!
//! The changes are picked from the plan on screen: a course with choices left out whose
//! sections are all open (one more section) or full (one more student each), a block whose
//! classrooms are all in use where such a course may go (one more room). The settings as
//! they are get the same search time first, from the plan on screen, and each change is
//! solved from the best plan of the unchanged settings found so far, so a change is credited
//! only with what it adds to searching longer: a plan that does not use its change is a plan
//! of the unchanged settings, and becomes their best plan when it leaves out fewer.
//!
//! A change is made to the project's JSON the way the page makes it when the school takes
//! it, so a change's plan is a plan of exactly the project the page then has. Each change
//! only loosens the settings (a course's sections stay as many as before when one more
//! student each would lower the count worked out from its takers), so the plan it starts
//! from still fits and no change leaves out more choices than the unchanged settings.

use blockmodel::json::{self, Value};
use blockmodel::model::MAX_NUMBER;
use blockmodel::{Model, Plan, check};

use crate::explain::Load;
use crate::solve::{SolveOptions, Status, solve};

/// A change to try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// One more section of a course: at most `from + 1` in all; with `room`, one more
    /// classroom in that block too (block, its rooms now), where the new section can meet.
    Section {
        /// Course index.
        course: usize,
        /// Its most sections now.
        from: u32,
        /// A block whose classrooms are all in use and where the new section would help the
        /// most left-out choices, with its classrooms now.
        room: Option<(usize, u32)>,
    },
    /// One more student in each section of a course: sections of up to `from + 1`.
    Seat {
        /// Course index.
        course: usize,
        /// Its largest section now.
        from: u32,
    },
    /// One more classroom in a block.
    Room {
        /// Block index.
        block: usize,
        /// Its classrooms now.
        from: u32,
    },
}

impl Change {
    /// What it asks of the school, least first: a bigger class, a room, a section (a
    /// teacher's hours), a section with its room.
    pub fn rank(self) -> u8 {
        match self {
            Change::Seat { .. } => 0,
            Change::Room { .. } => 1,
            Change::Section { room: None, .. } => 2,
            Change::Section { room: Some(_), .. } => 3,
        }
    }

    /// Short code: `"seat"`, `"room"`, `"section"` or `"section_room"`.
    pub fn code(self) -> &'static str {
        match self {
            Change::Seat { .. } => "seat",
            Change::Room { .. } => "room",
            Change::Section { room: None, .. } => "section",
            Change::Section { room: Some(_), .. } => "section_room",
        }
    }

    /// For people: "화학 반 하나 더 (1개 → 2개)".
    pub fn words(self, m: &Model) -> String {
        match self {
            Change::Section { course, from, room } => {
                let mut w = format!("{} 반 하나 더 ({from}개 → {}개)", m.courses[course].id, from + 1);
                if let Some((b, r)) = room {
                    w.push_str(&format!(", {} 블록 교실도 하나 더 ({r}개 → {}개)", m.blocks[b].id, r + 1));
                }
                w
            }
            Change::Seat { course, from } => {
                format!("{} 반 정원 한 명 더 ({from}명 → {}명)", m.courses[course].id, from + 1)
            }
            Change::Room { block, from } => {
                format!("{} 블록 교실 하나 더 ({from}개 → {}개)", m.blocks[block].id, from + 1)
            }
        }
    }
}

/// Fields set on one course or block of the project JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// `"courses"` or `"blocks"`.
    pub list: &'static str,
    /// The course's or block's id.
    pub id: String,
    /// The fields and their new values.
    pub set: Vec<(String, Value)>,
}

/// A change as the page makes it: fields set on courses and blocks of the project JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// What to set where, in order.
    pub parts: Vec<Part>,
}

impl Edit {
    /// As JSON: `[{"course": id, "set": {...}}, {"block": id, "set": {...}}]`.
    pub fn to_value(&self) -> Value {
        Value::Arr(
            self.parts
                .iter()
                .map(|p| {
                    let key = if p.list == "courses" { "course" } else { "block" };
                    json::obj([(key, json::s(&p.id)), ("set", Value::Obj(p.set.clone()))])
                })
                .collect(),
        )
    }
}

/// `project` with the edit made; a course or block written as a bare name becomes an
/// object with its `id`. An id the list does not have changes nothing.
pub fn apply(project: &Value, e: &Edit) -> Value {
    let mut v = project.clone();
    for part in &e.parts {
        set(&mut v, part);
    }
    v
}

fn set(v: &mut Value, part: &Part) {
    let Value::Obj(fields) = v else { return };
    let Some((_, Value::Arr(items))) = fields.iter_mut().find(|(k, _)| k == part.list) else { return };
    for item in items.iter_mut() {
        let id = match &*item {
            Value::Str(s) => s.clone(),
            Value::Obj(_) => match item.get("id") {
                Some(Value::Str(s)) => s.clone(),
                _ => continue,
            },
            _ => continue,
        };
        if id != part.id {
            continue;
        }
        if let Value::Str(s) = &*item {
            *item = json::obj([("id", json::s(s))]);
        }
        if let Value::Obj(f) = item {
            for (key, val) in &part.set {
                match f.iter_mut().find(|(k, _)| k == key) {
                    Some(slot) => slot.1 = val.clone(),
                    None => f.push((key.clone(), val.clone())),
                }
            }
        }
        return;
    }
}

fn sections(lo: u32, hi: u32) -> Value {
    json::obj([("min", json::int(lo)), ("max", json::int(hi))])
}

/// The edit that makes `ch` in `project` (the JSON of `m`), and the settings it gives.
pub fn edit(project: &Value, m: &Model, ch: Change) -> Result<(Edit, Model), String> {
    let read = |e: &Edit| Model::from_value(&apply(project, e)).map_err(|x| x.to_string());
    let course = |c: usize, set: Vec<(String, Value)>| Part { list: "courses", id: m.courses[c].id.clone(), set };
    let block = |b: usize, r: u32| Part {
        list: "blocks",
        id: m.blocks[b].id.clone(),
        set: vec![(String::from("rooms"), json::int(r))],
    };
    match ch {
        Change::Section { course: c, from, room } => {
            let cm = &m.courses[c];
            let mut parts = vec![course(c, vec![(String::from("sections"), sections(cm.min_sections, from + 1))])];
            if let Some((b, r)) = room {
                parts.push(block(b, r + 1));
            }
            let e = Edit { parts };
            let changed = read(&e)?;
            Ok((e, changed))
        }
        Change::Seat { course: c, from } => {
            let cm = &m.courses[c];
            let mut set = vec![(String::from("max"), json::int(from + 1))];
            let mut e = Edit { parts: vec![course(c, set.clone())] };
            let mut changed = read(&e)?;
            // Bigger sections would lower the count worked out from the takers: keep it.
            let now = &changed.courses[c];
            if now.max_sections != cm.max_sections || now.min_sections != cm.min_sections {
                set.push((String::from("sections"), sections(cm.min_sections, cm.max_sections)));
                e = Edit { parts: vec![course(c, set)] };
                changed = read(&e)?;
            }
            Ok((e, changed))
        }
        Change::Room { block: b, from } => {
            let e = Edit { parts: vec![block(b, from + 1)] };
            let changed = read(&e)?;
            Ok((e, changed))
        }
    }
}

/// The changes worth trying for `plan`, at most `limit`, those that may help the most
/// left-out choices first (ties: least asked of the school first):
/// - one more section of a course with choices left out whose sections are all open, when
///   it may open sections at all (its takers fill its smallest section and its count is
///   not 0); with one more classroom in the block where the most of its left-out students
///   are free, when that block's classrooms are all in use;
/// - one more student in each section of such a course when one of its sections is full;
/// - one more classroom in a block whose rooms are all in use, where a course with choices
///   left out may go.
pub fn candidates(m: &Model, plan: &Plan, limit: usize) -> Vec<Change> {
    let (nc, nb) = (m.courses.len(), m.blocks.len());
    let load = Load::new(m, plan);
    let chosen = m.chosen_counts();
    let mut left: Vec<Vec<usize>> = vec![Vec::new(); nc];
    for &(s, c) in &plan.dropped {
        if s < m.students.len() && c < nc {
            left[c].push(s);
        }
    }
    let here: Vec<u32> = (0..nb).map(|b| (0..nc).map(|c| load.k[c][b]).sum()).collect();
    let full = |b: usize| m.blocks[b].rooms.filter(|&r| here[b] >= r && r < MAX_NUMBER);
    let mut out: Vec<(usize, usize, Change)> = Vec::new(); // (choices it may help, order, change)
    for c in 0..nc {
        if left[c].is_empty() {
            continue;
        }
        let cm = &m.courses[c];
        let open: u32 = load.k[c].iter().sum();
        if cm.max_sections > 0 && chosen[c] >= cm.min && open >= cm.max_sections && cm.max_sections < MAX_NUMBER {
            // Where the new section would meet: the block where most of the left-out are free
            // (and the course may have one more section; the per-block count follows the
            // total when they were equal).
            let per = if cm.per_block >= cm.max_sections { cm.max_sections + 1 } else { cm.per_block };
            let free = |b: usize| left[c].iter().filter(|&&s| load.at[s][b].is_none()).count();
            let spot = cm
                .blocks
                .iter()
                .copied()
                .filter(|&b| load.k[c][b] < per && free(b) > 0)
                .max_by(|&x, &y| free(x).cmp(&free(y)).then(y.cmp(&x)));
            let room = spot.and_then(|b| full(b).map(|r| (b, r)));
            out.push((left[c].len(), out.len(), Change::Section { course: c, from: cm.max_sections, room }));
        }
        if let Some(mx) = cm.max {
            let packed = (0..nb).any(|b| load.k[c][b] > 0 && load.n[c][b] >= load.k[c][b] * mx);
            if packed && mx < MAX_NUMBER {
                out.push((left[c].len(), out.len(), Change::Seat { course: c, from: mx }));
            }
        }
    }
    for b in 0..nb {
        let Some(rooms) = full(b) else { continue };
        let may: usize = (0..nc).filter(|&c| m.courses[c].blocks.contains(&b)).map(|c| left[c].len()).sum();
        if may > 0 {
            out.push((may, out.len(), Change::Room { block: b, from: rooms }));
        }
    }
    out.sort_by(|x, y| y.0.cmp(&x.0).then(x.2.rank().cmp(&y.2.rank())).then(x.1.cmp(&y.1)));
    out.truncate(limit);
    out.into_iter().map(|x| x.2).collect()
}

/// One change tried.
#[derive(Clone, Debug)]
pub struct Trial {
    /// The change.
    pub change: Change,
    /// How the page makes it.
    pub edit: Edit,
    /// The settings with the change.
    pub model: Model,
    /// How the search ended.
    pub status: Status,
    /// Choices its plan leaves out (`None`: no plan found).
    pub cost: Option<u64>,
    /// Its plan.
    pub plan: Option<Plan>,
    /// Whether the plan needs the change; one that does not is a plan of the unchanged
    /// settings.
    pub used: bool,
}

/// What the changes buy.
#[derive(Clone, Debug)]
pub struct WhatIf {
    /// Choices the plan on screen leaves out.
    pub before: u64,
    /// The best plan of the unchanged settings: the plan on screen, or one found on the way
    /// that leaves out fewer.
    pub same: Plan,
    /// Choices it leaves out.
    pub same_cost: u64,
    /// The changes, in the order tried.
    pub trials: Vec<Trial>,
}

impl WhatIf {
    /// How many fewer choices the change leaves out than the unchanged settings' best plan.
    pub fn gain(&self, t: &Trial) -> u64 {
        if !t.used {
            return 0;
        }
        t.cost.map_or(0, |c| self.same_cost.saturating_sub(c))
    }

    /// The changes that help, most first (ties: least asked of the school, then the order
    /// tried).
    pub fn ranked(&self) -> Vec<&Trial> {
        let mut v: Vec<(usize, &Trial)> = self.trials.iter().enumerate().collect();
        v.sort_by(|(i, x), (j, y)| {
            self.gain(y).cmp(&self.gain(x)).then(x.change.rank().cmp(&y.change.rank())).then(i.cmp(j))
        });
        v.into_iter().map(|(_, t)| t).collect()
    }
}

/// Word after each search of [`what_if`]: searches done, searches in all, the unchanged
/// settings' best count so far, and the change tried (none for their own search).
pub type Heard<'a> = dyn FnMut(usize, usize, u64, Option<&Trial>) + 'a;

fn loosened(m: &Model) -> Model {
    let mut j = m.clone();
    j.allow_drop = true;
    j
}

/// Try `changes` one at a time. `project` is the JSON of `m`, `plan` a plan of it that keeps
/// every rule (left-out choices allowed); each search gets `opts` (its `start` is set here).
/// `done` hears after each search: searches done, searches in all, the unchanged settings'
/// best count so far, and the change tried (none for the first search, of the unchanged
/// settings).
pub fn what_if(
    project: &Value,
    m: &Model,
    plan: &Plan,
    changes: &[Change],
    opts: &SolveOptions,
    now: &mut dyn FnMut() -> f64,
    done: &mut Heard<'_>,
) -> Result<WhatIf, String> {
    let judged = loosened(m);
    let r = check(&judged, plan).map_err(|e| e.to_string())?;
    if !r.feasible() {
        return Err(String::from("지금 편성이 꼭 지킬 조건을 어겨요. 다시 짠 뒤에 바꿔 보세요"));
    }
    if r.cost == 0 {
        // Nothing left out: nothing to buy.
        return Ok(WhatIf { before: 0, same: plan.clone(), same_cost: 0, trials: Vec::new() });
    }
    let of = changes.len() + 1;
    let (mut same, mut same_cost) = (plan.clone(), r.cost);
    let from = |p: &Plan| SolveOptions { start: Some(p.clone()), ..opts.clone() };
    let s = solve(&judged, &from(&same), now, &mut |_, _| {})?;
    if let (Some(p), Some(c)) = (s.plan, s.cost) {
        if c < same_cost {
            (same, same_cost) = (p, c);
        }
    }
    done(1, of, same_cost, None);
    let mut trials = Vec::with_capacity(changes.len());
    for (i, &ch) in changes.iter().enumerate() {
        let (e, changed) = edit(project, m, ch)?;
        let s = solve(&loosened(&changed), &from(&same), now, &mut |_, _| {})?;
        let used = s.plan.as_ref().is_some_and(|p| !check(&judged, p).is_ok_and(|r| r.feasible()));
        if !used {
            if let (Some(p), Some(c)) = (&s.plan, s.cost) {
                if c < same_cost {
                    (same, same_cost) = (p.clone(), c);
                }
            }
        }
        let t = Trial { change: ch, edit: e, model: changed, status: s.status, cost: s.cost, plan: s.plan, used };
        done(i + 2, of, same_cost, Some(&t));
        trials.push(t);
    }
    // A plan found for one change may fit another's settings (a section with its room whose
    // plan uses only the room is a plan of that room alone), and the unchanged settings'
    // best fits them all: each change keeps the best plan that fits it.
    let mut found: Vec<(u64, Plan)> =
        trials.iter().filter_map(|t| Some((t.cost?, t.plan.clone()?))).chain([(same_cost, same.clone())]).collect();
    found.sort_by_key(|f| f.0);
    for t in &mut trials {
        let lt = loosened(&t.model);
        if let Some((c, p)) =
            found.iter().find(|(c, p)| t.cost.is_none_or(|tc| *c < tc) && check(&lt, p).is_ok_and(|r| r.feasible()))
        {
            (t.cost, t.plan) = (Some(*c), Some(p.clone()));
            t.used = !check(&judged, p).is_ok_and(|r| r.feasible());
        }
    }
    Ok(WhatIf { before: r.cost, same, same_cost, trials })
}

/// What the change does in the trial's plan, in a few words: how many sections the course
/// has and where ("화학 반 3개(A 블록, C 블록 2개)"), how many sections take one more
/// student, how many sections meet in the block. A plan that does not need its change:
/// [`NO_BETTER`].
pub fn effect(t: &Trial) -> String {
    let Some(plan) = &t.plan else { return String::from("시간 안에 편성을 찾지 못했어요") };
    if !t.used {
        return String::from(NO_BETTER);
    }
    let m = &t.model;
    let in_block =
        |b: usize| format!("{} 블록 반 {}개", m.blocks[b].id, plan.sections.iter().filter(|s| s.block == b).count());
    match t.change {
        Change::Section { course, from, room } => {
            let mut at: Vec<usize> = plan.sections.iter().filter(|s| s.course == course).map(|s| s.block).collect();
            at.sort_unstable();
            let mut words: Vec<String> = Vec::new();
            let mut i = 0;
            while i < at.len() {
                let k = at[i..].iter().take_while(|&&b| b == at[i]).count();
                let b = &m.blocks[at[i]].id;
                words.push(if k == 1 { format!("{b} 블록") } else { format!("{b} 블록 {k}개") });
                i += k;
            }
            let name = &m.courses[course].id;
            let room_used = room.filter(|&(b, r)| plan.sections.iter().filter(|s| s.block == b).count() > r as usize);
            let sections = format!("{name} 반 {}개({})", at.len(), words.join(", "));
            match room_used {
                Some((b, _)) if at.len() > from as usize => format!("{sections}, {}", in_block(b)),
                Some((b, _)) => format!("{}({name} 반은 그대로 {}개)", in_block(b), at.len()),
                None => sections,
            }
        }
        Change::Seat { course, from } => {
            let k = plan.sections.iter().filter(|s| s.course == course && s.students.len() > from as usize).count();
            format!("{}명인 {} 반 {k}개", from + 1, m.courses[course].id)
        }
        Change::Room { block, .. } => in_block(block),
    }
}

/// What a change that does not leave out fewer says.
pub const NO_BETTER: &str = "이 바꿈으로 조정을 더 줄이는 편성은 찾지 못했어요";
