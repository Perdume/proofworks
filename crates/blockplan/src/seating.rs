//! 고사실 배정: the room and the seat each student sits each exam in.
//!
//! From the 2026 2학기 기말고사 every high school seats its students in a room other than
//! their own classroom and puts two proctors in each room (교육부, 「스마트기기 활용
//! 부정행위 대응 방안」, 2026-11-24). Under 고교학점제 the students of one class sit
//! different electives, so which students share a room decides how many rooms need
//! proctors in each period. Schools seat students one of two ways ([`Mode`]): one room and
//! seat for the whole week, or a room and seat for each period, with the others sitting
//! then. Either way:
//!
//! - hard: no room holds more students than its seats; no student sits in their own
//!   classroom (the room named after their class: `2-3` for 학번 203xx) unless the school
//!   allows it;
//! - cost: the proctors the rooms need over the week. In a period, a room where an exam is
//!   sat needs [`Rules::exam_staff`] (2); a room whose students only study (their grade
//!   sits an exam then, they have none) needs [`Rules::study_staff`] (1); an empty room
//!   none;
//! - then: with one room for the week, as few (class, room) pairs as it can, so that a
//!   class moves together; room by period, as few (exam, room) pairs, so that the papers of
//!   an exam go to few rooms.
//!
//! [`bound`] says what any seating needs (seats for everyone outside their own classroom,
//! and in each period the fewest rooms that hold its sitters and everyone present, which no
//! seating beats), [`check`] judges any seating from the problem alone, and [`solve`] (a
//! greedy start that seats students with the same exam periods side by side, then
//! simulated annealing over moves and swaps of students, the cost kept exactly as the
//! checker counts it; room by period, the same for each period) keeps the best it finds.

use std::collections::BTreeMap;

use blockmodel::json::{self, Value};

use crate::exam::{ExamModel, Slot, Timetable};
use crate::export::homeroom;
use crate::josa;
use crate::solve::Status;

/// Most rooms accepted.
pub const MAX_ROOMS: usize = 500;
/// Most seats in a room.
pub const MAX_SEATS: u32 = 1000;
/// Most proctors a room may need.
pub const MAX_STAFF: u32 = 9;

/// A room exams are sat in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    /// Its name (`2-3`, `시청각실`).
    pub name: String,
    /// Seats in it.
    pub seats: u32,
}

/// How students sit the week.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One room and seat for the whole week (고사실 고정).
    Fixed,
    /// A room and seat for each period, with the others sitting then (교시마다 이동): the
    /// sitters of each period fill as few rooms as they can, but students move.
    Move,
}

impl Mode {
    /// `fixed`, `move`.
    pub fn code(self) -> &'static str {
        match self {
            Mode::Fixed => "fixed",
            Mode::Move => "move",
        }
    }

    /// For people.
    pub fn word(self) -> &'static str {
        match self {
            Mode::Fixed => "고사실 고정",
            Mode::Move => "교시마다 이동",
        }
    }
}

/// The school's rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// One room for the week, or a room for each period.
    pub mode: Mode,
    /// Students may sit in their own classroom (most schools did before 2026).
    pub own_room: bool,
    /// A student with no exam in a period their grade sits one studies in a room then (자습),
    /// so that room is in use; otherwise they are elsewhere then.
    pub study: bool,
    /// Proctors a room needs in a period an exam is sat in it (정감독 and 부감독).
    pub exam_staff: u32,
    /// Proctors a room needs in a period its students only study.
    pub study_staff: u32,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules { mode: Mode::Fixed, own_room: false, study: true, exam_staff: 2, study_staff: 1 }
    }
}

/// Rooms and rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// The rooms, in the order they are listed.
    pub rooms: Vec<Room>,
    /// The rules.
    pub rules: Rules,
}

/// Where each student sits: `place[s][k]` is the room (an index into the rooms) and the
/// seat (from 1) of student `s` in their `k`-th period present ([`SeatModel::present`]);
/// empty for a student with no exam. With [`Mode::Fixed`] a student's entries are alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seating {
    /// Per student.
    pub place: Vec<Vec<(usize, u32)>>,
}

impl Seating {
    /// Student `s`'s room and seat in period `slot` (an index into [`SeatModel::slots`]).
    pub fn at(&self, sm: &SeatModel, s: usize, slot: usize) -> Option<(usize, u32)> {
        let k = sm.present.get(s)?.iter().position(|x| x.0 == slot)?;
        self.place.get(s)?.get(k).copied()
    }
}

/// The class a room is the classroom of: `2-3`, `2-03`, `2학년 3반` and `2학년3반` give
/// `(2, 3)`; other names (`시청각실`) none.
pub fn room_class(name: &str) -> Option<(u32, u32)> {
    let t: String = name.chars().filter(|c| !c.is_whitespace()).collect();
    let (g, c) = match t.split_once('-') {
        Some(x) => x,
        None => t.split_once("학년")?,
    };
    let c = c.strip_suffix('반').unwrap_or(c);
    let digits = |x: &str, most: usize| !x.is_empty() && x.len() <= most && x.bytes().all(|b| b.is_ascii_digit());
    if !digits(g, 1) || !digits(c, 2) {
        return None;
    }
    let (g, c): (u32, u32) = (g.parse().ok()?, c.parse().ok()?);
    (g > 0 && c > 0).then_some((g, c))
}

/// A student's class from a five-digit 학번 (20305: 2학년 3반).
pub fn student_class(id: &str) -> Option<(u32, u32)> {
    room_class(&homeroom(id))
}

/// `2-3` for a class.
pub fn class_name(c: (u32, u32)) -> String {
    format!("{}-{}", c.0, c.1)
}

/// The students' classrooms (from five-digit 학번s), in order, each with `seats` seats, or
/// with as many as its class has students (the desks in it) when `seats` is `None`.
pub fn classrooms(m: &ExamModel, seats: Option<u32>) -> Vec<Room> {
    let mut by: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    for st in &m.students {
        if let Some(k) = student_class(&st.id) {
            *by.entry(k).or_insert(0) += 1;
        }
    }
    by.into_iter().map(|(c, n)| Room { name: class_name(c), seats: seats.unwrap_or(n) }).collect()
}

/// A seating problem in index form: who sits which exam in which period, who is present.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatModel {
    /// The periods of the week, in order.
    pub slots: Vec<Slot>,
    /// The rooms and the rules.
    pub setup: Setup,
    /// The class whose classroom each room is.
    pub room_class: Vec<Option<(u32, u32)>>,
    /// Each student's class.
    pub class: Vec<Option<(u32, u32)>>,
    /// Each student's exams: `(period index, exam)`, in period order.
    pub sits: Vec<Vec<(usize, usize)>>,
    /// The periods each student is in a room, in order, with whether they sit an exam then
    /// (else they study): the periods they sit, and with [`Rules::study`] the others in
    /// which their grade sits one.
    pub present: Vec<Vec<(usize, bool)>>,
}

impl SeatModel {
    /// The problem of week `m` with timetable `t` (an exam without a period is not sat).
    pub fn new(m: &ExamModel, t: &Timetable, setup: &Setup) -> SeatModel {
        let slots = m.slots();
        let index: BTreeMap<Slot, usize> = slots.iter().enumerate().map(|(i, &s)| (s, i)).collect();
        let class: Vec<Option<(u32, u32)>> = m.students.iter().map(|s| student_class(&s.id)).collect();
        let sits: Vec<Vec<(usize, usize)>> = m
            .students
            .iter()
            .map(|st| {
                let mut v: Vec<(usize, usize)> = st
                    .exams
                    .iter()
                    .filter_map(|&e| t.at.get(e).copied().flatten().and_then(|s| index.get(&s)).map(|&i| (i, e)))
                    .collect();
                v.sort_unstable();
                v
            })
            .collect();
        // the periods each grade sits an exam in
        let mut grade_sits: BTreeMap<u32, Vec<bool>> = BTreeMap::new();
        for (s, v) in sits.iter().enumerate() {
            if let Some((g, _)) = class[s] {
                let row = grade_sits.entry(g).or_insert_with(|| vec![false; slots.len()]);
                for &(i, _) in v {
                    row[i] = true;
                }
            }
        }
        let present = (0..m.students.len())
            .map(|s| {
                // (a period twice only if the timetable has the student sit two exams at once)
                let mut mine: Vec<usize> = sits[s].iter().map(|x| x.0).collect();
                mine.dedup();
                match (setup.rules.study, class[s], mine.is_empty()) {
                    (true, Some((g, _)), false) => grade_sits[&g]
                        .iter()
                        .enumerate()
                        .filter(|x| *x.1)
                        .map(|(i, _)| (i, mine.binary_search(&i).is_ok()))
                        .collect(),
                    _ => mine.iter().map(|&i| (i, true)).collect(),
                }
            })
            .collect();
        SeatModel {
            slots,
            setup: setup.clone(),
            room_class: setup.rooms.iter().map(|r| room_class(&r.name)).collect(),
            class,
            sits,
            present,
        }
    }

