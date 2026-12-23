//! The exam timetable, the rooms, the teachers and the rules, read from the problem JSON
//! (crates/proctor/README.md has the format).

use crate::json::Json;
use crate::text::{self, Date};

/// Most teachers, slots, rooms and halls a problem may have.
pub const MAX_TEACHERS: usize = 400;
/// Parent proctors (학부모 감독), besides the teachers.
pub const MAX_PARENTS: usize = 200;
/// Exam slots (day and period).
pub const MAX_SLOTS: usize = 80;
/// Rooms.
pub const MAX_ROOMS: usize = 300;
/// Halls (corridor duties).
pub const MAX_HALLS: usize = 40;

/// A post's role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// 정감독: in charge of a room.
    Chief,
    /// 부감독: second proctor of a room.
    Assistant,
    /// 복도 감독.
    Hall,
}

impl Role {
    /// `chief`, `assistant`, `hall`.
    pub fn name(self) -> &'static str {
        match self {
            Role::Chief => "chief",
            Role::Assistant => "assistant",
            Role::Hall => "hall",
        }
    }
    /// 정, 부, 복도.
    pub fn word(self) -> &'static str {
        match self {
            Role::Chief => "정감독",
            Role::Assistant => "부감독",
            Role::Hall => "복도 감독",
        }
    }
    /// From `chief` / `assistant` / `hall` (also 정/부/복도).
    pub fn parse(s: &str) -> Option<Role> {
        match s.trim() {
            "chief" | "정" | "정감독" => Some(Role::Chief),
            "assistant" | "부" | "부감독" => Some(Role::Assistant),
            "hall" | "복도" | "복도 감독" | "복도감독" => Some(Role::Hall),
            _ => None,
        }
    }
}

/// The own-subject rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubjectRule {
    /// No proctoring at all while an exam of one's own subject is on (any grade).
    Slot,
    /// No proctoring of the grade (rooms and that grade's corridor) sitting one's subject.
    Grade,
    /// No rule.
    Off,
}

impl SubjectRule {
    /// `slot`, `grade`, `off`.
    pub fn name(self) -> &'static str {
        match self {
            SubjectRule::Slot => "slot",
            SubjectRule::Grade => "grade",
            SubjectRule::Off => "off",
        }
    }
}

/// An exam day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    /// Matching key: `12-15` for a date, else the label as typed.
    pub key: String,
    /// Shown: `12/15(화)`, `12/15`, or the label as typed.
    pub label: String,
    /// The date (year when known).
    pub date: Option<Date>,
}

/// An exam slot: one period of one day, with the exams each grade sits (several for a
/// grade whose students sit different electives in the same period).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    /// Index into [`Problem::days`].
    pub day: usize,
    /// Period number (1 = 1교시).
    pub period: u32,
    /// Start, minutes after midnight.
    pub start: Option<u32>,
    /// End.
    pub end: Option<u32>,
    /// `(grade, subject)`, ascending: one pair per exam, so a grade sitting electives
    /// appears once for each.
    pub exams: Vec<(u32, String)>,
}

/// How a room is used in one slot when the rooms come from a seating (students sit in
/// exam rooms other than their own classroom, `blockplan exam-rooms`): its posts, the exams
/// sat there and whose students they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    /// 정감독 posts.
    pub chief: usize,
    /// 부감독 posts.
    pub assistant: usize,
    /// Exams sat there (empty: only students studying, 자습).
    pub subjects: Vec<String>,
    /// Classes `(grade, class)` whose students sit there (empty: not known).
    pub classes: Vec<(u32, u32)>,
}

/// A room where an exam is sat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    /// Name as shown (`1-3`).
    pub name: String,
    /// Grade sitting there (0 for a room used slot by slot without a grade: it can hold
    /// several grades).
    pub grade: u32,
    /// The class it is the homeroom of, `(grade, class)`.
    pub class: Option<(u32, u32)>,
    /// 정감독 posts.
    pub chief: usize,
    /// 부감독 posts.
    pub assistant: usize,
    /// Slot by slot (`uses` in the JSON): the room is in use in the slots given, with that
    /// slot's posts and exams. Empty: in use whenever its grade sits an exam, with `chief`
    /// and `assistant` posts.
    pub uses: Vec<Option<Use>>,
}

/// A corridor duty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hall {
    /// Name (`1층 복도`).
    pub name: String,
    /// Grades it watches over (empty: every grade); needed while any of them sits an exam.
    pub grades: Vec<u32>,
    /// Proctors needed.
    pub count: usize,
}

/// A teacher.
#[derive(Clone, Debug, PartialEq)]
pub struct Teacher {
    /// Name.
    pub name: String,
    /// Subjects taught (exams of these are "their own").
    pub subjects: Vec<String>,
    /// Homeroom: index of the room that is their class's room.
    pub homeroom: Option<usize>,
    /// Homeroom class `(grade, class)`, when the text reads as one (`1-3`, `1학년 3반`).
    pub class: Option<(u32, u32)>,
    /// Homeroom as typed.
    pub homeroom_text: String,
    /// 감면: percent of an even share taken off (100 = no proctoring).
    pub reduce: u32,
    /// 지난 감독: duties done in earlier exams this year (`None`: not written). Shares are
    /// made even over the year: whoever did more before gets less now, never below none
    /// ([`crate::model::priors`] counts a blank as the others' average).
    pub prior: Option<f64>,
    /// Slots they are away (days and periods off; for a parent, the slots they do not come).
    pub off: Vec<bool>,
    /// Days off as typed (for a parent, the days and periods they come, as typed).
    pub off_text: String,
    /// A parent proctor (학부모 감독), listed after the teachers: only 부감독 in rooms, never
    /// in a room where their child's class sits (`class`, `homeroom` and `homeroom_text`
    /// are the child's class), exactly [`Problem::need`] duties in the slots they come, no
    /// share of the teachers' duties and no daily or run limit.
    pub parent: bool,
    /// For a parent: duties to take as written (`None`: one in each slot they come where a
    /// 부감독 post they may take is open).
    pub duties: Option<usize>,
}

/// Where a post is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    /// A room.
    Room(usize),
    /// A corridor.
    Hall(usize),
}

/// One proctor at one post: who, when, where, as what.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Duty {
    /// Slot index.
    pub slot: usize,
    /// Where.
    pub place: Place,
    /// As what.
    pub role: Role,
    /// Teacher index.
    pub teacher: usize,
}

