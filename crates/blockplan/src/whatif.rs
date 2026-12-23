//! What one change of the settings would buy (바꿔 보기): one more section of a course, one
//! more student in each of its sections, one more classroom in a block, one more of the
//! special rooms some courses share (a lab), or, where a course's teachers are listed and
//! none of them could teach one more section where its left-out students are free, one more
//! section for one of them, one of them coming to that block too (a part-time teacher on one
//! more day) or one more teacher of the course; each tried alone.
//!
//! The changes are picked from the plan on screen: a course with choices left out whose
//! sections are all open (one more section, with the room and the teacher it needs) or full
//! (one more student each), or that may open more but has no teacher for them (one more
//! teacher, or a teacher's section), a block whose classrooms are all in use where such a
//! course may go (one more room), special rooms all in use in a block where such a course
//! may go (one more of them). The settings as
//! they are get the same search time first, from the plan on screen, and each change is
//! solved from the best plan of the unchanged settings found so far, so a change is credited
//! only with what it adds to searching longer: a plan that does not use its change is a plan
//! of the unchanged settings, and becomes their best plan when it leaves out fewer. A plan's
//! teachers are its own to choose, so a plan whose sections the unchanged teachers can teach
//! ([`restaff`]) does not use a change of teachers. A change whose plan does not need the
//! classroom or the teacher it came with is shown without it ([`barer`]).
//!
//! A change is made to the project's JSON the way the page makes it when the school takes
//! it, so a change's plan is a plan of exactly the project the page then has. Each change
//! only loosens the settings (a course's sections stay as many as before when one more
//! student each would lower the count worked out from its takers), so the plan it starts
//! from still fits and no change leaves out more choices than the unchanged settings.

use blockmodel::json::{self, Value};
use blockmodel::model::{MAX_NUMBER, MAX_TEACHERS};
use blockmodel::{Model, Plan, Rule, check};

use crate::explain::Load;
use crate::solve::{SolveOptions, Status, solve};

/// Who teaches one more section of a course when none of its teachers can (each teaches a
/// section in the block where it would meet, or has as many as they may).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Staff {
    /// One of its teachers, free in that block, teaching one more section than they may now.
    More {
        /// Teacher index.
        teacher: usize,
        /// Their most sections now.
        from: u32,
    },
    /// One more teacher of the course (`새 교사(화학)`), for one section.
    New {
        /// The course's teachers now.
        from: u32,
    },
    /// One of its teachers who does not come to that block now (a part-time teacher on
    /// other days), with a section to spare, coming to it too.
    Come {
        /// Teacher index.
        teacher: usize,
        /// The block.
        block: usize,
    },
}

impl Staff {
    /// "김교사 맡는 반 하나 더 (4개 → 5개)", "화학 교사 한 명 더 (1명 → 2명)", "박강사 C
    /// 블록에도 수업 (A, B → A, B, C)"; `also`: after another change ("맡는 반도", "교사도").
    fn words(self, m: &Model, course: usize, also: bool) -> String {
        let too = if also { "도" } else { "" };
        match self {
            Staff::More { teacher, from } => {
                format!("{} 맡는 반{too} 하나 더 ({from}개 → {}개)", m.teachers[teacher].id, from + 1)
            }
            Staff::New { from } => format!("{} 교사{too} 한 명 더 ({from}명 → {}명)", m.courses[course].id, from + 1),
            Staff::Come { teacher, block } => {
                // the same words on the settings before the change and after it
                let t = &m.teachers[teacher];
                let before: Vec<usize> = t.blocks.iter().copied().filter(|&b| b != block).collect();
                let names = |l: &[usize]| l.iter().map(|&b| m.blocks[b].id.as_str()).collect::<Vec<_>>().join(", ");
                let after = comes_to(&before, block);
                format!("{} {} 블록에도 수업 ({} → {})", t.id, m.blocks[block].id, names(&before), names(&after))
            }
        }
    }
}