    /// Does student `s` need a seat (an exam in the timetable)?
    pub fn needs_seat(&self, s: usize) -> bool {
        !self.sits[s].is_empty()
    }

    /// May student `s` sit in room `r`?
    pub fn allowed(&self, s: usize, r: usize) -> bool {
        self.setup.rules.own_room || self.class[s].is_none() || self.room_class[r] != self.class[s]
    }

    /// Proctors a room needs in a period with `sitting` students sitting an exam and
    /// `present` students in it.
    pub fn staff(&self, sitting: usize, present: usize) -> u32 {
        if sitting > 0 {
            self.setup.rules.exam_staff
        } else if present > 0 {
            self.setup.rules.study_staff
        } else {
            0
        }
    }

    /// The exam student `s` sits in period `slot`.
    pub fn exam_at(&self, s: usize, slot: usize) -> Option<usize> {
        self.sits[s].iter().find(|x| x.0 == slot).map(|x| x.1)
    }
}

/// "20301 김하늘, 20302 외 3명": the first few of a list of students.
fn some(m: &ExamModel, list: &[usize]) -> String {
    const SHOWN: usize = 5;
    let mut out: Vec<String> = list
        .iter()
        .take(SHOWN)
        .map(|&s| {
            let st = &m.students[s];
            if st.name.is_empty() { st.id.clone() } else { format!("{} {}", st.id, st.name) }
        })
        .collect::<Vec<_>>();
    if list.len() > SHOWN {
        let last = out.pop().unwrap_or_default();
        out.push(format!("{last} 외 {}명", list.len() - SHOWN + 1));
    }
    out.join(", ")
}

/// Sort key that puts 20110 after 20109 and "2-10" after "2-9".
pub fn natural(s: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let (mut num, mut txt) = (String::new(), String::new());
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            if !txt.is_empty() {
                out.push((1, 0, core::mem::take(&mut txt)));
            }
            num.push(ch);
        } else {
            if !num.is_empty() {
                out.push((0, num.parse().unwrap_or(u64::MAX), core::mem::take(&mut num)));
            }
            txt.push(ch);
        }
    }
    if !num.is_empty() {
        out.push((0, num.parse().unwrap_or(u64::MAX), num));
    }
    if !txt.is_empty() {
        out.push((1, 0, txt));
    }
    out
}

// ---- what any seating needs -------------------------------------------------------------

/// One period's needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodNeed {
    /// Students sitting an exam.
    pub sitting: usize,
    /// Students in rooms (sitting, or studying while their grade sits).
    pub present: usize,
    /// The fewest rooms that seat the sitters, each out of their own classroom.
    pub exam_rooms: usize,
    /// The fewest rooms that seat everyone present, each out of their own classroom.
    pub rooms: usize,
    /// The fewest proctors.
    pub staff: u64,
}

/// What any seating needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatBound {
    /// Students who need a seat.
    pub students: usize,
    /// Seats in all rooms.
    pub seats: u64,
    /// Why no seating keeps the rules, in words (empty when one does: then a seating
    /// exists, by Hall's theorem, as each room is the classroom of at most one class).
    pub short: Vec<String>,
    /// Each period.
    pub periods: Vec<PeriodNeed>,
    /// The fewest proctors any seating needs over the week: in each period, an exam room's
    /// for each of the fewest rooms that seat its sitters and a study room's for each more
    /// of the fewest that seat everyone present (seating room by period meets it unless the
    /// two sets of rooms clash).
    pub cost: u64,
}

/// Students of `list` (with their classes) that seats short or own classrooms leave out, in
/// words, with `when` ("" or "7/6(화) 1교시: ") in front.
fn short_of(sm: &SeatModel, list: &[usize], seats: u64, when: &str, out: &mut Vec<String>) {
    if seats < list.len() as u64 {
        out.push(format!("{when}앉을 학생은 {}명인데 좌석은 {seats}개예요", list.len()));
        return;
    }
    if sm.setup.rules.own_room {
        return;
    }
    let mut size: BTreeMap<(u32, u32), u64> = BTreeMap::new();
    for &s in list {
        if let Some(c) = sm.class[s] {
            *size.entry(c).or_insert(0) += 1;
        }
    }
    for (c, k) in size {
        let own: u64 = (0..sm.setup.rooms.len())
            .filter(|&r| sm.room_class[r] == Some(c))
            .map(|r| u64::from(sm.setup.rooms[r].seats))
            .sum();
        if k > seats - own {
            out.push(format!(
                "{when}{}반 학생 {k}명이 앉을 좌석이 자기 반 교실을 빼면 {}개뿐이에요",
                class_name(c),
                seats - own
            ));
        }
    }
}

/// The fewest rooms that seat `total` students, `rooms` giving each room's seats and the
/// students of the class whose classroom it is (who may not sit there): a set of rooms does
/// when its seats hold everyone and, for each room in it, the others hold that room's
/// class (Hall's condition, as each room keeps out at most one class). For each bound on
/// the largest such need, the biggest rooms within it; none when no set does.
fn fewest_rooms(rooms: &[(u64, u64)], total: u64) -> Option<usize> {
    if total == 0 {
        return Some(0);
    }
    let mut order: Vec<usize> = (0..rooms.len()).collect();
    order.sort_by(|&a, &b| rooms[b].0.cmp(&rooms[a].0).then(a.cmp(&b)));
    let mut tops: Vec<u64> = rooms.iter().filter(|r| r.1 > 0).map(|r| r.0 + r.1).collect();
    tops.push(0);
    tops.sort_unstable();
    tops.dedup();
    let mut best: Option<usize> = None;
    for top in tops {
        let need = total.max(top);
        let (mut sum, mut k) = (0u64, 0usize);
        for &r in &order {
            if sum >= need || best.is_some_and(|b| k >= b) {
                break;
            }
            if rooms[r].1 == 0 || rooms[r].0 + rooms[r].1 <= top {
                sum += rooms[r].0;
                k += 1;
            }
        }
        if sum >= need && best.is_none_or(|b| k < b) {
            best = Some(k);
        }
    }
    best
}

/// What any seating of `sm` (the problem of week `m`) needs.
pub fn bound(m: &ExamModel, sm: &SeatModel) -> SeatBound {
    let rules = sm.setup.rules;
    let nr = sm.setup.rooms.len();
    let seats: u64 = sm.setup.rooms.iter().map(|r| u64::from(r.seats)).sum();
    let n = sm.class.len();
    let students = (0..n).filter(|&s| sm.needs_seat(s)).count();
    let mut sitting = vec![0usize; sm.slots.len()];
    let mut present: Vec<Vec<usize>> = vec![Vec::new(); sm.slots.len()];
    for (s, list) in sm.present.iter().enumerate() {
        for &(i, sits) in list {
            present[i].push(s);
            if sits {
                sitting[i] += 1;
            }
        }
    }
    // each room's seats and, but where students may sit in their own classrooms, how many
    // of `list` its class has
    let rooms_for = |list: &mut dyn Iterator<Item = usize>| -> Vec<(u64, u64)> {
        let mut by: BTreeMap<(u32, u32), u64> = BTreeMap::new();
        if !rules.own_room {
            for s in list {
                if let Some(c) = sm.class[s] {
                    *by.entry(c).or_insert(0) += 1;
                }
            }
        }
        (0..nr)
            .map(|r| {
                let mine = sm.room_class[r].and_then(|c| by.get(&c)).copied().unwrap_or(0);
                (u64::from(sm.setup.rooms[r].seats), mine)
            })
            .collect()
    };
    let (e, d) = (u64::from(rules.exam_staff), u64::from(rules.study_staff));
    let periods: Vec<PeriodNeed> = (0..sm.slots.len())
        .map(|i| {
            let sitters = rooms_for(&mut present[i].iter().copied().filter(|&s| sm.exam_at(s, i).is_some()));
            let all = rooms_for(&mut present[i].iter().copied());
            let a = fewest_rooms(&sitters, sitting[i] as u64).unwrap_or(nr);
            let b = fewest_rooms(&all, present[i].len() as u64).unwrap_or(nr).max(a);
            let staff = if e >= d { e * a as u64 + d * (b - a) as u64 } else { e * b as u64 };
            PeriodNeed { sitting: sitting[i], present: present[i].len(), exam_rooms: a, rooms: b, staff }
        })
        .collect();
    let mut short = Vec::new();
    if students > 0 && nr == 0 {
        short.push(String::from("고사실이 없어요"));
    } else {
        match rules.mode {
            Mode::Fixed => {
                let list: Vec<usize> = (0..n).filter(|&s| sm.needs_seat(s)).collect();
                short_of(sm, &list, seats, "", &mut short);
            }
            Mode::Move => {
                for (i, list) in present.iter().enumerate() {
                    short_of(sm, list, seats, &format!("{}: ", m.slot_name(sm.slots[i])), &mut short);
                }
            }
        }
    }
    let cost = periods.iter().map(|p| p.staff).sum();
    SeatBound { students, seats, short, periods, cost }
}