/// Weights of the preferences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weights {
    /// Each duty over or under a teacher's fair share (the n-th one weighs n times this).
    pub fair: u64,
    /// Each 1st or last period duty over the fair share.
    pub edge: u64,
    /// Each corridor duty over the fair share.
    pub hall: u64,
    /// 정/부 balance when rooms are given out (per duty of a role already held).
    pub role: u64,
    /// The same room again (per earlier duty in that room).
    pub repeat: u64,
}

impl Default for Weights {
    fn default() -> Self {
        Weights { fair: 100, edge: 20, hall: 10, role: 3, repeat: 5 }
    }
}

/// The whole problem.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// Days, in date order.
    pub days: Vec<Day>,
    /// Slots, by day then period.
    pub slots: Vec<Slot>,
    /// Rooms.
    pub rooms: Vec<Room>,
    /// Corridors.
    pub halls: Vec<Hall>,
    /// Teachers.
    pub teachers: Vec<Teacher>,
    /// Own-subject rule.
    pub own_subject: SubjectRule,
    /// No proctoring in one's homeroom.
    pub homeroom: bool,
    /// Most duties a day (0: no limit).
    pub max_day: usize,
    /// Most duties in consecutive periods (0: no limit).
    pub max_run: usize,
    /// Duties fixed by hand.
    pub locks: Vec<Duty>,
    /// A timetable to change as little as possible (바뀐 곳만 고치기: a teacher away after
    /// the rota went out): the previous duties in this problem's numbering, at most one per
    /// teacher and slot. Empty: an ordinary search.
    pub from: Vec<Duty>,
    /// Previous duties of people no longer on the list, at posts this problem still has:
    /// slot, place, role and the name (shown on the list of changes).
    pub from_gone: Vec<(usize, Place, Role, String)>,
    /// Variety: the same seed gives the same answer.
    pub seed: u64,
    /// SAT conflict budget.
    pub effort: u64,
    /// Optimisation budget (MaxSAT polls, about 16 conflicts each).
    pub polls: u64,
    /// Preference weights.
    pub weights: Weights,
    /// Year for dates written without one.
    pub year: Option<i32>,
    /// Notes about the input.
    pub warnings: Vec<String>,
}

/// Most previous duties read for 바뀐 곳만 고치기.
pub const MAX_FROM: usize = 50_000;

/// Default SAT budget (conflicts).
pub const DEFAULT_EFFORT: u64 = 200_000;
/// Default optimisation budget (polls).
pub const DEFAULT_POLLS: u64 = 4_000;

fn num(j: &Json) -> Option<f64> {
    match j {
        Json::Num(n) => Some(*n),
        Json::Str(s) => text::first_number(s).map(f64::from),
        _ => None,
    }
}

fn string(j: Option<&Json>) -> String {
    match j {
        Some(Json::Str(s)) => s.trim().to_string(),
        Some(Json::Num(n)) => {
            if n.fract() == 0.0 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        _ => String::new(),
    }
}

fn list(j: Option<&Json>) -> Vec<String> {
    match j {
        Some(Json::Arr(a)) => a.iter().map(|x| string(Some(x))).filter(|x| !x.is_empty()).collect(),
        Some(Json::Str(s)) => text::split_list(s),
        _ => Vec::new(),
    }
}

/// Most duties counted from earlier exams (지난 감독).
pub const MAX_PRIOR: f64 = 1000.0;

/// `3`, `"3번"`, `"2+1"`, `"없음"` -> duties done in earlier exams; `""`, `"-"`, nothing ->
/// not written.
pub fn parse_prior(j: Option<&Json>) -> Result<Option<f64>, String> {
    let v = match j {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::Num(n)) => *n,
        Some(Json::Str(s)) => {
            let t = s.trim();
            if t.is_empty() || t == "-" {
                return Ok(None);
            }
            if t == "없음" {
                return Ok(Some(0.0));
            }
            // a sum over exams as typed (2+1), each maybe with 번 or 회
            let mut sum = 0.0;
            for part in t.split('+') {
                let x = part.trim().trim_end_matches(['번', '회']).trim();
                sum += x.parse::<f64>().map_err(|_| format!("지난 감독 '{t}'을(를) 횟수로 읽지 못했어요"))?;
            }
            sum
        }
        _ => return Err("지난 감독은 횟수(숫자)로 적어 주세요".into()),
    };
    if !(0.0..=MAX_PRIOR).contains(&v) {
        return Err(format!("지난 감독은 0에서 {MAX_PRIOR}번 사이여야 해요: {v}"));
    }
    Ok(Some((v * 100.0).round() / 100.0))
}

/// `50`, `"50%"`, `0.5`, `"면제"` -> percent.
pub fn parse_reduce(j: Option<&Json>) -> Result<u32, String> {
    let v = match j {
        None | Some(Json::Null) => return Ok(0),
        Some(Json::Num(n)) => *n,
        Some(Json::Str(s)) => {
            let t = s.trim();
            if t.is_empty() || t == "-" || t == "없음" {
                return Ok(0);
            }
            if t.contains("면제") || t == "제외" || t == "전부" {
                return Ok(100);
            }
            let digits: String = t.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
            digits.parse::<f64>().map_err(|_| format!("감면 '{t}'을(를) 숫자로 읽지 못했어요"))?
        }
        _ => return Err("감면은 숫자(%)로 적어 주세요".into()),
    };
    let pct = if v > 0.0 && v < 1.0 { v * 100.0 } else { v };
    if !(0.0..=100.0).contains(&pct) {
        return Err(format!("감면은 0에서 100(%) 사이여야 해요: {v}"));
    }
    Ok(pct.round() as u32)
}