/// A change to try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// One more section of a course: at most `from + 1` in all; with `room`, one more
    /// classroom in that block too (block, its rooms now), where the new section can meet;
    /// with `staff`, the teacher it needs there.
    Section {
        /// Course index.
        course: usize,
        /// Its most sections now.
        from: u32,
        /// A block whose classrooms are all in use and where the new section would help the
        /// most left-out choices, with its classrooms now.
        room: Option<(usize, u32)>,
        /// Who teaches it when none of the course's teachers can in that block.
        staff: Option<Staff>,
    },
    /// A teacher for a course that may open more sections but has no teacher for one where
    /// its left-out students are free; with `room`, one more classroom in that block too.
    Teacher {
        /// Course index.
        course: usize,
        /// Who.
        staff: Staff,
        /// That block, with its classrooms now, when they are all in use.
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
    /// One more of the special rooms a `rooms` rule's courses share (in every block).
    Lab {
        /// Rule index.
        rule: usize,
        /// Its rooms now.
        from: u32,
    },
}

impl Change {
    /// What it asks of the school, least first: a bigger class (0), a room (1), a section, a
    /// teacher's section more (a teacher's hours) or a teacher's day more (2), a new teacher
    /// (3); a section adds what it comes with (a room 1, a teacher's section or day 1, a new
    /// teacher 2), as does a teacher its room.
    pub fn rank(self) -> u8 {
        let room = |r: Option<(usize, u32)>| u8::from(r.is_some());
        let staff = |s: Staff| match s {
            Staff::More { .. } | Staff::Come { .. } => 1,
            Staff::New { .. } => 2,
        };
        match self {
            Change::Seat { .. } => 0,
            Change::Room { .. } | Change::Lab { .. } => 1,
            Change::Section { room: r, staff: s, .. } => 2 + room(r) + s.map_or(0, staff),
            Change::Teacher { staff: s, room: r, .. } => 1 + staff(s) + room(r),
        }
    }

    /// Short code: the kind, then what it comes with: `"seat"`, `"room"`, `"section"`,
    /// `"section_room"`, `"section_load"` (a teacher's section more), `"section_teacher"` (a
    /// new teacher), `"section_come"` (a teacher's day more), `"section_room_load"`,
    /// `"section_room_teacher"`, `"section_room_come"`, `"load"`, `"teacher"`, `"come"`,
    /// `"load_room"`, `"teacher_room"`, `"come_room"` or `"lab"`.
    pub fn code(self) -> &'static str {
        use Staff::{Come, More, New};
        match self {
            Change::Seat { .. } => "seat",
            Change::Room { .. } => "room",
            Change::Lab { .. } => "lab",
            Change::Section { room: None, staff: None, .. } => "section",
            Change::Section { room: Some(_), staff: None, .. } => "section_room",
            Change::Section { room: None, staff: Some(More { .. }), .. } => "section_load",
            Change::Section { room: None, staff: Some(New { .. }), .. } => "section_teacher",
            Change::Section { room: None, staff: Some(Come { .. }), .. } => "section_come",
            Change::Section { room: Some(_), staff: Some(More { .. }), .. } => "section_room_load",
            Change::Section { room: Some(_), staff: Some(New { .. }), .. } => "section_room_teacher",
            Change::Section { room: Some(_), staff: Some(Come { .. }), .. } => "section_room_come",
            Change::Teacher { staff: More { .. }, room: None, .. } => "load",
            Change::Teacher { staff: New { .. }, room: None, .. } => "teacher",
            Change::Teacher { staff: Come { .. }, room: None, .. } => "come",
            Change::Teacher { staff: More { .. }, room: Some(_), .. } => "load_room",
            Change::Teacher { staff: New { .. }, room: Some(_), .. } => "teacher_room",
            Change::Teacher { staff: Come { .. }, room: Some(_), .. } => "come_room",
        }
    }

    /// For people: "화학 반 하나 더 (1개 → 2개)".
    pub fn words(self, m: &Model) -> String {
        let room = |w: &mut String, room: Option<(usize, u32)>| {
            if let Some((b, r)) = room {
                w.push_str(&format!(", {} 블록 교실도 하나 더 ({r}개 → {}개)", m.blocks[b].id, r + 1));
            }
        };
        match self {
            Change::Section { course, from, room: r, staff } => {
                let mut w = format!("{} 반 하나 더 ({from}개 → {}개)", m.courses[course].id, from + 1);
                room(&mut w, r);
                if let Some(st) = staff {
                    w.push_str(", ");
                    w.push_str(&st.words(m, course, true));
                }
                w
            }
            Change::Teacher { course, staff, room: r } => {
                let mut w = staff.words(m, course, false);
                room(&mut w, r);
                w
            }
            Change::Seat { course, from } => {
                format!("{} 반 정원 한 명 더 ({from}명 → {}명)", m.courses[course].id, from + 1)
            }
            Change::Room { block, from } => {
                format!("{} 블록 교실 하나 더 ({from}개 → {}개)", m.blocks[block].id, from + 1)
            }
            Change::Lab { rule, from } => format!("{} 하나 더 ({from}개 → {}개)", lab_name(m, rule), from + 1),
        }
    }
}