// ---- the checker --------------------------------------------------------------------------

/// A room in one period.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomUse {
    /// Period index.
    pub slot: usize,
    /// The exams sat in it, with their sitters, in exam order.
    pub exams: Vec<(usize, usize)>,
    /// Students studying in it.
    pub study: usize,
    /// Proctors it needs.
    pub staff: u32,
}

/// The checker's verdict on a seating.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatReport {
    /// Broken rules, in words (empty: the seating keeps every rule).
    pub problems: Vec<String>,
    /// Proctors the rooms need over the week.
    pub cost: u64,
    /// With one room for the week, the (class, room) pairs (one a class when every class
    /// sits together); room by period, the (exam, room) pairs over the periods (one an exam
    /// when each exam is sat in one room).
    pub spread: usize,
    /// Students seated in each room (over the week).
    pub counts: Vec<usize>,
    /// Each room's periods in use.
    pub uses: Vec<Vec<RoomUse>>,
    /// Proctors the rooms need in each period.
    pub staff: Vec<u64>,
}

impl SeatReport {
    /// Does the seating keep every rule?
    pub fn ok(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Judge seating `x` of `sm` (for week `m`, whose names go in the words).
pub fn check(m: &ExamModel, sm: &SeatModel, x: &Seating) -> SeatReport {
    let rooms = &sm.setup.rooms;
    let fixed = sm.setup.rules.mode == Mode::Fixed;
    let (nr, ns, n) = (rooms.len(), sm.slots.len(), sm.class.len());
    let mut problems: Vec<String> = Vec::new();
    let mut say = |p: String| {
        if !problems.contains(&p) {
            problems.push(p);
        }
    };
    if x.place.len() != n {
        say(format!("학생이 {n}명인데 자리는 {}명 것이에요", x.place.len()));
    }
    let empty: Vec<(usize, u32)> = Vec::new();
    let place = |s: usize| x.place.get(s).unwrap_or(&empty);
    let (mut unseated, mut partial, mut moved, mut own) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for s in 0..n {
        let p = place(s);
        if p.is_empty() {
            if sm.needs_seat(s) {
                unseated.push(s);
            }
            continue;
        }
        if p.len() != sm.present[s].len() || p.iter().any(|e| e.0 >= nr) {
            partial.push(s);
            continue;
        }
        if fixed && p.iter().any(|e| *e != p[0]) {
            moved.push(s);
        }
        if p.iter().any(|e| !sm.allowed(s, e.0)) {
            own.push(s);
        }
    }
    if !unseated.is_empty() {
        say(format!("고사실이 없는 학생 {}명: {}", unseated.len(), some(m, &unseated)));
    }
    if !partial.is_empty() {
        say(format!("시험·자습 교시 가운데 자리가 빠진 학생 {}명: {}", partial.len(), some(m, &partial)));
    }
    if !moved.is_empty() {
        say(format!("고사실 고정인데 자리가 바뀌는 학생 {}명: {}", moved.len(), some(m, &moved)));
    }
    if !own.is_empty() {
        say(format!("자기 반 교실에서 시험 보는 학생 {}명: {}", own.len(), some(m, &own)));
    }
    // who sits where in each period
    let mut cells: Vec<Vec<Vec<(usize, u32)>>> = vec![vec![Vec::new(); ns]; nr];
    for s in 0..n {
        let p = place(s);
        if p.len() != sm.present[s].len() || p.iter().any(|e| e.0 >= nr) {
            continue;
        }
        for (k, &(i, _)) in sm.present[s].iter().enumerate() {
            cells[p[k].0][i].push((s, p[k].1));
        }
    }
    let mut counts = vec![0usize; nr];
    for (r, row) in cells.iter().enumerate() {
        let room = &rooms[r];
        let mut week: BTreeMap<usize, u32> = BTreeMap::new();
        for (i, cell) in row.iter().enumerate() {
            if !fixed && cell.len() as u64 > u64::from(room.seats) {
                say(format!(
                    "{} 고사실 {}: {}명인데 좌석은 {}개예요",
                    room.name,
                    m.slot_name(sm.slots[i]),
                    cell.len(),
                    room.seats
                ));
            }
            let mut by_seat: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            for &(s, seat) in cell {
                week.insert(s, seat);
                by_seat.entry(seat).or_default().push(s);
            }
            for (seat, who) in by_seat {
                if seat == 0 || seat > room.seats {
                    say(format!("{} 고사실의 좌석 번호는 1부터 {}까지인데 {seat}번이 있어요", room.name, room.seats));
                } else if who.len() > 1 && !fixed {
                    say(format!("{} 고사실 {seat}번 좌석에 {}명이 앉아요: {}", room.name, who.len(), some(m, &who)));
                }
            }
        }
        counts[r] = week.len();
        if fixed {
            if week.len() as u64 > u64::from(room.seats) {
                say(format!("{} 고사실에 {}명인데 좌석은 {}개예요", room.name, week.len(), room.seats));
            }
            let mut by_seat: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            for (&s, &seat) in &week {
                by_seat.entry(seat).or_default().push(s);
            }
            for (seat, who) in by_seat {
                if who.len() > 1 && seat > 0 && seat <= room.seats {
                    say(format!("{} 고사실 {seat}번 좌석에 {}명이 앉아요: {}", room.name, who.len(), some(m, &who)));
                }
            }
        }
    }
    let mut cost = 0u64;
    let mut staff = vec![0u64; ns];
    let mut uses = Vec::with_capacity(nr);
    let mut pairs: Vec<(usize, usize, usize)> = Vec::new();
    for (r, row) in cells.iter().enumerate() {
        let mut mine = Vec::new();
        for (i, cell) in row.iter().enumerate() {
            let mut exams: BTreeMap<usize, usize> = BTreeMap::new();
            let mut study = 0;
            for &(s, _) in cell {
                match sm.exam_at(s, i) {
                    Some(e) => *exams.entry(e).or_insert(0) += 1,
                    None => study += 1,
                }
            }
            let sitting: usize = exams.values().sum();
            let k = sm.staff(sitting, cell.len());
            if k > 0 {
                cost += u64::from(k);
                staff[i] += u64::from(k);
                if !fixed {
                    pairs.extend(exams.keys().map(|&e| (i, e, r)));
                }
                mine.push(RoomUse { slot: i, exams: exams.into_iter().collect(), study, staff: k });
            }
        }
        uses.push(mine);
    }
    if fixed {
        for s in 0..n {
            if let (Some(c), Some(&(r, _))) = (sm.class[s], place(s).first()) {
                pairs.push((c.0 as usize, c.1 as usize, r));
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    SeatReport { problems, cost, spread: pairs.len(), counts, uses, staff }
}

/// The seating that puts student `s` in `room[s]` for the whole week, the seats of each
/// room numbered 1, 2, ... in 학번 order.
pub fn fixed_seating(m: &ExamModel, sm: &SeatModel, room: &[Option<usize>]) -> Seating {
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (s, r) in room.iter().enumerate() {
        if let Some(r) = r {
            members.entry(*r).or_default().push(s);
        }
    }
    let mut place = vec![Vec::new(); sm.class.len()];
    for (&r, list) in members.iter_mut() {
        list.sort_by(|&a, &b| natural(&m.students[a].id).cmp(&natural(&m.students[b].id)).then(a.cmp(&b)));
        for (k, &s) in list.iter().enumerate() {
            place[s] = vec![(r, k as u32 + 1); sm.present[s].len()];
        }
    }
    Seating { place }
}

// ---- solving -------------------------------------------------------------------------------

/// How long to search.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeatOptions {
    /// Seconds by the clock.
    pub seconds: f64,
    /// A deterministic budget instead, in thousands of moves (tests and the CLI).
    pub polls: Option<u64>,
}

/// A solve's answer.
#[derive(Clone, Debug)]
pub struct SeatSolved {
    /// [`Status::Optimal`]: no seating needs fewer proctors (the cost meets the bound);
    /// [`Status::Best`]: the best found; [`Status::NoPlan`]: no seating keeps the rules.
    pub status: Status,
    /// The seating (absent for [`Status::NoPlan`]).
    pub seating: Option<Seating>,
    /// The checker's verdict on it.
    pub report: Option<SeatReport>,
    /// Its cost: proctors over the week.
    pub cost: Option<u64>,
    /// What any seating needs.
    pub bound: SeatBound,
    /// The greedy start's cost, to show what the search bought.
    pub start: Option<u64>,
    /// Moves tried.
    pub moves: u64,
    /// Milliseconds spent.
    pub elapsed_ms: f64,
}

/// Weight of a proctor against the guides of the search (one student out of place, one
/// more pair), so that proctors always come first.
const PER_STAFF: i64 = 64;

/// xorshift64*: the same numbers everywhere.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (((self.next() >> 32) * n as u64) >> 32) as usize
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// What the search lowers besides the proctors: first how far the rooms are from pure
/// (proctors only drop when a room's last sitter or last student of a period leaves, so
/// the search needs a slope to get there), then the (group, room) pairs (by swaps of
/// students alike, which keep the proctors).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Guide {
    Pure,
    Together,
}

/// No group: a student who adds no pair.
const NO_GROUP: usize = usize::MAX;

/// The search state over students `who` (`who[i]` is student `who[i]` of the week), each
/// with one room over the periods they are present: the rooms' members, per room and
/// period the sitters and the students present, from which the cost is kept as the checker
/// counts it, per room its impurity (over the periods, the smaller side of sitting or not
/// and of present or not), and the (group, room) pairs, `group[i]` being the class (one
/// room for the week) or the exam (one period).
struct Search<'a> {
    sm: &'a SeatModel,
    ns: usize,
    nr: usize,
    who: Vec<usize>,
    group: Vec<usize>,
    seats: Vec<usize>,
    at: Vec<usize>,
    members: Vec<Vec<usize>>,
    pos: Vec<usize>,
    sit: Vec<u32>,
    here: Vec<u32>,
    pairs: Vec<u32>,
    impure: Vec<i64>,
    /// Students alike (the same periods present and sitting): swapping two of them keeps
    /// the cost.
    kind: Vec<usize>,
    kinds: Vec<Vec<usize>>,
    /// The students of each group.
    by_group: Vec<Vec<usize>>,
    cost: i64,
    splits: i64,
}

impl<'a> Search<'a> {
    fn new(sm: &'a SeatModel, who: &[usize], group: &[usize], groups: usize, at: &[usize]) -> Search<'a> {
        let nr = sm.setup.rooms.len();
        let ns = sm.slots.len();
        let mut alike: BTreeMap<&[(usize, bool)], usize> = BTreeMap::new();
        let kind: Vec<usize> = who
            .iter()
            .map(|&s| {
                let n = alike.len();
                *alike.entry(sm.present[s].as_slice()).or_insert(n)
            })
            .collect();
        let mut kinds = vec![Vec::new(); alike.len()];
        for (i, &k) in kind.iter().enumerate() {
            kinds[k].push(i);
        }
        let mut by_group = vec![Vec::new(); groups];
        for (i, &g) in group.iter().enumerate() {
            if let Some(list) = by_group.get_mut(g) {
                list.push(i);
            }
        }
        let mut x = Search {
            sm,
            ns,
            nr,
            who: who.to_vec(),
            group: group.to_vec(),
            seats: sm.setup.rooms.iter().map(|r| r.seats as usize).collect(),
            at: vec![0; who.len()],
            members: vec![Vec::new(); nr],
            pos: vec![0; who.len()],
            sit: vec![0; nr * ns],
            here: vec![0; nr * ns],
            pairs: vec![0; groups * nr],
            impure: vec![0; nr],
            kind,
            kinds,
            by_group,
            cost: 0,
            splits: 0,
        };
        for (i, &r) in at.iter().enumerate() {
            x.put(i, r);
        }
        for r in 0..nr {
            x.impure[r] = x.impurity_of(r);
        }
        x
    }

    fn staff(&self, k: usize) -> i64 {
        i64::from(self.sm.staff(self.sit[k] as usize, self.here[k] as usize))
    }

    fn impurity_of(&self, r: usize) -> i64 {
        let c = self.members[r].len() as u32;
        let row = r * self.ns..(r + 1) * self.ns;
        self.sit[row.clone()].iter().zip(&self.here[row]).map(|(&s, &h)| i64::from(s.min(c - s) + h.min(c - h))).sum()
    }

    /// Seat `i` in room `r` (it has no room yet); returns the change of (cost, splits).
    fn put(&mut self, i: usize, r: usize) -> (i64, i64) {
        let (mut dc, mut ds) = (0, 0);
        for &(t, sits) in &self.sm.present[self.who[i]] {
            let k = r * self.ns + t;
            let before = self.staff(k);
            self.here[k] += 1;
            if sits {
                self.sit[k] += 1;
            }
            dc += self.staff(k) - before;
        }
        if self.group[i] != NO_GROUP {
            let k = self.group[i] * self.nr + r;
            self.pairs[k] += 1;
            if self.pairs[k] == 1 {
                ds += 1;
            }
        }
        self.at[i] = r;
        self.pos[i] = self.members[r].len();
        self.members[r].push(i);
        self.cost += dc;
        self.splits += ds;
        (dc, ds)
    }

    /// Take `i` out of its room; returns the change of (cost, splits).
    fn take(&mut self, i: usize) -> (i64, i64) {
        let r = self.at[i];
        let (mut dc, mut ds) = (0, 0);
        for &(t, sits) in &self.sm.present[self.who[i]] {
            let k = r * self.ns + t;
            let before = self.staff(k);
            self.here[k] -= 1;
            if sits {
                self.sit[k] -= 1;
            }
            dc += self.staff(k) - before;
        }
        if self.group[i] != NO_GROUP {
            let k = self.group[i] * self.nr + r;
            self.pairs[k] -= 1;
            if self.pairs[k] == 0 {
                ds -= 1;
            }
        }
        let p = self.pos[i];
        self.members[r].swap_remove(p);
        if let Some(&moved) = self.members[r].get(p) {
            self.pos[moved] = p;
        }
        self.cost += dc;
        self.splits += ds;
        (dc, ds)
    }

    /// Move `i` to room `r`; returns the change of the value under `guide` (proctors
    /// first).
    fn shift(&mut self, i: usize, r: usize, guide: Guide) -> i64 {
        let a = self.at[i];
        let (c1, s1) = self.take(i);
        let (c2, s2) = self.put(i, r);
        let before = self.impure[a] + self.impure[r];
        self.impure[a] = self.impurity_of(a);
        self.impure[r] = self.impurity_of(r);
        let di = self.impure[a] + self.impure[r] - before;
        (c1 + c2) * PER_STAFF
            + match guide {
                Guide::Pure => di,
                Guide::Together => s1 + s2,
            }
    }

    fn allowed(&self, i: usize, r: usize) -> bool {
        self.sm.allowed(self.who[i], r)
    }

    /// Swap the students of rooms `a` and `b` when each fits the other's seats and rules:
    /// who sits with whom stays, and so does the value, but a room left empty can then take
    /// students from elsewhere (a period's exam moving whole to a bigger room).
    fn swap_rooms(&mut self, a: usize, b: usize, guide: Guide) {
        let (ma, mb) = (self.members[a].clone(), self.members[b].clone());
        if ma.len() > self.seats[b]
            || mb.len() > self.seats[a]
            || !ma.iter().all(|&i| self.allowed(i, b))
            || !mb.iter().all(|&i| self.allowed(i, a))
        {
            return;
        }
        for &i in &ma {
            self.shift(i, b, guide);
        }
        for &i in &mb {
            self.shift(i, a, guide);
        }
    }

    /// Bring the group of student `i` (its class, or the exam of the period) together in
    /// room `c`: each of the others moves there, to a free seat or in place of one of its
    /// students outside the group, who moves to the room the other left; kept by the
    /// Metropolis rule as one move (one at a time, the proctors would rise on the way).
    fn gather(&mut self, i: usize, c: usize, temp: f64, guide: Guide, rng: &mut Rng) {
        let g = self.group[i];
        let Some(list) = self.by_group.get(g) else { return };
        let list: Vec<usize> = list.iter().copied().filter(|&k| self.at[k] != c).collect();
        if list.is_empty() || !list.iter().all(|&k| self.allowed(k, c)) {
            return;
        }
        let mut done: Vec<(usize, usize)> = Vec::with_capacity(2 * list.len());
        let mut dv = 0;
        for k in list {
            let a = self.at[k];
            if self.members[c].len() < self.seats[c] {
                dv += self.shift(k, c, guide);
                done.push((k, a));
                continue;
            }
            // a few tries at a student of c who may leave for a
            let row = &self.members[c];
            let Some(j) = (0..8).map(|_| row[rng.below(row.len())]).find(|&j| self.group[j] != g && self.allowed(j, a))
            else {
                dv = i64::MAX;
                break;
            };
            dv += self.shift(k, c, guide) + self.shift(j, a, guide);
            done.push((k, a));
            done.push((j, c));
        }
        if dv == i64::MAX || dv > 0 && rng.unit() >= (-(dv as f64) / temp).exp() {
            for &(k, from) in done.iter().rev() {
                self.shift(k, from, guide);
            }
        }
    }

    /// One move at temperature `temp`: a student to another room with a free seat; or into
    /// a full room, whose student it takes the place of moves on to a third room's free
    /// seat, or to that third room, one of whose students moves to the first room, or back
    /// to the first room (two swapped); kept by the Metropolis rule. Now and then instead
    /// the students of two rooms are swapped, or a group brought together.
    fn step(&mut self, temp: f64, guide: Guide, rng: &mut Rng) {
        if self.nr > 1 && rng.below(16) == 0 {
            let (a, b) = (rng.below(self.nr), rng.below(self.nr));
            if a != b {
                self.swap_rooms(a, b, guide);
            }
            return;
        }
        if self.nr > 1 && rng.below(16) == 0 {
            let i = rng.below(self.at.len());
            // to the room of one of the group, or any room
            let c = match self.by_group.get(self.group[i]) {
                Some(list) if rng.below(2) == 0 => self.at[list[rng.below(list.len())]],
                _ => rng.below(self.nr),
            };
            self.gather(i, c, temp, guide, rng);
            return;
        }
        let i = rng.below(self.at.len());
        let a = self.at[i];
        let b = rng.below(self.nr);
        if b == a || !self.allowed(i, b) {
            return;
        }
        let keep = |dv: i64, rng: &mut Rng| dv <= 0 || rng.unit() < (-(dv as f64) / temp).exp();
        if self.members[b].len() < self.seats[b] {
            let dv = self.shift(i, b, guide);
            if !keep(dv, rng) {
                self.shift(i, a, guide);
            }
            return;
        }
        if self.members[b].is_empty() {
            return;
        }
        let j = self.members[b][rng.below(self.members[b].len())];
        let kind = if self.nr > 2 { rng.below(3) } else { 2 };
        if kind < 2 {
            let c = rng.below(self.nr);
            if c == a || c == b || !self.allowed(j, c) {
                return;
            }
            if kind == 0 {
                // i to b, j on to a free seat in c
                if self.members[c].len() >= self.seats[c] {
                    return;
                }
                let dv = self.shift(i, b, guide) + self.shift(j, c, guide);
                if !keep(dv, rng) {
                    self.shift(j, b, guide);
                    self.shift(i, a, guide);
                }
                return;
            }
            // i to b, j to c, k from c to a
            if self.members[c].is_empty() {
                return;
            }
            let k = self.members[c][rng.below(self.members[c].len())];
            if !self.allowed(k, a) {
                return;
            }
            let dv = self.shift(i, b, guide) + self.shift(j, c, guide) + self.shift(k, a, guide);
            if !keep(dv, rng) {
                self.shift(k, c, guide);
                self.shift(j, b, guide);
                self.shift(i, a, guide);
            }
            return;
        }
        if !self.allowed(j, a) || self.group[i] == self.group[j] && self.kind[i] == self.kind[j] {
            return;
        }
        let dv = self.shift(i, b, guide) + self.shift(j, a, guide);
        if !keep(dv, rng) {
            self.shift(j, b, guide);
            self.shift(i, a, guide);
        }
    }

    /// Swap two students alike from different rooms at temperature `temp` (for fewer
    /// pairs; the cost stays).
    fn step_alike(&mut self, temp: f64, rng: &mut Rng) {
        let i = rng.below(self.at.len());
        let list = &self.kinds[self.kind[i]];
        let j = list[rng.below(list.len())];
        let (a, b) = (self.at[i], self.at[j]);
        if a == b || self.group[i] == self.group[j] || !self.allowed(i, b) || !self.allowed(j, a) {
            return;
        }
        let dv = self.shift(i, b, Guide::Together) + self.shift(j, a, Guide::Together);
        if dv > 0 && rng.unit() >= (-(dv as f64) / temp).exp() {
            self.shift(j, b, Guide::Together);
            self.shift(i, a, Guide::Together);
        }
    }

    /// `k` random moves or swaps, whatever they cost (the rules still kept).
    fn kick(&mut self, k: usize, rng: &mut Rng) {
        let mut left = k;
        for _ in 0..k * 8 {
            if left == 0 {
                return;
            }
            let i = rng.below(self.at.len());
            let (a, b) = (self.at[i], rng.below(self.nr));
            if b == a || !self.allowed(i, b) {
                continue;
            }
            if self.members[b].len() < self.seats[b] {
                self.shift(i, b, Guide::Pure);
            } else {
                let j = self.members[b][rng.below(self.members[b].len())];
                if !self.allowed(j, a) {
                    continue;
                }
                self.shift(i, b, Guide::Pure);
                self.shift(j, a, Guide::Pure);
            }
            left -= 1;
        }
    }

    fn value(&self) -> (i64, i64) {
        (self.cost, self.splits)
    }
}

/// A greedy seating of `who` in `order`, filling the rooms in the order `rooms`; a student
/// whose own classroom the next room is waits for the one after. A student left over (only
/// their own classroom has seats left) takes the place of a student of another class, who
/// moves to that seat; Hall's condition, checked by [`bound`], makes sure one exists.
fn fill(sm: &SeatModel, who: &[usize], order: &[usize], rooms: &[usize]) -> Option<Vec<usize>> {
    let nr = sm.setup.rooms.len();
    let seats = |r: usize| sm.setup.rooms[r].seats as usize;
    let mut at = vec![usize::MAX; who.len()];
    let mut count = vec![0usize; nr];
    let mut queue: std::collections::VecDeque<usize> = order.iter().copied().collect();
    for &r in rooms {
        let mut waiting = Vec::new();
        while count[r] < seats(r) {
            let Some(i) = queue.pop_front() else { break };
            if sm.allowed(who[i], r) {
                at[i] = r;
                count[r] += 1;
            } else {
                waiting.push(i);
            }
        }
        for i in waiting.into_iter().rev() {
            queue.push_front(i);
        }
    }
    for i in queue {
        if let Some(&r) = rooms.iter().find(|&&r| count[r] < seats(r) && sm.allowed(who[i], r)) {
            at[i] = r;
            count[r] += 1;
            continue;
        }
        // only rooms it may not use have seats: swap with someone who may sit there
        let free: Vec<usize> = (0..nr).filter(|&r| count[r] < seats(r)).collect();
        let mut done = false;
        'find: for &f in &free {
            for j in 0..who.len() {
                let r = at[j];
                if r != usize::MAX && r != f && sm.allowed(who[i], r) && sm.allowed(who[j], f) {
                    at[j] = f;
                    count[f] += 1;
                    at[i] = r;
                    done = true;
                    break 'find;
                }
            }
        }
        if !done {
            return None;
        }
    }
    Some(at)
}

/// The greedy start: the students in order (one room for the week: of grade, periods
/// present and group; one period: the sitters by exam, the biggest first, then those
/// studying, each by class), [`fill`]ed into the rooms taken from each place in `rooms` in
/// turn (with classrooms in order, the first grade into the second grade's classrooms and
/// so on keeps students out of their own classrooms without splitting the grades), keeping
/// the cheapest.
fn greedy(
    sm: &SeatModel,
    who: &[usize],
    group: &[usize],
    groups: usize,
    rooms: &[usize],
    period: bool,
) -> Option<(Vec<usize>, (i64, i64))> {
    if who.is_empty() {
        return Some((Vec::new(), (0, 0)));
    }
    let nr = rooms.len();
    let mut order: Vec<usize> = (0..who.len()).collect();
    if period {
        let mut size = vec![0usize; groups];
        for &g in group.iter().filter(|&&g| g != NO_GROUP) {
            size[g] += 1;
        }
        let key = |i: usize| {
            let g = group[i];
            (g == NO_GROUP, core::cmp::Reverse(size.get(g).copied().unwrap_or(0)), g, sm.class[who[i]])
        };
        order.sort_by(|&a, &b| key(a).cmp(&key(b)).then(a.cmp(&b)));
    } else {
        let key = |i: usize| (sm.class[who[i]].map_or(u32::MAX, |c| c.0), &sm.present[who[i]], group[i]);
        order.sort_by(|&a, &b| key(a).cmp(&key(b)).then(a.cmp(&b)));
    }
    let mut best: Option<((i64, i64), Vec<usize>)> = None;
    for shift in 0..nr {
        let turn: Vec<usize> = (0..nr).map(|k| rooms[(k + shift) % nr]).collect();
        let Some(at) = fill(sm, who, &order, &turn) else { continue };
        let v = Search::new(sm, who, group, groups, &at).value();
        if best.as_ref().is_none_or(|b| v < b.0) {
            best = Some((v, at));
        }
    }
    best.map(|b| (b.1, b.0))
}

/// What [`anneal`] found.
struct Found {
    at: Vec<usize>,
    value: (i64, i64),
    moves: u64,
}

/// Simulated annealing from seating `start` until `stop` says the time is up (given the
/// moves made, it answers the share of the time spent): four fifths toward pure rooms (from
/// the best seating, shaken, when stuck), then a fifth (or as soon as the cost meets
/// `floor`) to lower the pairs. `better` gets each lower cost, at most every 4,096 moves.
#[allow(clippy::too_many_arguments)]
fn anneal(
    sm: &SeatModel,
    who: &[usize],
    group: &[usize],
    groups: usize,
    start: Vec<usize>,
    floor: i64,
    seed: u64,
    stop: &mut dyn FnMut(u64) -> f64,
    better: &mut dyn FnMut(i64),
) -> Found {
    let mut x = Search::new(sm, who, group, groups, &start);
    let mut out = Found { value: x.value(), at: start, moves: 0 };
    let fewest = group.iter().filter(|&&g| g != NO_GROUP).collect::<std::collections::BTreeSet<_>>().len() as i64;
    if who.is_empty() || x.nr < 2 || out.value.0 <= floor && out.value.1 <= fewest {
        return out;
    }
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ seed ^ (who.len() as u64) ^ ((x.nr as u64) << 24));
    let mut told = out.value.0;
    let (mut frac, mut it, mut last) = (0.0f64, 0u64, 0u64);
    let mut together: Option<f64> = None;
    // stuck for this many moves: start again from the best seating, shaken
    let patience = 200 * who.len() as u64 + 2_000;
    loop {
        if it % 256 == 0 {
            frac = stop(it);
            if frac >= 1.0 || out.value.0 <= floor && out.value.1 <= fewest {
                break;
            }
            if it % 4096 == 0 && out.value.0 < told {
                better(out.value.0);
                told = out.value.0;
            }
            if together.is_none() && (frac >= 0.8 || out.value.0 <= floor) {
                together = Some(frac);
                x = Search::new(sm, who, group, groups, &out.at);
                last = it;
            } else if together.is_none() && it - last > patience {
                x = Search::new(sm, who, group, groups, &out.at);
                x.kick(2 + who.len() / 64, &mut rng);
                last = it;
            }
        }
        it += 1;
        match together {
            None => x.step(0.6 * (1.0 - frac / 0.8) + 0.05, Guide::Pure, &mut rng),
            Some(f0) => {
                let temp = 0.15 * (1.0 - (frac - f0) / (1.0 - f0).max(1e-9)) + 0.02;
                if it % 2 == 0 {
                    x.step_alike(temp, &mut rng);
                } else {
                    x.step(temp, Guide::Together, &mut rng);
                }
            }
        }
        if x.value() < out.value {
            out.value = x.value();
            out.at.clone_from(&x.at);
            last = it;
        }
    }
    if out.value.0 < told {
        better(out.value.0);
    }
    out.moves = it;
    out
}

/// One period's part of a seating room by period: the problem with only that period, the
/// students present then and their groups (the exam they sit; none for those studying).
struct Part {
    sm: SeatModel,
    who: Vec<usize>,
    group: Vec<usize>,
}

fn part(sm: &SeatModel, i: usize) -> Part {
    let mut sub = sm.clone();
    for p in &mut sub.present {
        p.retain(|x| x.0 == i);
    }
    for v in &mut sub.sits {
        v.retain(|x| x.0 == i);
    }
    let who: Vec<usize> = (0..sm.class.len()).filter(|&s| !sub.present[s].is_empty()).collect();
    let group = who.iter().map(|&s| sm.exam_at(s, i).unwrap_or(NO_GROUP)).collect();
    Part { sm: sub, who, group }
}

/// Seat the students of week `m` (problem `sm`) for `o`'s budget. With one room for the
/// week: a greedy start, then simulated annealing over all the students, their classes as
/// the groups, the seats of each room numbered in 학번 order. Room by period: the same for
/// each period in turn (a share of the budget each, by its students, for the periods the
/// start leaves room to better), its students present then, their exams as the groups, the
/// seats of each room numbered by exam and 학번 (those studying last). `progress` gets the
/// proctors of the start, then of each better seating.
pub fn solve(
    m: &ExamModel,
    sm: &SeatModel,
    o: &SeatOptions,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(u64),
) -> SeatSolved {
    let t0 = now();
    let b = bound(m, sm);
    let mut out = SeatSolved {
        status: Status::NoPlan,
        seating: None,
        report: None,
        cost: None,
        bound: b,
        start: None,
        moves: 0,
        elapsed_ms: 0.0,
    };
    if !out.bound.short.is_empty() {
        out.elapsed_ms = now() - t0;
        return out;
    }
    let n = sm.class.len();
    let nr = sm.setup.rooms.len();
    let rooms: Vec<usize> = (0..nr).collect();
    let budget = o.polls.map(|p| p.saturating_mul(1000));
    let span = (o.seconds * 1000.0).max(1.0);
    let seating = match sm.setup.rules.mode {
        Mode::Fixed => {
            let who: Vec<usize> = (0..n).filter(|&s| sm.needs_seat(s)).collect();
            let mut classes: Vec<(u32, u32)> = who.iter().filter_map(|&s| sm.class[s]).collect();
            classes.sort_unstable();
            classes.dedup();
            let group: Vec<usize> = who
                .iter()
                .map(|&s| sm.class[s].and_then(|c| classes.binary_search(&c).ok()).unwrap_or(NO_GROUP))
                .collect();
            let Some((start, (cost, _))) = greedy(sm, &who, &group, classes.len(), &rooms, false) else {
                out.status = Status::NotFound;
                out.elapsed_ms = now() - t0;
                return out;
            };
            out.start = Some(cost as u64);
            progress(cost as u64);
            let mut stop = |it: u64| match budget {
                Some(total) => it as f64 / total.max(1) as f64,
                None => (now() - t0) / span,
            };
            let mut report = |c: i64| progress(c as u64);
            let floor = out.bound.cost as i64;
            let f = anneal(sm, &who, &group, classes.len(), start, floor, 0, &mut stop, &mut report);
            out.moves = f.moves;
            let mut room = vec![None; n];
            for (i, &s) in who.iter().enumerate() {
                room[s] = Some(f.at[i]);
            }
            fixed_seating(m, sm, &room)
        }
        Mode::Move => {
            let ns = sm.slots.len();
            let ne = m.exams.len();
            // every period's start first, so that the first cost told is the whole week's;
            // the budget goes to the periods the start leaves room to better, by their
            // students
            let mut starts: Vec<Vec<usize>> = Vec::with_capacity(ns);
            let mut costs: Vec<i64> = Vec::with_capacity(ns);
            let mut need: Vec<f64> = Vec::with_capacity(ns);
            for i in 0..ns {
                let p = part(sm, i);
                let Some((start, v)) = greedy(&p.sm, &p.who, &p.group, ne, &rooms, true) else {
                    out.status = Status::NotFound;
                    out.elapsed_ms = now() - t0;
                    return out;
                };
                let exams = p.group.iter().filter(|&&g| g != NO_GROUP).collect::<std::collections::BTreeSet<_>>().len();
                let done = v.0 <= out.bound.periods[i].staff as i64 && v.1 <= exams as i64;
                starts.push(start);
                costs.push(v.0);
                need.push(if done { 0.0 } else { p.who.len() as f64 });
            }
            let mut told: i64 = costs.iter().sum();
            out.start = Some(told as u64);
            progress(told as u64);
            let mut place: Vec<Vec<(usize, u32)>> = vec![Vec::new(); n];
            let mut moves = 0u64;
            for (i, start) in starts.into_iter().enumerate() {
                let p = part(sm, i);
                // its share of what is left
                let left: f64 = need[i..].iter().sum();
                let share = if left > 0.0 { need[i] / left } else { 0.0 };
                let (moved, from_ms) = (moves, now());
                let left_ms = (t0 + span - from_ms).max(1.0);
                let mut stop = |it: u64| match budget {
                    Some(total) => it as f64 / (total.saturating_sub(moved) as f64 * share).max(1.0),
                    None => (now() - from_ms) / (left_ms * share),
                };
                let floor = out.bound.periods[i].staff as i64;
                let mut report = |c: i64| {
                    costs[i] = c;
                    let total: i64 = costs.iter().sum();
                    if total < told {
                        progress(total as u64);
                        told = total;
                    }
                };
                let f = anneal(&p.sm, &p.who, &p.group, ne, start, floor, i as u64, &mut stop, &mut report);
                moves += f.moves;
                // seats: the sitters by exam and 학번, then those studying
                let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
                for (k, &s) in p.who.iter().enumerate() {
                    members.entry(f.at[k]).or_default().push(s);
                }
                for (r, list) in members.iter_mut() {
                    list.sort_by(|&a, &b| {
                        let key = |s: usize| (sm.exam_at(s, i).is_none(), sm.exam_at(s, i), natural(&m.students[s].id));
                        key(a).cmp(&key(b)).then(a.cmp(&b))
                    });
                    for (k, &s) in list.iter().enumerate() {
                        place[s].push((*r, k as u32 + 1));
                    }
                }
            }
            out.moves = moves;
            Seating { place }
        }
    };
    let r = check(m, sm, &seating);
    out.status = if r.cost <= out.bound.cost { Status::Optimal } else { Status::Best };
    out.cost = Some(r.cost);
    out.report = Some(r);
    out.seating = Some(seating);
    out.elapsed_ms = now() - t0;
    out
}

// ---- JSON ----------------------------------------------------------------------------------

fn int_in(v: Option<&Value>, what: &str, lo: i64, hi: i64) -> Result<Option<u32>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Int(n)) if (lo..=hi).contains(n) => Ok(Some(*n as u32)),
        Some(Value::Str(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::Str(s)) => match s.trim().trim_end_matches(['석', '명', '개']).trim().parse::<i64>() {
            Ok(n) if (lo..=hi).contains(&n) => Ok(Some(n as u32)),
            _ => Err(format!("{what} '{}'은(는) {lo}부터 {hi}까지의 수여야 해요", s.trim())),
        },
        Some(Value::Int(n)) => Err(format!("{what} {n}은(는) {lo}부터 {hi}까지여야 해요")),
        Some(x) => Err(format!("{what}는 수여야 하는데 {}이에요", x.type_name())),
    }
}