impl Problem {
    /// `12/15(화) 2교시`.
    pub fn slot_label(&self, s: usize) -> String {
        let sl = &self.slots[s];
        format!("{} {}교시", self.days[sl.day].label, sl.period)
    }
    /// Grade `g` sits an exam in slot `s`.
    pub fn sits(&self, s: usize, g: u32) -> bool {
        self.slots[s].exams.iter().any(|e| e.0 == g)
    }
    /// The exams grade `g` sits in slot `s`, as a cell: `국어`, or `물리학Ⅰ, 화학Ⅰ` for
    /// electives (empty when none).
    pub fn subjects_of(&self, s: usize, g: u32) -> String {
        self.slots[s].exams.iter().filter(|e| e.0 == g).map(|e| e.1.as_str()).collect::<Vec<_>>().join(", ")
    }
    /// How room `r` is used in slot `s`, for a room used slot by slot.
    pub fn use_of(&self, s: usize, r: usize) -> Option<&Use> {
        self.rooms[r].uses.get(s).and_then(Option::as_ref)
    }
    /// 바뀐 곳만 고치기: a previous timetable to keep as much of as possible was given.
    pub fn repairing(&self) -> bool {
        !self.from.is_empty() || !self.from_gone.is_empty()
    }
    /// Some room is used slot by slot (the rooms come from a seating).
    pub fn seated(&self) -> bool {
        self.rooms.iter().any(|r| !r.uses.is_empty())
    }
    /// Room `r` is in use in slot `s`: its grade sits an exam, or, slot by slot, it is used.
    pub fn room_active(&self, s: usize, r: usize) -> bool {
        let room = &self.rooms[r];
        if room.uses.is_empty() { self.sits(s, room.grade) } else { self.use_of(s, r).is_some() }
    }
    /// Proctors room `r` needs in slot `s` (정 and 부; 0 when not in use).
    pub fn room_size(&self, s: usize, r: usize) -> usize {
        self.room_need(s, r, Role::Chief) + self.room_need(s, r, Role::Assistant)
    }
    /// Room `r` has 부감독 posts (in slot `s`, for a room used slot by slot): duties there
    /// are told apart as 정 and 부.
    pub fn has_assistant(&self, s: usize, r: usize) -> bool {
        if self.rooms[r].uses.is_empty() { self.rooms[r].assistant > 0 } else { self.use_of(s, r).is_some_and(|u| u.assistant > 0) }
    }
    /// The exams sat in room `r` in slot `s`: its grade's, or the room's own that slot.
    pub fn room_exams(&self, s: usize, r: usize) -> Vec<&str> {
        let room = &self.rooms[r];
        if room.uses.is_empty() {
            self.slots[s].exams.iter().filter(|e| e.0 == room.grade).map(|e| e.1.as_str()).collect()
        } else {
            self.use_of(s, r).map_or_else(Vec::new, |u| u.subjects.iter().map(String::as_str).collect())
        }
    }
    /// Proctors corridor `h` needs in slot `s`.
    pub fn hall_need(&self, s: usize, h: usize) -> usize {
        let hall = &self.halls[h];
        let on = if hall.grades.is_empty() { !self.slots[s].exams.is_empty() } else { hall.grades.iter().any(|&g| self.sits(s, g)) };
        if on { hall.count } else { 0 }
    }
    /// Posts of `role` in room `r` (0 when the room is not in use in `s`).
    pub fn room_need(&self, s: usize, r: usize, role: Role) -> usize {
        let room = &self.rooms[r];
        let (chief, assistant) = if room.uses.is_empty() {
            if !self.sits(s, room.grade) {
                return 0;
            }
            (room.chief, room.assistant)
        } else {
            match self.use_of(s, r) {
                Some(u) => (u.chief, u.assistant),
                None => return 0,
            }
        };
        match role {
            Role::Chief => chief,
            Role::Assistant => assistant,
            Role::Hall => 0,
        }
    }
    /// Room posts (정 and 부) in slot `s`.
    pub fn room_posts(&self, s: usize) -> usize {
        (0..self.rooms.len()).map(|r| self.room_size(s, r)).sum()
    }
    /// All posts in slot `s`.
    pub fn posts(&self, s: usize) -> usize {
        self.room_posts(s) + (0..self.halls.len()).map(|h| self.hall_need(s, h)).sum::<usize>()
    }
    /// Teacher `t` teaches the subject `exam`.
    pub fn teaches(&self, t: usize, exam: &str) -> bool {
        self.teachers[t].subjects.iter().any(|s| text::same_subject(s, exam))
    }
    /// Away in slot `s`: a day or period off, or exempt (감면 100%).
    pub fn away(&self, t: usize, s: usize) -> bool {
        self.teachers[t].reduce >= 100 || self.teachers[t].off[s]
    }
    /// The own-subject rule keeps `t` out of the whole slot.
    pub fn subject_blocks_slot(&self, t: usize, s: usize) -> bool {
        self.own_subject == SubjectRule::Slot && self.slots[s].exams.iter().any(|e| self.teaches(t, &e.1))
    }
    /// The own-subject rule keeps `t` away from grade `g`'s rooms in slot `s`.
    pub fn subject_blocks_grade(&self, t: usize, s: usize, g: u32) -> bool {
        self.own_subject == SubjectRule::Grade && self.slots[s].exams.iter().any(|e| e.0 == g && self.teaches(t, &e.1))
    }
    /// The own-subject rule keeps `t` out of room `r` in slot `s`: by grade, one of their
    /// subjects is sat there (the room's grade sits it, or, slot by slot, the room's exams).
    pub fn subject_blocks_room(&self, t: usize, s: usize, r: usize) -> bool {
        let room = &self.rooms[r];
        if room.uses.is_empty() {
            self.subject_blocks_grade(t, s, room.grade)
        } else {
            self.own_subject == SubjectRule::Grade && self.use_of(s, r).is_some_and(|u| u.subjects.iter().any(|e| self.teaches(t, e)))
        }
    }
    /// Room `r` is `t`'s homeroom's in slot `s`: their class's room, or, for a room used
    /// slot by slot whose classes are known, a room where students of their class sit.
    pub fn is_homeroom(&self, t: usize, s: usize, r: usize) -> bool {
        let x = &self.teachers[t];
        match self.use_of(s, r) {
            Some(u) if !u.classes.is_empty() => x.class.is_some_and(|c| u.classes.contains(&c)),
            _ => x.homeroom == Some(r),
        }
    }
    /// The own-subject rule keeps `t` out of corridor `h` in slot `s`.
    pub fn subject_blocks_hall(&self, t: usize, s: usize, h: usize) -> bool {
        if self.own_subject != SubjectRule::Grade {
            return false;
        }
        let hall = &self.halls[h];
        self.slots[s].exams.iter().any(|e| (hall.grades.is_empty() || hall.grades.contains(&e.0)) && self.teaches(t, &e.1))
    }
    /// `t` may watch room `r` in slot `s` (own subject by grade, homeroom; a parent never
    /// watches a room where their child's class sits, whatever the homeroom rule).
    pub fn room_ok(&self, t: usize, s: usize, r: usize) -> bool {
        !self.subject_blocks_room(t, s, r) && !((self.homeroom || self.teachers[t].parent) && self.is_homeroom(t, s, r))
    }
    /// `t` may take a post of `role` in room `r` in slot `s`: [`Problem::room_ok`], and a
    /// parent only as 부감독.
    pub fn post_ok(&self, t: usize, s: usize, r: usize, role: Role) -> bool {
        self.room_ok(t, s, r) && (role == Role::Assistant || !self.teachers[t].parent)
    }
    /// Some parent proctors (학부모 감독) are listed.
    pub fn has_parents(&self) -> bool {
        self.teachers.iter().any(|t| t.parent)
    }
    /// Some teacher's 지난 감독 is written: the shares are of the year.
    pub fn has_prior(&self) -> bool {
        self.teachers.iter().any(|t| !t.parent && t.prior.is_some())
    }
    /// A 부감독 post parent `t` may take is open in slot `s` (whether they come or not).
    pub fn parent_can(&self, t: usize, s: usize) -> bool {
        (0..self.rooms.len()).any(|r| self.room_need(s, r, Role::Assistant) > 0 && self.room_ok(t, s, r))
    }
    /// The child rule keeps parent `t` from some room with a 부감독 post in slot `s`.
    pub fn child_binds(&self, t: usize, s: usize) -> bool {
        self.teachers[t].parent && (0..self.rooms.len()).any(|r| self.room_need(s, r, Role::Assistant) > 0 && self.is_homeroom(t, s, r))
    }
    /// Slots parent `t` comes in with a 부감독 post they may take.
    pub fn parent_slots(&self, t: usize) -> Vec<usize> {
        (0..self.slots.len()).filter(|&s| !self.away(t, s) && self.parent_can(t, s)).collect()
    }
    /// Duties parent `t` takes: as many as written, or one in each of
    /// [`Problem::parent_slots`] (0 for a teacher).
    pub fn need(&self, t: usize) -> usize {
        let x = &self.teachers[t];
        if !x.parent {
            return 0;
        }
        x.duties.unwrap_or_else(|| self.parent_slots(t).len())
    }
    /// `t` may proctor at all in slot `s`.
    pub fn can_work(&self, t: usize, s: usize) -> bool {
        !self.away(t, s) && !self.subject_blocks_slot(t, s)
    }
    /// Slots of day `d`, by period.
    pub fn day_slots(&self, d: usize) -> Vec<usize> {
        (0..self.slots.len()).filter(|&s| self.slots[s].day == d).collect()
    }
    /// The first period of its day.
    pub fn is_first(&self, s: usize) -> bool {
        let d = self.slots[s].day;
        self.day_slots(d).first() == Some(&s)
    }
    /// The last period of a day with two or more periods.
    pub fn is_last(&self, s: usize) -> bool {
        let ds = self.day_slots(self.slots[s].day);
        ds.len() >= 2 && ds.last() == Some(&s)
    }
    /// Place name: room name, or corridor name.
    pub fn place_name(&self, p: Place) -> &str {
        match p {
            Place::Room(r) => &self.rooms[r].name,
            Place::Hall(h) => &self.halls[h].name,
        }
    }
    /// Places as one list: rooms, then corridors.
    pub fn place_index(&self, p: Place) -> usize {
        match p {
            Place::Room(r) => r,
            Place::Hall(h) => self.rooms.len() + h,
        }
    }
    /// Inverse of [`Problem::place_index`].
    pub fn place_at(&self, i: usize) -> Option<Place> {
        if i < self.rooms.len() {
            Some(Place::Room(i))
        } else if i < self.rooms.len() + self.halls.len() {
            Some(Place::Hall(i - self.rooms.len()))
        } else {
            None
        }
    }
    /// `김민준 12/15(화) 1교시 1-3 정감독`.
    pub fn duty_label(&self, d: &Duty) -> String {
        let who = self.teachers.get(d.teacher).map_or("?", |t| t.name.as_str());
        match d.place {
            Place::Room(_) => format!("{who} {} {} {}", self.slot_label(d.slot), self.place_name(d.place), d.role.word()),
            Place::Hall(_) => format!("{who} {} {}", self.slot_label(d.slot), self.place_name(d.place)),
        }
    }
    /// Subjects of `t` that are examined in slot `s` (for words).
    pub fn own_exams(&self, t: usize, s: usize) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for e in self.slots[s].exams.iter().filter(|e| self.teaches(t, &e.1)) {
            if !v.contains(&e.1) {
                v.push(e.1.clone());
            }
        }
        v
    }
}

