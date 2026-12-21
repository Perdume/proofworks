//! The independent checker: reads a list of duties (made by the solver or edited by hand)
//! and checks every rule from the timetable, the rooms and the teacher list directly. It
//! shares nothing with the model or the matching; the gate runs it on every answer.

use crate::problem::{Duty, Place, Problem, Role, SubjectRule};

/// One rule broken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// `posts`, `double`, `away`, `subject`, `homeroom`, `daily`, `run`, `lock`, `bad`; for a
    /// parent proctor `parent` (a post other than 부감독), `child` (a room where their child's
    /// class sits), `duties` (not the duties they take).
    pub rule: &'static str,
    /// Slot concerned.
    pub slot: Option<usize>,
    /// Teacher concerned.
    pub teacher: Option<usize>,
    /// Day concerned (`daily`, `run`).
    pub day: Option<usize>,
    /// Lock concerned (`lock`).
    pub lock: Option<usize>,
    /// Words.
    pub text: String,
}

/// What each teacher got.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Duties.
    pub count: usize,
    /// Duties in the first period of a day.
    pub first: usize,
    /// Duties in the last period of a day.
    pub last: usize,
    /// 정감독.
    pub chief: usize,
    /// 부감독.
    pub assistant: usize,
    /// 복도.
    pub hall: usize,
    /// Room duties in a room they had already watched.
    pub repeats: usize,
}

/// The checker's report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Rules broken (empty: every hard rule holds).
    pub violations: Vec<Violation>,
    /// Per teacher.
    pub tally: Vec<Tally>,
}

impl Report {
    /// Every hard rule holds.
    pub fn ok(&self) -> bool {
        self.violations.is_empty()
    }
}

fn add(v: &mut Vec<Violation>, rule: &'static str, slot: Option<usize>, teacher: Option<usize>, text: String) {
    v.push(Violation { rule, slot, teacher, day: None, lock: None, text });
}

fn set_last(v: &mut [Violation], day: Option<usize>, lock: Option<usize>) {
    if let Some(x) = v.last_mut() {
        x.day = day;
        x.lock = lock;
    }
}