fn flag(v: Option<&Value>, what: &str, default: bool) -> Result<bool, String> {
    match v {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(x) => Err(format!("{what}는 true나 false여야 하는데 {}이에요", x.type_name())),
    }
}

/// Rooms from lines `2-1 28` (name, then seats; the seats may be left out when `seats`
/// gives them), or a list of `{"name", "seats"}`.
fn rooms_from(v: &Value, seats: Option<u32>) -> Result<Vec<Room>, String> {
    let max = i64::from(MAX_SEATS);
    let mut out: Vec<Room> = Vec::new();
    match v {
        Value::Str(text) => {
            for (k, line) in text.lines().enumerate() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let at = format!("{}번째 줄", k + 1);
                let cut = |c: char| c == ',' || c.is_whitespace();
                // the last word is the seats when it is a number (`28`, `28석`)
                let (name, n) = match line.rfind(cut) {
                    Some(p) => {
                        let tail = line[p..].trim_start_matches(cut).trim_end_matches(['석', '명', '개']);
                        match tail.parse::<i64>() {
                            Ok(x) if (1..=max).contains(&x) => (line[..p].trim_end_matches(cut).trim(), Some(x as u32)),
                            Ok(x) => return Err(format!("{at}: 좌석 수 {x}은(는) 1부터 {max}까지여야 해요")),
                            Err(_) => (line, None),
                        }
                    }
                    None => (line, None),
                };
                let n =
                    n.or(seats).ok_or_else(|| format!("{at}: '{name}' 고사실의 좌석 수가 없어요 (예: {name} 28)"))?;
                out.push(Room { name: name.to_string(), seats: n });
            }
        }
        Value::Arr(list) => {
            for (k, x) in list.iter().enumerate() {
                let at = format!("rooms[{k}]");
                let name = match x.get("name") {
                    Some(Value::Str(s)) if !s.trim().is_empty() => s.trim().to_string(),
                    _ => return Err(format!("{at}: 고사실 이름이 없어요")),
                };
                let n = int_in(x.get("seats"), &format!("{at}: 좌석 수"), 1, max)?
                    .or(seats)
                    .ok_or_else(|| format!("{at}: '{name}' 고사실의 좌석 수가 없어요"))?;
                out.push(Room { name, seats: n });
            }
        }
        x => return Err(format!("고사실(rooms)은 목록이나 글이어야 하는데 {}이에요", x.type_name())),
    }
    for (k, r) in out.iter().enumerate() {
        if out[..k].iter().any(|o| o.name == r.name) {
            return Err(format!("고사실 '{}'{} 두 번 나와요", r.name, josa(&r.name, "이", "가")));
        }
    }
    if out.len() > MAX_ROOMS {
        return Err(format!("고사실은 {MAX_ROOMS}개까지예요 ({}개)", out.len()));
    }
    Ok(out)
}