fn day_label(d: &Date, year: Option<i32>) -> String {
    match d.year.or(year) {
        Some(y) => format!("{}/{}({})", d.month, d.day, text::weekday_name(text::weekday(y, d.month, d.day))),
        None => format!("{}/{}", d.month, d.day),
    }
}

/// Read a problem from JSON.
pub fn from_json(j: &Json) -> Result<Problem, String> {
    let mut p = parse(j)?;
    // the timetable to keep as much of as possible (바뀐 곳만 고치기)
    if let Some(f) = j.get("from").filter(|f| !matches!(f, Json::Null)) {
        let (from, gone, dropped) = previous(f, &p)?;
        if !gone.is_empty() {
            let mut names: Vec<&str> = Vec::new();
            for g in &gone {
                if !names.contains(&g.3.as_str()) {
                    names.push(&g.3);
                }
            }
            p.warnings.push(format!("명단에 없는 {}의 지난 감독 {}자리는 다른 사람이 맡아요", names.join(", "), gone.len()));
        }
        if dropped > 0 {
            p.warnings.push(format!("지난 배정 가운데 {dropped}칸은 지금 시간표·고사실에 없어 빼고 고쳐요"));
        }
        p.from = from;
        p.from_gone = gone;
    }
    Ok(p)
}

/// The previous duties of `f`: a list in `p`'s numbering, or `{"problem": .., "duties": ..}`
/// (a saved work file) matched to `p` by day and period, room or corridor name and the
/// person's name. Returns those duties, those of people no longer on the list (at posts `p`
/// still has), and how many fit nowhere (or were a second duty of one person in one slot).
#[allow(clippy::type_complexity)]
fn previous(f: &Json, p: &Problem) -> Result<(Vec<Duty>, Vec<(usize, Place, Role, String)>, usize), String> {
    let (list, old) = match f {
        Json::Arr(a) => (a.as_slice(), None),
        Json::Obj(_) => {
            let list = f.get("duties").and_then(Json::as_arr).ok_or("지난 배정(from)에 duties가 없어요")?;
            let old = match f.get("problem") {
                Some(q) => Some(parse(q).map_err(|e| format!("지난 배정의 시간표·명단을 읽지 못했어요: {e}"))?),
                None => None,
            };
            (list, old)
        }
        _ => return Err("지난 배정(from)은 배정 목록이나 작업 파일이어야 해요".into()),
    };
    if list.len() > MAX_FROM {
        return Err(format!("지난 배정이 너무 커요(최대 {MAX_FROM}칸)"));
    }
    let mut out: Vec<Duty> = Vec::new();
    let mut gone = Vec::new();
    let mut dropped = 0;
    for l in list {
        let d = match &old {
            None => duty_from_json(l, p).map_err(|_| None),
            Some(o) => duty_from_json(l, o).map_err(|_| None).and_then(|d| matched(o, &d, p)),
        };
        match d {
            Ok(d) if !out.iter().any(|x| x.teacher == d.teacher && x.slot == d.slot) => out.push(d),
            Err(Some(g)) if !gone.contains(&g) => gone.push(g),
            _ => dropped += 1,
        }
    }
    out.sort();
    Ok((out, gone, dropped))
}