/// `blocks` (increasing) with `block` too.
fn comes_to(blocks: &[usize], block: usize) -> Vec<usize> {
    let mut v = blocks.to_vec();
    if let Err(i) = v.binary_search(&block) {
        v.insert(i, block);
    }
    v
}

/// The name of rule `rule`'s special rooms.
fn lab_name(m: &Model, rule: usize) -> &str {
    match m.rules.get(rule) {
        Some(Rule::Rooms { name, .. }) => name,
        _ => "특별실",
    }
}

/// Fields set on one course, block, teacher or rule of the project JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// `"courses"`, `"blocks"`, `"teachers"` or `"rules"`.
    pub list: &'static str,
    /// The course's, block's or teacher's id, or the special rooms' name (a rule's).
    pub id: String,
    /// The fields and their new values.
    pub set: Vec<(String, Value)>,
}

/// A change as the page makes it: fields set on courses, blocks and teachers of the project
/// JSON (a teacher it does not have joins the list).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// What to set where, in order.
    pub parts: Vec<Part>,
}

impl Edit {
    /// As JSON: `[{"course": id, "set": {...}}, {"block": id, "set": {...}}, {"teacher":
    /// id, "set": {...}}, {"rule": name, "set": {...}}]`.
    pub fn to_value(&self) -> Value {
        Value::Arr(
            self.parts
                .iter()
                .map(|p| {
                    let key = match p.list {
                        "courses" => "course",
                        "blocks" => "block",
                        "rules" => "rule",
                        _ => "teacher",
                    };
                    json::obj([(key, json::s(&p.id)), ("set", Value::Obj(p.set.clone()))])
                })
                .collect(),
        )
    }
}

/// `project` with the edit made; a course or block written as a bare name becomes an
/// object with its `id`. An id the list does not have changes nothing, but a teacher's: they
/// join the list (one more teacher), the list made when the project has none.
pub fn apply(project: &Value, e: &Edit) -> Value {
    let mut v = project.clone();
    for part in &e.parts {
        set(&mut v, part);
    }
    v
}