impl Setup {
    /// Read `{"rooms", "seats", "mode", "own_room", "study", "exam_staff", "study_staff"}`:
    /// `rooms` a list of `{"name", "seats"}` or lines `2-1 28`, or absent for the students'
    /// classrooms ([`classrooms`]); `seats` the seats of rooms that give none (absent: a
    /// classroom has as many as its class has students); `mode` `fixed` (default) or
    /// `move`. Other keys are ignored.
    pub fn from_value(m: &ExamModel, v: &Value) -> Result<Setup, String> {
        let seats = int_in(v.get("seats"), "좌석 수(seats)", 1, i64::from(MAX_SEATS))?;
        let rooms = match v.get("rooms") {
            None | Some(Value::Null) => classrooms(m, seats),
            Some(Value::Str(s)) if s.trim().is_empty() => classrooms(m, seats),
            Some(x) => rooms_from(x, seats)?,
        };
        let staff = |key: &str, what: &str, default: u32| {
            int_in(v.get(key), what, 0, i64::from(MAX_STAFF)).map(|x| x.unwrap_or(default))
        };
        let d = Rules::default();
        let mode = match v.get("mode") {
            None | Some(Value::Null) => d.mode,
            Some(Value::Str(s)) => match s.trim() {
                "fixed" | "고정" | "고사실 고정" => Mode::Fixed,
                "move" | "이동" | "교시마다 이동" => Mode::Move,
                x => return Err(format!("mode는 fixed나 move여야 하는데 '{x}'이에요")),
            },
            Some(x) => return Err(format!("mode는 글(fixed, move)이어야 하는데 {}이에요", x.type_name())),
        };
        let rules = Rules {
            mode,
            own_room: flag(v.get("own_room"), "own_room", d.own_room)?,
            study: flag(v.get("study"), "study", d.study)?,
            exam_staff: staff("exam_staff", "시험 고사실 감독 수(exam_staff)", d.exam_staff)?,
            study_staff: staff("study_staff", "자습 고사실 감독 수(study_staff)", d.study_staff)?,
        };
        Ok(Setup { rooms, rules })
    }