/// Check `duties` against every rule of `p`.
pub fn check(p: &Problem, duties: &[Duty]) -> Report {
    let nt = p.teachers.len();
    let ns = p.slots.len();
    let mut v: Vec<Violation> = Vec::new();
    let name = |t: usize| p.teachers.get(t).map_or("?", |x| x.name.as_str());
    // a room's 부감독 posts in a slot, read from the timetable and the room
    let assistants = |s: usize, r: usize| -> usize {
        let room = &p.rooms[r];
        if room.uses.is_empty() {
            if p.slots[s].exams.iter().any(|e| e.0 == room.grade) { room.assistant } else { 0 }
        } else {
            room.uses.get(s).and_then(Option::as_ref).map_or(0, |u| u.assistant)
        }
    };
    // parent `t`'s child's class sits in room `r` in slot `s`: by the room's classes when known,
    // else the room is the class's own
    let child_room = |t: usize, s: usize, r: usize| -> Option<String> {
        let x = &p.teachers[t];
        let child = crate::text::child_class(&x.homeroom_text);
        match p.rooms[r].uses.get(s).and_then(Option::as_ref) {
            Some(u) if !u.classes.is_empty() => child.filter(|c| u.classes.contains(c)).map(crate::text::class_name),
            _ => (x.homeroom == Some(r)).then(|| child.map_or_else(|| p.rooms[r].name.clone(), crate::text::class_name)),
        }
    };
    // well-formed duties only
    let mut good: Vec<Duty> = Vec::new();
    for d in duties {
        let ok_place = match d.place {
            Place::Room(r) => r < p.rooms.len() && d.role != Role::Hall,
            Place::Hall(h) => h < p.halls.len() && d.role == Role::Hall,
        };
        if d.slot >= ns || d.teacher >= nt || !ok_place {
            add(&mut v, "bad", None, None, "시간표·명단·고사실에 없는 칸이 있어요".to_string());
            continue;
        }
        good.push(*d);
    }
    // every post filled exactly
    for s in 0..ns {
        let exam_grades: Vec<u32> = p.slots[s].exams.iter().map(|e| e.0).collect();
        for (r, room) in p.rooms.iter().enumerate() {
            // whenever its grade sits an exam, or, slot by slot, as the room's use that slot says
            let (on, chief, assistant) = if room.uses.is_empty() {
                (exam_grades.contains(&room.grade), room.chief, room.assistant)
            } else {
                match room.uses.get(s).and_then(Option::as_ref) {
                    Some(u) => (true, u.chief, u.assistant),
                    None => (false, 0, 0),
                }
            };
            for (role, want) in [(Role::Chief, chief), (Role::Assistant, assistant)] {
                let want = if on { want } else { 0 };
                let got = good.iter().filter(|d| d.slot == s && d.place == Place::Room(r) && d.role == role).count();
                if got != want {
                    let what = if got < want { format!("{}명 부족", want - got) } else { format!("{}명 넘침", got - want) };
                    let what = if want == 0 && !(on && !room.uses.is_empty()) { "시험이 없는 시간에 감독이 있어요".to_string() } else { what };
                    add(&mut v, "posts", Some(s), None, format!("{} {} {}: {what}", p.slot_label(s), room.name, role.word()));
                }
            }
        }
        for (h, hall) in p.halls.iter().enumerate() {
            let on = if hall.grades.is_empty() { !exam_grades.is_empty() } else { hall.grades.iter().any(|g| exam_grades.contains(g)) };
            let want = if on { hall.count } else { 0 };
            let got = good.iter().filter(|d| d.slot == s && d.place == Place::Hall(h)).count();
            if got != want {
                let what = if got < want { format!("{}명 부족", want - got) } else { format!("{}명 넘침", got - want) };
                add(&mut v, "posts", Some(s), None, format!("{} {}: {what}", p.slot_label(s), hall.name));
            }
        }
    }
    // one place at a time
    for s in 0..ns {
        for t in 0..nt {
            let here: Vec<&Duty> = good.iter().filter(|d| d.slot == s && d.teacher == t).collect();
            if here.len() > 1 {
                let places: Vec<&str> = here.iter().map(|d| p.place_name(d.place)).collect();
                add(&mut v, "double", Some(s), Some(t), format!("{} 선생님이 {}에 {}곳({})에 있어요", name(t), p.slot_label(s), here.len(), places.join(", ")));
            }
        }
    }
    // per duty: days off, exemption, own subject, homeroom
    for d in &good {
        let t = &p.teachers[d.teacher];
        if t.parent {
            if d.role != Role::Assistant {
                add(&mut v, "parent", Some(d.slot), Some(d.teacher), format!("학부모 {}은(는) 부감독만 맡는데 {} {} {}예요", t.name, p.slot_label(d.slot), p.place_name(d.place), d.role.word()));
            }
            if t.off[d.slot] {
                add(&mut v, "away", Some(d.slot), Some(d.teacher), format!("학부모 {}은(는) {}에 오지 않는데({}에 와요) 감독이에요", t.name, p.slot_label(d.slot), t.off_text));
            }
            if let Place::Room(r) = d.place {
                if let Some(c) = child_room(d.teacher, d.slot, r) {
                    add(&mut v, "child", Some(d.slot), Some(d.teacher), format!("학부모 {}의 자녀 반({c}) 학생이 시험 보는 {} 고사실 감독이에요({})", t.name, p.rooms[r].name, p.slot_label(d.slot)));
                }
            }
            continue;
        }
        if t.reduce >= 100 {
            add(&mut v, "away", Some(d.slot), Some(d.teacher), format!("{} 선생님은 감독 면제인데 {}에 감독이에요", t.name, p.slot_label(d.slot)));
        } else if t.off[d.slot] {
            add(&mut v, "away", Some(d.slot), Some(d.teacher), format!("{} 선생님은 {}에 빠지는데({}) 감독이에요", t.name, p.slot_label(d.slot), t.off_text));
        }
        let own = |subject: &str| t.subjects.iter().any(|x| crate::text::same_subject(x, subject));
        let exams = &p.slots[d.slot].exams;
        let watched: Vec<u32> = match d.place {
            Place::Room(r) => vec![p.rooms[r].grade],
            Place::Hall(h) => {
                if p.halls[h].grades.is_empty() {
                    exams.iter().map(|e| e.0).collect()
                } else {
                    p.halls[h].grades.clone()
                }
            }
        };
        // a room used slot by slot: the exams sat there and whose students sit there
        let used = match d.place {
            Place::Room(r) if !p.rooms[r].uses.is_empty() => Some(p.rooms[r].uses.get(d.slot).and_then(Option::as_ref)),
            _ => None,
        };
        let clash: Vec<&str> = match (p.own_subject, used) {
            (SubjectRule::Off, _) => Vec::new(),
            (SubjectRule::Slot, _) => exams.iter().filter(|e| own(&e.1)).map(|e| e.1.as_str()).collect(),
            (SubjectRule::Grade, Some(u)) => u.map_or_else(Vec::new, |u| u.subjects.iter().filter(|x| own(x)).map(String::as_str).collect()),
            (SubjectRule::Grade, None) => exams.iter().filter(|e| watched.contains(&e.0) && own(&e.1)).map(|e| e.1.as_str()).collect(),
        };
        if !clash.is_empty() {
            add(&mut v, "subject", Some(d.slot), Some(d.teacher), format!("{} 선생님의 과목({}) 시험 시간에 {} 감독이에요", t.name, clash.join(", "), p.place_name(d.place)));
        }
        if let Place::Room(r) = d.place {
            let classes = used.flatten().map_or(&[][..], |u| u.classes.as_slice());
            // with the classes known, the rooms where students of their class sit
            let class = crate::text::class_key(&t.homeroom_text).filter(|c| classes.contains(c));
            if p.homeroom && !classes.is_empty() {
                if let Some(c) = class {
                    add(&mut v, "homeroom", Some(d.slot), Some(d.teacher), format!("{} 선생님 담임 반({}) 학생이 시험 보는 {} 고사실 감독이에요({})", t.name, crate::text::class_name(c), p.rooms[r].name, p.slot_label(d.slot)));
                }
            } else if p.homeroom && t.homeroom == Some(r) {
                add(&mut v, "homeroom", Some(d.slot), Some(d.teacher), format!("{} 선생님이 담임 반 {} 고사실 감독이에요({})", t.name, p.rooms[r].name, p.slot_label(d.slot)));
            }
        }
    }
    // a day and periods in a row (a parent comes when they said: no limit)
    for t in (0..nt).filter(|&t| !p.teachers[t].parent) {
        for (di, day) in p.days.iter().enumerate() {
            let mut periods: Vec<u32> = good.iter().filter(|d| d.teacher == t && p.slots[d.slot].day == di).map(|d| p.slots[d.slot].period).collect();
            periods.sort();
            periods.dedup();
            if p.max_day > 0 && periods.len() > p.max_day {
                add(&mut v, "daily", None, Some(t), format!("{} 선생님이 {}에 {}번 감독이에요(하루 최대 {}번)", name(t), day.label, periods.len(), p.max_day));
                set_last(&mut v, Some(di), None);
            }
            if p.max_run > 0 {
                let mut run = 0;
                let mut longest = 0;
                let mut prev: Option<u32> = None;
                for &q in &periods {
                    run = if prev == Some(q.wrapping_sub(1)) { run + 1 } else { 1 };
                    longest = longest.max(run);
                    prev = Some(q);
                }
                if longest > p.max_run {
                    add(&mut v, "run", None, Some(t), format!("{} 선생님이 {}에 {}교시 연속 감독이에요(연속 최대 {}교시)", name(t), day.label, longest, p.max_run));
                    set_last(&mut v, Some(di), None);
                }
            }
        }
    }
    // locks kept
    for (i, l) in p.locks.iter().enumerate() {
        if !good.contains(l) {
            add(&mut v, "lock", Some(l.slot), Some(l.teacher), format!("고정한 칸이 바뀌었어요: {}", p.duty_label(l)));
            set_last(&mut v, None, Some(i));
        }
    }
    // a parent takes the duties written, or one in each slot they come in where a 부감독
    // post away from their child's class is open
    for t in (0..nt).filter(|&t| p.teachers[t].parent) {
        let x = &p.teachers[t];
        let want = x.duties.unwrap_or_else(|| (0..ns).filter(|&s| !x.off[s] && (0..p.rooms.len()).any(|r| assistants(s, r) > 0 && child_room(t, s, r).is_none())).count());
        let got = good.iter().filter(|d| d.teacher == t).count();
        if got != want {
            add(&mut v, "duties", None, Some(t), format!("학부모 {} 감독이 {got}번이에요(맡기로 한 횟수 {want}번)", x.name));
        }
    }
    // tallies
    let mut tally = vec![Tally::default(); nt];
    let mut sorted = good.clone();
    sorted.sort_by_key(|d| (d.slot, d.teacher));
    let mut seen: Vec<Vec<usize>> = vec![Vec::new(); nt];
    let day_periods: Vec<(u32, u32, usize)> = (0..p.days.len())
        .map(|d| {
            let ps: Vec<u32> = p.slots.iter().filter(|s| s.day == d).map(|s| s.period).collect();
            (ps.iter().copied().min().unwrap_or(0), ps.iter().copied().max().unwrap_or(0), ps.len())
        })
        .collect();
    for d in &sorted {
        let x = &mut tally[d.teacher];
        x.count += 1;
        let sl = &p.slots[d.slot];
        let (lo, hi, n) = day_periods[sl.day];
        if sl.period == lo {
            x.first += 1;
        }
        if n >= 2 && sl.period == hi {
            x.last += 1;
        }
        match d.role {
            Role::Chief => x.chief += 1,
            Role::Assistant => x.assistant += 1,
            Role::Hall => x.hall += 1,
        }
        if let Place::Room(r) = d.place {
            if seen[d.teacher].contains(&r) {
                x.repeats += 1;
            } else {
                seen[d.teacher].push(r);
            }
        }
    }
    Report { violations: v, tally }
}