/// Duty `d` of problem `old` in `new`'s numbering: the same day and period, the room or
/// corridor of the same name, the teacher (or parent) of the same name. Not there: the post
/// and the name when only the person is missing, else nothing.
fn matched(old: &Problem, d: &Duty, new: &Problem) -> Result<Duty, Option<(usize, Place, Role, String)>> {
    let os = &old.slots[d.slot];
    let key = &old.days[os.day].key;
    let slot = new.slots.iter().position(|s| new.days[s.day].key == *key && s.period == os.period).ok_or(None)?;
    let place = match d.place {
        Place::Room(r) => Place::Room(new.rooms.iter().position(|x| x.name == old.rooms[r].name).ok_or(None)?),
        Place::Hall(h) => Place::Hall(new.halls.iter().position(|x| x.name == old.halls[h].name).ok_or(None)?),
    };
    let ot = &old.teachers[d.teacher];
    let teacher = new.teachers.iter().position(|x| x.name == ot.name && x.parent == ot.parent).ok_or_else(|| Some((slot, place, d.role, ot.name.clone())))?;
    Ok(Duty { slot, place, role: d.role, teacher })
}

fn parse(j: &Json) -> Result<Problem, String> {
    let mut warnings = Vec::new();
    let year = j.get("year").and_then(Json::as_f64).map(|y| y as i32).filter(|y| (1900..=2200).contains(y));

    // ---- exams -> days and slots
    let exams = j.get("exams").and_then(Json::as_arr).ok_or("시험 시간표(exams)가 없어요")?;
    struct Ex {
        day: String,
        date: Option<Date>,
        period: u32,
        grade: u32,
        subject: String,
        start: Option<u32>,
        end: Option<u32>,
    }
    let mut ex: Vec<Ex> = Vec::new();
    for (i, e) in exams.iter().enumerate() {
        let day = string(e.get("day").or_else(|| e.get("date")));
        if day.is_empty() {
            return Err(format!("시간표 {}번째 줄에 날짜가 없어요", i + 1));
        }
        let period = e.get("period").and_then(num).filter(|p| *p >= 1.0 && *p <= 20.0).ok_or_else(|| format!("시간표 {}번째 줄({day})의 교시를 읽지 못했어요", i + 1))? as u32;
        let grade = e.get("grade").and_then(num).filter(|g| *g >= 1.0 && *g <= 12.0).ok_or_else(|| format!("시간표 {}번째 줄({day} {period}교시)의 학년을 읽지 못했어요", i + 1))? as u32;
        let subject = string(e.get("subject"));
        if subject.is_empty() {
            continue; // no exam for this grade in this period
        }
        let date = text::parse_date(&day);
        let start = text::time_of(&string(e.get("start")));
        let end = text::time_of(&string(e.get("end")));
        // electives sat in the same period: "물리학Ⅰ, 화학Ⅰ" is two exams
        for subject in text::split_exams(&subject) {
            ex.push(Ex { day: day.clone(), date, period, grade, subject, start, end });
        }
    }
    if ex.is_empty() {
        return Err("시험 시간표에 시험이 하나도 없어요".into());
    }
    let year = year.or_else(|| ex.iter().find_map(|e| e.date.and_then(|d| d.year)));
    // days: dates in date order, then labels in order of appearance
    let mut days: Vec<Day> = Vec::new();
    for e in &ex {
        let key = match e.date {
            Some(d) => format!("{:02}-{:02}", d.month, d.day),
            None => e.day.clone(),
        };
        if !days.iter().any(|d| d.key == key) {
            let label = match e.date {
                Some(d) => day_label(&d, year),
                None => e.day.clone(),
            };
            days.push(Day { key, label, date: e.date.map(|d| Date { year: d.year.or(year), ..d }) });
        }
    }
    let order = |d: &Day| match d.date {
        Some(x) => (0, x.year.unwrap_or(0), x.month, x.day),
        None => (1, 0, 0, 0),
    };
    days.sort_by_key(order); // stable: labels keep their order
    let day_index = |e: &Ex| {
        let key = match e.date {
            Some(d) => format!("{:02}-{:02}", d.month, d.day),
            None => e.day.clone(),
        };
        days.iter().position(|d| d.key == key).unwrap_or(0)
    };
    // period times
    let mut times: Vec<(u32, Option<u32>, Option<u32>)> = Vec::new();
    match j.get("times") {
        Some(Json::Obj(o)) => {
            for (k, v) in o {
                if let Some(p) = text::first_number(k) {
                    let a = v.as_arr().unwrap_or(&[]);
                    times.push((p, a.first().and_then(|x| text::time_of(&string(Some(x)))), a.get(1).and_then(|x| text::time_of(&string(Some(x))))));
                }
            }
        }
        Some(Json::Arr(a)) => {
            for v in a {
                if let Some(p) = v.get("period").and_then(num) {
                    times.push((p as u32, text::time_of(&string(v.get("start"))), text::time_of(&string(v.get("end")))));
                }
            }
        }
        _ => {}
    }
    let mut slots: Vec<Slot> = Vec::new();
    for e in &ex {
        let d = day_index(e);
        let s = match slots.iter().position(|s| s.day == d && s.period == e.period) {
            Some(s) => s,
            None => {
                let t = times.iter().find(|t| t.0 == e.period);
                slots.push(Slot { day: d, period: e.period, start: t.and_then(|t| t.1), end: t.and_then(|t| t.2), exams: Vec::new() });
                slots.len() - 1
            }
        };
        let sl = &mut slots[s];
        if e.start.is_some() {
            sl.start = e.start;
        }
        if e.end.is_some() {
            sl.end = e.end;
        }
        // a grade may sit several exams at once (electives); each is listed once
        if !sl.exams.iter().any(|x| x.0 == e.grade && x.1 == e.subject) {
            sl.exams.push((e.grade, e.subject.clone()));
        }
    }
    for s in &mut slots {
        s.exams.sort();
    }
    slots.sort_by_key(|s| (s.day, s.period));
    if slots.len() > MAX_SLOTS {
        return Err(format!("시험 시간이 너무 많아요({}개, 최대 {MAX_SLOTS}개)", slots.len()));
    }

    // ---- rooms and corridors
    let mut rooms: Vec<Room> = Vec::new();
    for (i, r) in j.get("rooms").and_then(Json::as_arr).unwrap_or(&[]).iter().enumerate() {
        let name = string(r.get("name"));
        if name.is_empty() {
            return Err(format!("고사실 {}번째에 이름이 없어요", i + 1));
        }
        let class = text::class_key(&name);
        let count = |k: &str, d: usize| r.get(k).and_then(num).map_or(d, |v| v.max(0.0) as usize);
        let class = r.get("class").and_then(|c| text::class_key(&string(Some(c)))).or(class);
        let uses = match r.get("uses") {
            None | Some(Json::Null) => Vec::new(),
            Some(u) => room_uses(u, &name, &days, &slots, &mut warnings)?,
        };
        // a room used slot by slot needs no grade: it can hold several
        let grade = match r.get("grade").and_then(num) {
            Some(g) => g as u32,
            None if !uses.is_empty() => 0,
            None => class.map(|c| c.0).ok_or_else(|| format!("고사실 {name}의 학년을 모르겠어요"))?,
        };
        let room = Room { name: name.clone(), grade, class, chief: count("chief", 1).min(9), assistant: count("assistant", 0).min(9), uses };
        if rooms.iter().any(|x| x.name == name) {
            return Err(format!("고사실 이름 {name}이(가) 두 번 나와요"));
        }
        rooms.push(room);
    }
    if rooms.len() > MAX_ROOMS {
        return Err(format!("고사실이 너무 많아요(최대 {MAX_ROOMS}개)"));
    }
    let mut halls: Vec<Hall> = Vec::new();
    for (i, h) in j.get("halls").and_then(Json::as_arr).unwrap_or(&[]).iter().enumerate() {
        let name = string(h.get("name"));
        let name = if name.is_empty() { format!("복도{}", i + 1) } else { name };
        let grades: Vec<u32> = match h.get("grades") {
            Some(Json::Arr(a)) => a.iter().filter_map(num).map(|g| g as u32).collect(),
            Some(Json::Str(s)) => text::split_list(s).iter().filter_map(|x| text::first_number(x)).collect(),
            Some(Json::Num(n)) => vec![*n as u32],
            _ => Vec::new(),
        };
        let count = h.get("count").and_then(num).map_or(1, |v| v.max(0.0) as usize).min(20);
        if count > 0 {
            if halls.iter().any(|x: &Hall| x.name == name) || rooms.iter().any(|x| x.name == name) {
                return Err(format!("복도 감독 이름 {name}이(가) 두 번 나와요"));
            }
            halls.push(Hall { name, grades, count });
        }
    }
    if halls.len() > MAX_HALLS {
        return Err(format!("복도 감독 자리가 너무 많아요(최대 {MAX_HALLS}곳)"));
    }
    if rooms.is_empty() && halls.is_empty() {
        return Err("고사실이 없어요".into());
    }
    let grades_in_rooms: Vec<u32> = rooms.iter().filter(|r| r.uses.is_empty()).map(|r| r.grade).collect();
    let seated = rooms.iter().any(|r| !r.uses.is_empty());
    for (k, s) in slots.iter().enumerate() {
        for e in &s.exams {
            if grades_in_rooms.contains(&e.0) {
                continue;
            }
            let w = if !seated {
                format!("{}학년 고사실이 없어요: {}학년 시험에는 고사실 감독을 두지 않아요", e.0, e.0)
            } else if rooms.iter().any(|r| r.uses.get(k).and_then(Option::as_ref).is_some_and(|u| u.subjects.iter().any(|x| text::same_subject(x, &e.1) || text::same_subject(&e.1, x)))) {
                continue;
            } else {
                format!("{} {}교시 {}학년 {} 시험을 보는 고사실이 없어요: 그 시험에는 고사실 감독을 두지 않아요", days[s.day].label, s.period, e.0, e.1)
            };
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
    }

    // ---- teachers
    let labels: Vec<String> = days.iter().filter(|d| d.date.is_none()).map(|d| d.key.clone()).collect();
    let mut teachers: Vec<Teacher> = Vec::new();
    for (i, t) in j.get("teachers").and_then(Json::as_arr).ok_or("교사 명단(teachers)이 없어요")?.iter().enumerate() {
        let (name, obj) = match t {
            Json::Str(s) => (s.trim().to_string(), None),
            Json::Obj(_) => (string(t.get("name")), Some(t)),
            _ => return Err(format!("교사 {}번째를 읽지 못했어요", i + 1)),
        };
        if name.is_empty() {
            return Err(format!("교사 {}번째에 이름이 없어요", i + 1));
        }
        let subjects = obj.map_or_else(Vec::new, |o| list(o.get("subjects").or_else(|| o.get("subject"))));
        let homeroom_text = obj.map_or_else(String::new, |o| string(o.get("homeroom")));
        let class = text::class_key(&homeroom_text);
        let homeroom = if homeroom_text.is_empty() {
            None
        } else {
            let k = class;
            let r = rooms.iter().position(|r| r.name == homeroom_text || (k.is_some() && r.class == k));
            // with a seating, the class's students are what count: no room of that name is needed
            let sat = k.is_some_and(|k| rooms.iter().any(|r| r.uses.iter().flatten().any(|u| u.classes.contains(&k))));
            if r.is_none() && !sat && !["-", "없음", "x", "X"].contains(&homeroom_text.as_str()) {
                warnings.push(format!("{name}의 담임 반 '{homeroom_text}'에 맞는 고사실이 없어요"));
            }
            r
        };
        let reduce = parse_reduce(obj.and_then(|o| o.get("reduce"))).map_err(|e| format!("{name}: {e}"))?;
        let prior = parse_prior(obj.and_then(|o| o.get("prior"))).map_err(|e| format!("{name}: {e}"))?;
        let (off, off_text) = slot_marks(
            obj.and_then(|o| o.get("off")),
            &days,
            &slots,
            &labels,
            &mut warnings,
            &|b| format!("{name}의 제외 '{b}'을(를) 날짜나 교시로 읽지 못했어요"),
            &|e| format!("{name}의 제외 '{e}'에 해당하는 시험 시간이 없어요"),
        );
        teachers.push(Teacher { name, subjects, homeroom, class, homeroom_text, reduce, prior, off, off_text, parent: false, duties: None });
    }
    if teachers.is_empty() {
        return Err("교사 명단이 비어 있어요".into());
    }
    if teachers.len() > MAX_TEACHERS {
        return Err(format!("교사가 너무 많아요(최대 {MAX_TEACHERS}명)"));
    }
    {
        let mut names: Vec<&str> = teachers.iter().map(|t| t.name.as_str()).collect();
        names.sort();
        for w in names.windows(2) {
            if w[0] == w[1] {
                warnings.push(format!("교사 이름 {}이(가) 두 번 나와요: 감독표에서 구별되도록 이름을 바꿔 주세요(예: {}A)", w[0], w[0]));
            }
        }
    }

    // ---- parents (학부모 감독): after the teachers, in the same list
    let parents = j.get("parents").and_then(Json::as_arr).unwrap_or(&[]);
    if parents.len() > MAX_PARENTS {
        return Err(format!("학부모 감독이 너무 많아요(최대 {MAX_PARENTS}명)"));
    }
    let first_parent = teachers.len();
    for (i, x) in parents.iter().enumerate() {
        let (name, obj) = match x {
            Json::Str(s) => (s.trim().to_string(), None),
            Json::Obj(_) => (string(x.get("name")), Some(x)),
            _ => return Err(format!("학부모 {}번째를 읽지 못했어요", i + 1)),
        };
        if name.is_empty() {
            return Err(format!("학부모 {}번째에 이름이 없어요", i + 1));
        }
        let field = |keys: &[&str]| obj.and_then(|o| keys.iter().find_map(|k| o.get(k)));
        let child = string(field(&["child", "class"]));
        let none = ["-", "없음", "x", "X"].contains(&child.as_str());
        let class = if none { None } else { text::child_class(&child) };
        if !child.is_empty() && !none && class.is_none() {
            warnings.push(format!("학부모 {name}의 자녀 반 '{child}'을(를) 읽지 못했어요: 자녀 반을 가리지 않고 배정해요"));
        }
        let homeroom = class.and_then(|k| rooms.iter().position(|r| r.class == Some(k)));
        let duties = match field(&["duties", "count"]) {
            None | Some(Json::Null) => None,
            Some(Json::Str(t)) if t.trim().is_empty() => None,
            Some(v) => Some(num(v).filter(|n| *n >= 1.0 && *n <= MAX_SLOTS as f64).ok_or_else(|| format!("학부모 {name}의 횟수는 1에서 {MAX_SLOTS} 사이의 수로 적어 주세요"))? as usize),
        };
        let available = field(&["available", "come"]);
        let given = match available {
            None | Some(Json::Null) => false,
            Some(Json::Str(t)) => !t.trim().is_empty(),
            Some(Json::Arr(a)) => !a.is_empty(),
            Some(_) => true,
        };
        if !given && duties.is_none() {
            return Err(format!("학부모 {name}: 올 수 있는 날짜·교시나 맡을 횟수를 적어 주세요"));
        }
        // the slots they come in: as written, or every slot when only a count is given
        let (come, come_text) = if given {
            slot_marks(
                available,
                &days,
                &slots,
                &labels,
                &mut warnings,
                &|b| format!("학부모 {name}의 '{b}'을(를) 날짜나 교시로 읽지 못했어요"),
                &|e| format!("학부모 {name}이(가) 오는 '{e}'에 해당하는 시험 시간이 없어요"),
            )
        } else {
            (vec![true; slots.len()], String::new())
        };
        let off = come.iter().map(|b| !b).collect();
        teachers.push(Teacher { name, subjects: Vec::new(), homeroom, class, homeroom_text: child, reduce: 0, prior: None, off, off_text: come_text, parent: true, duties });
    }
    for i in first_parent..teachers.len() {
        let n = &teachers[i].name;
        if teachers[..i].iter().any(|t| &t.name == n) {
            warnings.push(format!("학부모 이름 {n}이(가) 이미 나와요: 감독표에서 구별되도록 이름을 바꿔 주세요(예: {n} 학부모)"));
        }
    }

    // ---- rules
    let rules = j.get("rules");
    let rule = |k: &str| rules.and_then(|r| r.get(k));
    let own_subject = match rule("own_subject").and_then(Json::as_str).unwrap_or("slot") {
        "slot" => SubjectRule::Slot,
        "grade" => SubjectRule::Grade,
        "off" => SubjectRule::Off,
        o => return Err(format!("own_subject는 slot, grade, off 가운데 하나예요: {o}")),
    };
    let homeroom = rule("homeroom").and_then(Json::as_bool).unwrap_or(true);
    let max_day = rule("max_per_day").and_then(Json::as_usize).unwrap_or(0).min(20);
    let max_run = rule("max_consecutive").and_then(Json::as_usize).unwrap_or(0).min(20);

    let mut weights = Weights::default();
    if let Some(w) = j.get("weights") {
        let g = |k: &str, d: u64| w.get(k).and_then(Json::as_usize).map_or(d, |v| (v as u64).min(10_000));
        weights = Weights { fair: g("fair", weights.fair), edge: g("edge", weights.edge), hall: g("hall", weights.hall), role: g("role", weights.role), repeat: g("repeat", weights.repeat) };
    }

    let mut p = Problem {
        days,
        slots,
        rooms,
        halls,
        teachers,
        own_subject,
        homeroom,
        max_day,
        max_run,
        locks: Vec::new(),
        from: Vec::new(),
        from_gone: Vec::new(),
        seed: j.get("seed").and_then(Json::as_f64).map_or(0, |s| s.max(0.0) as u64),
        effort: j.get("effort").and_then(Json::as_f64).filter(|e| *e >= 1.0).map_or(DEFAULT_EFFORT, |e| (e as u64).min(50_000_000)),
        polls: j.get("polls").and_then(Json::as_f64).filter(|e| *e >= 1.0).map_or(DEFAULT_POLLS, |e| (e as u64).min(10_000_000)),
        weights,
        year,
        warnings,
    };
    for (i, l) in j.get("locks").and_then(Json::as_arr).unwrap_or(&[]).iter().enumerate() {
        let d = duty_from_json(l, &p).map_err(|e| format!("고정 {}번째: {e}", i + 1))?;
        p.locks.push(d);
    }
    Ok(p)
}

/// Slots named by a days-and-periods field (a teacher's `off`, a parent's `available`): a
/// cell like `12/15 1,2교시, 12/16` (day labels in `labels` for a timetable without dates), a
/// list of such cells, or `{"day", "periods"}` objects. The marks and the words as typed;
/// what does not read, or names no slot of the timetable, is a warning (`unread`,
/// `unmatched`).
fn slot_marks(field: Option<&Json>, days: &[Day], slots: &[Slot], labels: &[String], warnings: &mut Vec<String>, unread: &dyn Fn(&str) -> String, unmatched: &dyn Fn(&str) -> String) -> (Vec<bool>, String) {
    let mut marks = vec![false; slots.len()];
    let mut parts: Vec<String> = Vec::new();
    let items: Vec<Json> = match field {
        Some(Json::Arr(a)) => a.clone(),
        Some(Json::Str(s)) => vec![Json::Str(s.clone())],
        _ => Vec::new(),
    };
    for it in &items {
        let entries = match it {
            Json::Str(s) => {
                parts.push(s.trim().to_string());
                let (v, bad) = text::parse_offs(s, labels);
                for b in bad {
                    warnings.push(unread(&b));
                }
                v
            }
            Json::Obj(_) => {
                let ds = string(it.get("day").or_else(|| it.get("date")));
                let periods: Option<Vec<u32>> = match it.get("periods").or_else(|| it.get("period")) {
                    Some(Json::Arr(a)) => Some(a.iter().filter_map(num).map(|p| p as u32).collect()),
                    Some(x) => num(x).map(|p| vec![p as u32]),
                    None => None,
                };
                let date = text::parse_date(&ds);
                let label = if ds.is_empty() || date.is_some() { None } else { Some(ds.clone()) };
                let txt = match &periods {
                    Some(p) => format!("{ds} {}교시", p.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")),
                    None => ds.clone(),
                };
                parts.push(txt.trim().to_string());
                vec![text::OffEntry { date, label, periods, text: txt }]
            }
            _ => Vec::new(),
        };
        for e in entries {
            let mut hit = false;
            for (s, sl) in slots.iter().enumerate() {
                let d = &days[sl.day];
                let day_ok = match (&e.date, &e.label) {
                    (Some(x), _) => d.date.is_some_and(|y| (y.month, y.day) == (x.month, x.day)),
                    (None, Some(l)) => &d.key == l,
                    (None, None) => true,
                };
                let p_ok = e.periods.as_ref().is_none_or(|p| p.contains(&sl.period));
                if day_ok && p_ok {
                    marks[s] = true;
                    hit = true;
                }
            }
            if !hit {
                warnings.push(unmatched(&e.text));
            }
        }
    }
    (marks, parts.join(", "))
}

/// A room's `uses`: `[{"day", "period", "chief", "assistant", "subjects", "classes"}]`, one
/// per slot the room is used in, as a list over the slots. A slot not in the timetable is
/// left out with a warning; a use with no post is no use.
fn room_uses(u: &Json, name: &str, days: &[Day], slots: &[Slot], warnings: &mut Vec<String>) -> Result<Vec<Option<Use>>, String> {
    let rows = u.as_arr().ok_or_else(|| format!("고사실 {name}의 uses는 배열이에요"))?;
    let mut out: Vec<Option<Use>> = vec![None; slots.len()];
    for (i, x) in rows.iter().enumerate() {
        let day = string(x.get("day").or_else(|| x.get("date")));
        let period = x.get("period").and_then(num).filter(|p| *p >= 1.0 && *p <= 20.0).map(|p| p as u32);
        let (Some(period), false) = (period, day.is_empty()) else {
            return Err(format!("고사실 {name}의 사용 {}번째에 날짜나 교시가 없어요", i + 1));
        };
        let key = match text::parse_date(&day) {
            Some(d) => format!("{:02}-{:02}", d.month, d.day),
            None => day.clone(),
        };
        let Some(s) = slots.iter().position(|sl| days[sl.day].key == key && sl.period == period) else {
            let w = format!("고사실 {name}을(를) 쓰는 {day} {period}교시는 시험 시간표에 없어요");
            if !warnings.contains(&w) {
                warnings.push(w);
            }
            continue;
        };
        if out[s].is_some() {
            return Err(format!("고사실 {name}의 {} {}교시 사용이 두 번 나와요", days[slots[s].day].label, period));
        }
        let count = |k: &str, d: usize| x.get(k).and_then(num).map_or(d, |v| v.max(0.0) as usize).min(9);
        let (chief, assistant) = (count("chief", 1), count("assistant", 0));
        // exams as in a timetable cell: `기술·가정` is one name
        let mut subjects: Vec<String> = match x.get("subjects").or_else(|| x.get("subject")) {
            Some(Json::Arr(a)) => a.iter().flat_map(|c| text::split_exams(&string(Some(c)))).collect(),
            Some(c) => text::split_exams(&string(Some(c))),
            None => Vec::new(),
        };
        let mut seen: Vec<String> = Vec::new();
        subjects.retain(|e| !seen.contains(e) && {
            seen.push(e.clone());
            true
        });
        let mut classes: Vec<(u32, u32)> = Vec::new();
        for c in list(x.get("classes")).iter().filter_map(|c| text::class_key(c)) {
            if !classes.contains(&c) {
                classes.push(c);
            }
        }
        for e in &subjects {
            if !slots[s].exams.iter().any(|x| text::same_subject(e, &x.1) || text::same_subject(&x.1, e)) {
                let w = format!("고사실 {name}의 {} {}교시 과목 {e}은(는) 그 시간 시험 시간표에 없어요", days[slots[s].day].label, period);
                if !warnings.contains(&w) {
                    warnings.push(w);
                }
            }
        }
        if chief + assistant > 0 {
            out[s] = Some(Use { chief, assistant, subjects, classes });
        }
    }
    Ok(out)
}

/// Read `{"slot": s, "place": p, "role": "chief", "teacher": t}` (place: index into rooms
/// then corridors).
pub fn duty_from_json(l: &Json, p: &Problem) -> Result<Duty, String> {
    let teacher = l.get("teacher").and_then(Json::as_usize).filter(|&t| t < p.teachers.len()).ok_or("teacher가 명단 밖이에요")?;
    let slot = l.get("slot").and_then(Json::as_usize).filter(|&s| s < p.slots.len()).ok_or("slot이 시간표 밖이에요")?;
    let place = l.get("place").and_then(Json::as_usize).and_then(|i| p.place_at(i)).ok_or("place가 고사실·복도 밖이에요")?;
    let role = match place {
        Place::Hall(_) => Role::Hall,
        Place::Room(_) => match l.get("role").and_then(Json::as_str).and_then(Role::parse) {
            Some(Role::Hall) | None => Role::Chief,
            Some(r) => r,
        },
    };
    Ok(Duty { slot, place, role, teacher })
}

/// Write a duty as `{"slot":..,"place":..,"role":..,"teacher":..}`.
pub fn duty_json(out: &mut String, p: &Problem, d: &Duty) {
    out.push_str(&format!("{{\"slot\":{},\"place\":{},\"role\":\"{}\",\"teacher\":{}}}", d.slot, p.place_index(d.place), d.role.name(), d.teacher));
}