    /// As JSON, the keys [`Setup::from_value`] reads.
    pub fn to_value(&self) -> Value {
        json::obj([
            (
                "rooms",
                Value::Arr(
                    self.rooms
                        .iter()
                        .map(|r| json::obj([("name", json::s(&r.name)), ("seats", json::int(r.seats))]))
                        .collect(),
                ),
            ),
            ("mode", json::s(self.rules.mode.code())),
            ("own_room", Value::Bool(self.rules.own_room)),
            ("study", Value::Bool(self.rules.study)),
            ("exam_staff", json::int(self.rules.exam_staff)),
            ("study_staff", json::int(self.rules.study_staff)),
        ])
    }
}

fn id_of(item: &Value, at: &str) -> Result<String, String> {
    match item.get("id") {
        Some(Value::Str(s)) => Ok(s.trim().to_string()),
        Some(Value::Int(i)) => Ok(i.to_string()),
        _ => Err(format!("{at}: 학번(id)이 없어요")),
    }
}

fn room_of(setup: &Setup, item: &Value, at: &str) -> Result<usize, String> {
    let name = match item.get("room") {
        Some(Value::Str(r)) => r.trim(),
        _ => return Err(format!("{at}: 고사실(room)이 없어요")),
    };
    setup.rooms.iter().position(|x| x.name == name).ok_or_else(|| format!("{at}: '{name}'은(는) 고사실 목록에 없어요"))
}