fn set(v: &mut Value, part: &Part) {
    let Value::Obj(fields) = v else { return };
    let joins = part.list == "teachers";
    if joins {
        match fields.iter_mut().find(|(k, _)| k == part.list) {
            Some((_, list @ Value::Null)) => *list = Value::Arr(Vec::new()),
            Some(_) => {}
            None => fields.push((String::from(part.list), Value::Arr(Vec::new()))),
        }
    }
    let Some((_, Value::Arr(items))) = fields.iter_mut().find(|(k, _)| k == part.list) else { return };
    // a rule is the `rooms` rule of that name
    let key = if part.list == "rules" { "name" } else { "id" };
    for item in items.iter_mut() {
        if part.list == "rules" && item.get("type") != Some(&json::s("rooms")) {
            continue;
        }
        let id = match &*item {
            Value::Str(s) => s.clone(),
            Value::Obj(_) => match item.get(key) {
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
    if joins {
        let mut f = vec![(String::from("id"), json::s(&part.id))];
        f.extend(part.set.iter().cloned());
        items.push(Value::Obj(f));
    }
}

/// The name one more teacher of `course` gets: `새 교사(화학)`, numbered when taken.
fn new_teacher(m: &Model, course: usize) -> String {
    let first = format!("새 교사({})", m.courses[course].id);
    let mut id = first.clone();
    let mut k = 2;
    while m.teacher_index(&id).is_some() {
        id = format!("{first} {k}");
        k += 1;
    }
    id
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
    let teacher = |st: Staff, c: usize| match st {
        Staff::More { teacher, from } => Part {
            list: "teachers",
            id: m.teachers[teacher].id.clone(),
            set: vec![(String::from("max"), json::int(from + 1))],
        },
        Staff::New { .. } => Part {
            list: "teachers",
            id: new_teacher(m, c),
            set: vec![
                (String::from("courses"), Value::Arr(vec![json::s(&m.courses[c].id)])),
                (String::from("max"), json::int(1)),
            ],
        },
        Staff::Come { teacher, block } => {
            let t = &m.teachers[teacher];
            let names = comes_to(&t.blocks, block).iter().map(|&b| json::s(&m.blocks[b].id)).collect();
            Part { list: "teachers", id: t.id.clone(), set: vec![(String::from("blocks"), Value::Arr(names))] }
        }
    };
    match ch {
        Change::Section { course: c, from, room, staff } => {
            let cm = &m.courses[c];
            let mut parts = vec![course(c, vec![(String::from("sections"), sections(cm.min_sections, from + 1))])];
            if let Some((b, r)) = room {
                parts.push(block(b, r + 1));
            }
            if let Some(st) = staff {
                parts.push(teacher(st, c));
            }
            let e = Edit { parts };
            let changed = read(&e)?;
            Ok((e, changed))
        }
        Change::Teacher { course: c, staff, room } => {
            let mut parts = vec![teacher(staff, c)];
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
        Change::Lab { rule, from } => {
            let set = vec![(String::from("rooms"), json::int(from + 1))];
            let e = Edit { parts: vec![Part { list: "rules", id: lab_name(m, rule).to_string(), set }] };
            let changed = read(&e)?;
            Ok((e, changed))
        }
    }
}

/// The changes worth trying for `plan`, at most `limit`, those that may help the most
/// left-out choices first (ties: least asked of the school first):
/// - one more section of a course with choices left out whose sections are all open, when
///   it may open sections at all (its takers fill its smallest section and its count is
///   not 0); with what it needs in the block where the most of its left-out students are
///   free: one more classroom when that block's classrooms are all in use, and a teacher
///   when none of the course's teachers could teach it there (all who come then teach a
///   section there, or have as many as they may: one of those free there takes one more,
///   else one who does not come then and has a section to spare comes then too, else one
///   more teacher of the course);
/// - a teacher, as above, for such a course whose sections are not all open, when none of
///   its teachers could teach one more in that block (with its room, when they are full);
/// - one more student in each section of such a course when one of its sections is full;
/// - one more classroom in a block whose rooms are all in use, where a course with choices
///   left out may go;
/// - one more of the special rooms a `rooms` rule's courses share, when they are all in use
///   in a block where one of its courses with choices left out may go.
pub fn candidates(m: &Model, plan: &Plan, limit: usize) -> Vec<Change> {
    let (nc, nb, nt) = (m.courses.len(), m.blocks.len(), m.teachers.len());
    let load = Load::new(m, plan);
    let qualified = m.qualified();
    let mut taught = vec![0u32; nt];
    let mut busy = vec![vec![false; nb]; nt];
    for sec in &plan.sections {
        if let Some(t) = sec.teacher.filter(|&t| t < nt) {
            taught[t] += 1;
            if sec.block < nb {
                busy[t][sec.block] = true;
            }
        }
    }
    // Who would teach one more section of course `c` in block `b`, when none of its
    // teachers can: one free then who has as many as they may, else one more teacher.
    let staff = |c: usize, b: usize| -> Option<Staff> {
        let comes = |t: usize| m.teachers[t].blocks.contains(&b);
        let spare = |t: usize| m.teachers[t].max.is_none_or(|mx| taught[t] < mx);
        let free = || qualified[c].iter().copied().filter(|&t| comes(t) && !busy[t][b]);
        if qualified[c].is_empty() || free().any(spare) {
            return None;
        }
        if let Some((teacher, from)) =
            free().find_map(|t| m.teachers[t].max.filter(|&mx| mx < MAX_NUMBER).map(|mx| (t, mx)))
        {
            return Some(Staff::More { teacher, from });
        }
        match qualified[c].iter().copied().find(|&t| !comes(t) && spare(t)) {
            Some(teacher) => Some(Staff::Come { teacher, block: b }),
            None if nt < MAX_TEACHERS => Some(Staff::New { from: qualified[c].len() as u32 }),
            None => None,
        }
    };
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
        // Where a new section would meet: the block where most of the left-out are free and
        // the course may have one more section there.
        let free = |b: usize| left[c].iter().filter(|&&s| load.at[s][b].is_none()).count();
        let spot = |per: u32| {
            cm.blocks
                .iter()
                .copied()
                .filter(|&b| load.k[c][b] < per && free(b) > 0)
                .max_by(|&x, &y| free(x).cmp(&free(y)).then(y.cmp(&x)))
        };
        let may_open = cm.max_sections > 0 && chosen[c] >= cm.min;
        if may_open && open >= cm.max_sections && cm.max_sections < MAX_NUMBER {
            // (the per-block count follows the total when they were equal)
            let at = spot(if cm.per_block >= cm.max_sections { cm.max_sections + 1 } else { cm.per_block });
            let room = at.and_then(|b| full(b).map(|r| (b, r)));
            let staff = at.and_then(|b| staff(c, b));
            out.push((left[c].len(), out.len(), Change::Section { course: c, from: cm.max_sections, room, staff }));
        } else if may_open && open < cm.max_sections {
            // Sections to spare but no teacher for one where the left-out are free.
            if let Some(b) = spot(cm.per_block) {
                if let Some(st) = staff(c, b) {
                    let room = full(b).map(|r| (b, r));
                    out.push((left[c].len(), out.len(), Change::Teacher { course: c, staff: st, room }));
                }
            }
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
    for (i, r) in m.rules.iter().enumerate() {
        let Rule::Rooms { courses, rooms, .. } = r else { continue };
        if *rooms >= MAX_NUMBER {
            continue;
        }
        let in_use = |b: usize| courses.iter().map(|&c| load.k[c][b]).sum::<u32>() >= *rooms;
        let may: usize =
            courses.iter().filter(|&&c| m.courses[c].blocks.iter().any(|&b| in_use(b))).map(|&c| left[c].len()).sum();
        if may > 0 {
            out.push((may, out.len(), Change::Lab { rule: i, from: *rooms }));
        }
    }
    out.sort_by(|x, y| y.0.cmp(&x.0).then(x.2.rank().cmp(&y.2.rank())).then(x.1.cmp(&y.1)));
    // One more section for a teacher of two such courses is one change, tried once.
    let mut kept: Vec<Change> = Vec::new();
    for (_, _, ch) in out {
        if !kept.iter().any(|&k| same_edit(k, ch)) {
            kept.push(ch);
        }
    }
    kept.truncate(limit);
    kept
}

/// Whether two changes make the same edit: a teacher's one more section, or their coming to
/// one more block (with the same room), whichever course it was found for.
fn same_edit(a: Change, b: Change) -> bool {
    match (a, b) {
        (
            Change::Teacher { staff: Staff::More { teacher: s, .. }, room: r, .. },
            Change::Teacher { staff: Staff::More { teacher: t, .. }, room: q, .. },
        ) => s == t && r == q,
        (
            Change::Teacher { staff: Staff::Come { teacher: s, block: x }, room: r, .. },
            Change::Teacher { staff: Staff::Come { teacher: t, block: y }, room: q, .. },
        ) => s == t && x == y && r == q,
        _ => a == b,
    }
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
    /// settings (with its teachers chosen again when a change of teachers gave it others).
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

/// Augmenting paths of one unit, for choosing teachers ([`restaff`]).
struct Flow {
    to: Vec<usize>,
    cap: Vec<u32>,
    out: Vec<Vec<usize>>,
}

impl Flow {
    fn new(n: usize) -> Flow {
        Flow { to: Vec::new(), cap: Vec::new(), out: vec![Vec::new(); n] }
    }

    /// An edge `a → b` of capacity `c` (index even, its reverse odd).
    fn edge(&mut self, a: usize, b: usize, c: u32) {
        self.out[a].push(self.to.len());
        self.to.push(b);
        self.cap.push(c);
        self.out[b].push(self.to.len());
        self.to.push(a);
        self.cap.push(0);
    }

    /// One more unit from `s` to `t`, if a path has room.
    fn push(&mut self, s: usize, t: usize) -> bool {
        let mut via = vec![usize::MAX; self.out.len()];
        let mut seen = vec![false; self.out.len()];
        seen[s] = true;
        let mut stack = vec![s];
        while let Some(v) = stack.pop() {
            if v == t {
                break;
            }
            for &e in &self.out[v] {
                let w = self.to[e];
                if self.cap[e] > 0 && !seen[w] {
                    seen[w] = true;
                    via[w] = e;
                    stack.push(w);
                }
            }
        }
        if !seen[t] {
            return false;
        }
        let mut v = t;
        while v != s {
            let e = via[v];
            self.cap[e] -= 1;
            self.cap[e ^ 1] += 1;
            v = self.to[e ^ 1];
        }
        true
    }
}

/// `plan` with every section's teacher chosen again for `m`: one of the course's teachers
/// who comes to its block (none for a course no teacher lists), one section a block for
/// each teacher, each within their most sections. A plan's teachers are its own to choose, so a plan whose sections fit
/// `m` fits it with these, whatever teachers a change gave it (one it added, one over a load
/// it raised). `None` when the teachers of `m` cannot teach its sections.
pub fn restaff(m: &Model, plan: &Plan) -> Option<Plan> {
    let (nc, nb, nt) = (m.courses.len(), m.blocks.len(), m.teachers.len());
    if plan.sections.iter().any(|s| s.course >= nc || s.block >= nb) {
        return None;
    }
    let qualified = m.qualified();
    let need: Vec<usize> =
        (0..plan.sections.len()).filter(|&i| !qualified[plan.sections[i].course].is_empty()).collect();
    // source → section → (teacher, block) → teacher → sink
    let (src, first) = (0, 1);
    let pairs = first + need.len();
    let teachers = pairs + nt * nb;
    let sink = teachers + nt;
    let mut f = Flow::new(sink + 1);
    for (j, &i) in need.iter().enumerate() {
        f.edge(src, first + j, 1);
        let sec = &plan.sections[i];
        for &t in qualified[sec.course].iter().filter(|&&t| m.teachers[t].blocks.contains(&sec.block)) {
            f.edge(first + j, pairs + t * nb + sec.block, 1);
        }
    }
    let mut used = vec![false; nt * nb];
    for &i in &need {
        let sec = &plan.sections[i];
        for &t in qualified[sec.course].iter().filter(|&&t| m.teachers[t].blocks.contains(&sec.block)) {
            used[t * nb + sec.block] = true;
        }
    }
    for (k, _) in used.iter().enumerate().filter(|(_, u)| **u) {
        f.edge(pairs + k, teachers + k / nb, 1);
    }
    for (t, teacher) in m.teachers.iter().enumerate() {
        f.edge(teachers + t, sink, teacher.max.unwrap_or(u32::MAX));
    }
    for _ in 0..need.len() {
        if !f.push(src, sink) {
            return None;
        }
    }
    let mut out = plan.clone();
    for sec in &mut out.sections {
        sec.teacher = None;
    }
    for (j, &i) in need.iter().enumerate() {
        let e = f.out[first + j].iter().copied().find(|&e| e % 2 == 0 && f.cap[e] == 0 && f.to[e] >= pairs)?;
        out.sections[i].teacher = Some((f.to[e] - pairs) / nb);
    }
    Some(out)
}

/// `p` as a plan of `m` if it is one: as it is when it keeps every rule of `m`, else with
/// its teachers chosen again ([`restaff`]) when that makes it keep them.
pub fn fits(m: &Model, p: &Plan) -> Option<Plan> {
    if check(m, p).is_ok_and(|r| r.feasible()) {
        return Some(p.clone());
    }
    let q = restaff(m, p)?;
    check(m, &q).is_ok_and(|r| r.feasible()).then_some(q)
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
        let unchanged = s.plan.as_ref().and_then(|p| fits(&judged, p));
        let used = s.plan.is_some() && unchanged.is_none();
        if let (Some(p), Some(c)) = (unchanged, s.cost) {
            if c < same_cost {
                (same, same_cost) = (p, c);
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
        let better = found
            .iter()
            .filter(|(c, _)| t.cost.is_none_or(|tc| *c < tc))
            .find_map(|(c, p)| fits(&lt, p).map(|p| (*c, p)));
        if let Some((c, p)) = better {
            t.used = fits(&judged, &p).is_none();
            (t.cost, t.plan) = (Some(c), Some(p));
        }
    }
    // A change whose plan does not need all it came with (its new section met where the
    // classrooms or the teachers were enough) is the change without it, so taking it asks
    // nothing the plan does not use.
    for i in 0..trials.len() {
        let Some(plan) = trials[i].plan.clone().filter(|_| trials[i].used) else { continue };
        for bare in barer(trials[i].change) {
            let (e, changed) = edit(project, m, bare)?;
            if trials.iter().any(|u| u.edit == e) {
                continue;
            }
            if let Some(p) = fits(&loosened(&changed), &plan) {
                let t = &mut trials[i];
                (t.change, t.edit, t.model, t.plan) = (bare, e, changed, Some(p));
                break;
            }
        }
    }
    Ok(WhatIf { before: r.cost, same, same_cost, trials })
}

/// `ch` without what it came with, barest first: a section without its classroom and its
/// teacher, without its classroom, without its teacher; a teacher without its classroom.
pub fn barer(ch: Change) -> Vec<Change> {
    match ch {
        Change::Section { course, from, room, staff } => {
            let mut v: Vec<Change> = Vec::new();
            for (r, s) in [(None, None), (None, staff), (room, None)] {
                let c = Change::Section { course, from, room: r, staff: s };
                if c != ch && !v.contains(&c) {
                    v.push(c);
                }
            }
            v
        }
        Change::Teacher { course, staff, room: Some(_) } => vec![Change::Teacher { course, staff, room: None }],
        _ => Vec::new(),
    }
}

/// What the change does in the trial's plan, in a few words: how many sections the course
/// has and where ("화학 반 3개(A 블록, C 블록 2개)"), how many sections take one more
/// student, how many sections meet in the block, how many sections a teacher with one more
/// teaches ("김교사 반 5개", alone with their courses: "김교사 반 5개(화학 3개, 물리학 2개)"),
/// where a new teacher does ("새 교사(화학)는 C 블록") and what a teacher who comes to one more
/// block teaches there ("박강사는 C 블록 음악 연주"). A plan that does not need its change:
/// [`NO_BETTER`].
pub fn effect(t: &Trial) -> String {
    let Some(plan) = &t.plan else { return String::from("시간 안에 편성을 찾지 못했어요") };
    if !t.used {
        return String::from(NO_BETTER);
    }
    let m = &t.model;
    let count = |b: usize| plan.sections.iter().filter(|s| s.block == b).count();
    let in_block = |b: usize| format!("{} 블록 반 {}개", m.blocks[b].id, count(b));
    let room_used = |room: Option<(usize, u32)>| room.filter(|&(b, r)| count(b) > r as usize);
    let sections = |course: usize| {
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
        (at.len(), format!("{} 반 {}개({})", m.courses[course].id, at.len(), words.join(", ")))
    };
    // the teacher's part, when the plan uses it
    let staffed = |st: Staff| -> Option<String> {
        match st {
            Staff::More { teacher, from } => {
                let k = plan.sections.iter().filter(|s| s.teacher == Some(teacher)).count();
                (k > from as usize).then(|| format!("{} 반 {k}개", m.teachers[teacher].id))
            }
            Staff::New { .. } => {
                let new = m.teachers.len().checked_sub(1)?;
                let at: Vec<&str> = plan
                    .sections
                    .iter()
                    .filter(|s| s.teacher == Some(new))
                    .map(|s| m.blocks[s.block].id.as_str())
                    .collect();
                let id = &m.teachers[new].id;
                (!at.is_empty()).then(|| format!("{id}{} {} 블록", crate::josa(id, "은", "는"), at.join(" 블록, ")))
            }
            Staff::Come { teacher, block } => {
                let what: Vec<&str> = plan
                    .sections
                    .iter()
                    .filter(|s| s.teacher == Some(teacher) && s.block == block)
                    .map(|s| m.courses[s.course].id.as_str())
                    .collect();
                let id = &m.teachers[teacher].id;
                (!what.is_empty()).then(|| {
                    format!("{id}{} {} 블록 {}", crate::josa(id, "은", "는"), m.blocks[block].id, what.join(", "))
                })
            }
        }
    };
    let with = |mut w: String, part: Option<String>| {
        if let Some(p) = part {
            w.push_str(", ");
            w.push_str(&p);
        }
        w
    };
    match t.change {
        Change::Section { course, from, room, staff } => {
            let (n, words) = sections(course);
            let name = &m.courses[course].id;
            let w = match room_used(room) {
                Some((b, _)) if n > from as usize => format!("{words}, {}", in_block(b)),
                Some((b, _)) => format!("{}({name} 반은 그대로 {n}개)", in_block(b)),
                None => words,
            };
            with(w, staff.and_then(staffed))
        }
        Change::Teacher { course, staff: st @ (Staff::New { .. } | Staff::Come { .. }), room } => {
            let (_, words) = sections(course);
            with(with(words, room_used(room).map(|(b, _)| in_block(b))), staffed(st))
        }
        Change::Teacher { staff: Staff::More { teacher, .. }, room, .. } => {
            // what the teacher teaches, by course (the one more may be of any of them)
            let mut by: Vec<(usize, usize)> = Vec::new();
            for s in plan.sections.iter().filter(|s| s.teacher == Some(teacher)) {
                match by.iter_mut().find(|x| x.0 == s.course) {
                    Some(x) => x.1 += 1,
                    None => by.push((s.course, 1)),
                }
            }
            by.sort_unstable();
            let k: usize = by.iter().map(|x| x.1).sum();
            let list: Vec<String> = by.iter().map(|&(c, n)| format!("{} {n}개", m.courses[c].id)).collect();
            let w = format!("{} 반 {k}개({})", m.teachers[teacher].id, list.join(", "));
            with(w, room_used(room).map(|(b, _)| in_block(b)))
        }
        Change::Seat { course, from } => {
            let k = plan.sections.iter().filter(|s| s.course == course && s.students.len() > from as usize).count();
            format!("{}명인 {} 반 {k}개", from + 1, m.courses[course].id)
        }
        Change::Room { block, .. } => in_block(block),
        Change::Lab { rule, from } => {
            let Some(Rule::Rooms { courses, .. }) = m.rules.get(rule) else { return String::new() };
            let more: Vec<&str> = (0..m.blocks.len())
                .filter(|&b| {
                    plan.sections.iter().filter(|s| s.block == b && courses.contains(&s.course)).count() > from as usize
                })
                .map(|b| m.blocks[b].id.as_str())
                .collect();
            format!("{} 반이 {}개인 블록: {}", lab_name(m, rule), from + 1, more.join(", "))
        }
    }
}

/// What a change that does not leave out fewer says.
pub const NO_BETTER: &str = "이 바꿈으로 조정을 더 줄이는 편성은 찾지 못했어요";