/// A post that changed hands from the previous timetable (바뀐 곳만 고치기).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Change {
    /// Slot.
    pub slot: usize,
    /// Where.
    pub place: Place,
    /// As what.
    pub role: Role,
    /// Who held it before (`None`: a post the previous timetable did not have).
    pub before: Option<usize>,
    /// Who holds it now (`None`: a post gone).
    pub after: Option<usize>,
}

/// What changed from `from` (the previous timetable) to `duties`: the posts that changed
/// hands, and how many places changed: a teacher in a room (any room) or in a corridor in a
/// slot who was not there before, or the other way round. The solver makes that count the
/// smallest it can and then keeps each teacher in their room where it can; a post whose
/// holder moved to another room or role is listed but not counted twice.
pub fn changes(from: &[Duty], duties: &[Duty]) -> (Vec<Change>, usize) {
    // (sorted lists of duties only: no other collection types in the WebAssembly engine)
    let sorted = |ds: &[Duty]| {
        let mut v = ds.to_vec();
        v.sort();
        v.dedup();
        v
    };
    let (a, b) = (sorted(from), sorted(duties));
    let key = |d: &Duty| (d.slot, d.place, d.role);
    let mut list = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let k = match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) => key(x).min(key(y)),
            (Some(x), None) => key(x),
            (None, Some(y)) => key(y),
            (None, None) => break,
        };
        let (i0, j0) = (i, j);
        while i < a.len() && key(&a[i]) == k {
            i += 1;
        }
        while j < b.len() && key(&b[j]) == k {
            j += 1;
        }
        let (before, after) = (&a[i0..i], &b[j0..j]);
        // the people who left the post and who came to it, in order
        let gone: Vec<usize> = before.iter().map(|d| d.teacher).filter(|&t| !after.iter().any(|d| d.teacher == t)).collect();
        let came: Vec<usize> = after.iter().map(|d| d.teacher).filter(|&t| !before.iter().any(|d| d.teacher == t)).collect();
        for x in 0..gone.len().max(came.len()) {
            list.push(Change { slot: k.0, place: k.1, role: k.2, before: gone.get(x).copied(), after: came.get(x).copied() });
        }
    }
    // places: a teacher in a slot in any room (as room 0, 정) or in a corridor
    let at = |ds: &[Duty]| {
        let v: Vec<Duty> = ds
            .iter()
            .map(|d| match d.place {
                Place::Room(_) => Duty { place: Place::Room(0), role: Role::Chief, ..*d },
                Place::Hall(_) => *d,
            })
            .collect();
        sorted(&v)
    };
    let (was, now) = (at(from), at(duties));
    let same = was.iter().filter(|d| now.binary_search(d).is_ok()).count();
    (list, was.len() + now.len() - 2 * same)
}