impl Seating {
    /// Read a seating of week `m` with timetable `t`, with its setup: the keys of
    /// [`Setup::from_value`] and, with one room for the week, `"students"`, a list of
    /// `{"id", "room", "seat"}`; room by period, `"places"`, a list of `{"id", "day",
    /// "period", "room", "seat"}` for every period a student is present.
    pub fn from_value(m: &ExamModel, t: &Timetable, v: &Value) -> Result<(Setup, Seating), String> {
        let setup = Setup::from_value(m, v)?;
        let sm = SeatModel::new(m, t, &setup);
        let n = m.students.len();
        let index: BTreeMap<&str, usize> = m.students.iter().enumerate().map(|(s, st)| (st.id.as_str(), s)).collect();
        let list = |key: &str| -> Result<&[Value], String> {
            match v.get(key) {
                Some(Value::Arr(a)) => Ok(a.as_slice()),
                None | Some(Value::Null) => Ok(&[]),
                Some(x) => Err(format!("{key}는 목록이어야 하는데 {}이에요", x.type_name())),
            }
        };
        let seat_of = |item: &Value, at: &str| {
            int_in(item.get("seat"), &format!("{at}: 좌석"), 1, i64::from(MAX_SEATS))?
                .ok_or_else(|| format!("{at}: 좌석(seat)이 없어요"))
        };
        let mut x = Seating { place: vec![Vec::new(); n] };
        match setup.rules.mode {
            Mode::Fixed => {
                for (k, item) in list("students")?.iter().enumerate() {
                    let at = format!("students[{k}]");
                    let id = id_of(item, &at)?;
                    let s = *index.get(id.as_str()).ok_or_else(|| format!("{at}: 학번 {id}인 학생이 없어요"))?;
                    if !x.place[s].is_empty() {
                        return Err(format!("{at}: 학번 {id}{} 두 번 나와요", josa(&id, "이", "가")));
                    }
                    let entry = (room_of(&setup, item, &at)?, seat_of(item, &at)?);
                    x.place[s] = vec![entry; sm.present[s].len()];
                }
            }
            Mode::Move => {
                let mut cells: Vec<Vec<Option<(usize, u32)>>> =
                    (0..n).map(|s| vec![None; sm.present[s].len()]).collect();
                for (k, item) in list("places")?.iter().enumerate() {
                    let at = format!("places[{k}]");
                    let id = id_of(item, &at)?;
                    let s = *index.get(id.as_str()).ok_or_else(|| format!("{at}: 학번 {id}인 학생이 없어요"))?;
                    let day = match item.get("day") {
                        Some(Value::Str(d)) => d.trim(),
                        _ => return Err(format!("{at}: 날(day)이 없어요")),
                    };
                    let d = m
                        .days
                        .iter()
                        .position(|x| x.name == day)
                        .ok_or_else(|| format!("{at}: '{day}'은(는) 시험 날에 없어요"))?;
                    let p = int_in(item.get("period"), &format!("{at}: 교시"), 1, i64::from(crate::exam::MAX_PERIODS))?
                        .ok_or_else(|| format!("{at}: 교시(period)가 없어요"))?;
                    let slot = sm.slots.iter().position(|x| x.day == d && x.period == p);
                    let k = slot
                        .and_then(|i| sm.present[s].iter().position(|x| x.0 == i))
                        .ok_or_else(|| format!("{at}: 학번 {id}은(는) {day} {p}교시에 시험도 자습도 없어요"))?;
                    if cells[s][k].is_some() {
                        return Err(format!("{at}: 학번 {id}의 {day} {p}교시 자리가 두 번 나와요"));
                    }
                    cells[s][k] = Some((room_of(&setup, item, &at)?, seat_of(item, &at)?));
                }
                for (s, row) in cells.into_iter().enumerate() {
                    if row.iter().all(Option::is_some) {
                        x.place[s] = row.into_iter().flatten().collect();
                    } else if row.iter().any(Option::is_some) {
                        let i = sm.present[s][row.iter().position(Option::is_none).unwrap_or(0)].0;
                        return Err(format!("학번 {}의 {} 자리가 없어요", m.students[s].id, m.slot_name(sm.slots[i])));
                    }
                }
            }
        }
        Ok((setup, x))
    }

    /// Parse JSON text.
    pub fn parse(m: &ExamModel, t: &Timetable, text: &str) -> Result<(Setup, Seating), String> {
        let v = json::parse(text)
            .map_err(|e| format!("고사실 배정 파일이 JSON이 아니에요 ({}번째 바이트: {})", e.pos, e.msg))?;
        Seating::from_value(m, t, &v)
    }

    /// As JSON with its setup: with one room for the week, students in 학번 order; room by
    /// period, by period, room and seat.
    pub fn to_value(&self, m: &ExamModel, sm: &SeatModel) -> Value {
        let setup = &sm.setup;
        let name = |r: usize| json::s(&setup.rooms[r].name);
        let mut v = setup.to_value();
        let rows: (&str, Vec<Value>) = match setup.rules.mode {
            Mode::Fixed => {
                let mut order: Vec<usize> = (0..m.students.len()).filter(|&s| !self.place[s].is_empty()).collect();
                order.sort_by(|&a, &b| natural(&m.students[a].id).cmp(&natural(&m.students[b].id)).then(a.cmp(&b)));
                let rows = order
                    .into_iter()
                    .map(|s| {
                        let (r, seat) = self.place[s][0];
                        json::obj([("id", json::s(&m.students[s].id)), ("room", name(r)), ("seat", json::int(seat))])
                    })
                    .collect();
                ("students", rows)
            }
            Mode::Move => {
                let mut all: Vec<(usize, usize, u32, usize)> = Vec::new();
                for (s, p) in self.place.iter().enumerate() {
                    for (k, &(r, seat)) in p.iter().enumerate() {
                        all.push((sm.present[s][k].0, r, seat, s));
                    }
                }
                all.sort_unstable();
                let rows = all
                    .into_iter()
                    .map(|(i, r, seat, s)| {
                        let slot = sm.slots[i];
                        json::obj([
                            ("id", json::s(&m.students[s].id)),
                            ("day", json::s(&m.days[slot.day].name)),
                            ("period", json::int(slot.period)),
                            ("room", name(r)),
                            ("seat", json::int(seat)),
                        ])
                    })
                    .collect();
                ("places", rows)
            }
        };
        if let Value::Obj(fields) = &mut v {
            fields.push((String::from(rows.0), Value::Arr(rows.1)));
        }
        v
    }
}
