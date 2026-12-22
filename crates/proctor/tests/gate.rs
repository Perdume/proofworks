//! The proctor gate.
//!
//! - tiny schools (5,000; `PROCTOR_TINY` for more) against enumeration of every timetable:
//!   assigned iff one exists, every answer passes the independent checker, "optimal"
//!   answers have the least cost computed from the timetable alone (and the solver's cost is
//!   that cost), every clash is a set of rules that cannot hold together, and (when minimal)
//!   each rule in it is needed; every SAT clash carries a DRAT proof that replays;
//! - the same for 1,000 tiny schools with electives (a fifth of `PROCTOR_TINY`): a grade
//!   sits two exams in one period, written as two rows or as one cell `국어, 수학`;
//! - the same for 1,000 tiny schools with parent proctors (학부모 감독) and 1,000 more with
//!   rooms used period by period: 부감독 only, never where their child's class sits, exactly
//!   the duties they take;
//! - the same for 1,000 tiny schools with duties from earlier exams (지난 감독) written for
//!   some teachers: the fairest timetable spreads the year's duties, not this exam's;
//!   the shares themselves checked against the level that explains them all
//!   (`shares_spread_the_year_evenly`), a blank counting as the others' average;
//! - 바뀐 곳만 고치기 for 1,000 tiny schools solved, changed (a teacher or parent away at a
//!   duty, a teacher exempt, one more 부감독, nothing) and solved again from the first
//!   timetable: "optimal" repairs change the fewest places of any timetable keeping every
//!   rule and are the fairest of those (by enumeration), nothing changed gives the first
//!   timetable back post for post, a clash means no timetable exists;
//! - random schools of 6 to 60 teachers (300; `PROCTOR_RANDOM`; a third as many with rooms
//!   used period by period, as many with parent proctors, and as many repaired after a
//!   teacher is away for a day): every answer checked, every proof verified, the same seed
//!   gives the same JSON;
//! - the three fixture schools (여유, 빠듯, 불가능), locks kept on a re-run, locks that break
//!   a rule reported, 3,000 mutated inputs through every operation without a panic.

use std::collections::BTreeSet;
use std::time::Instant;

use proctor::check;
use proctor::json::{self, Json};
use proctor::model::{self, Origin};
use proctor::problem::{self, Duty, Place, Problem, Role};
use proctor::solve::{self, Answer};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

fn env(name: &str, d: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

const SUBJECTS: [&str; 4] = ["국어", "수학", "영어", "과학"];

/// A random school as problem JSON. With `electives` a grade may sit a second exam in the
/// same period, as a row of its own or in the same cell (`국어, 수학`); without, the random
/// stream is the one the counts in the README were measured on.
#[allow(clippy::too_many_arguments)]
fn random_school(rng: &mut Rng, teachers: usize, days: usize, periods: usize, grades: usize, rooms_per_grade: usize, tiny: bool, electives: bool) -> String {
    let mut exams = Vec::new();
    for d in 0..days {
        for p in 1..=periods {
            for g in 1..=grades {
                if rng.chance(80) {
                    let s = SUBJECTS[rng.below(SUBJECTS.len() as u64) as usize];
                    let mut cell = s.to_string();
                    if electives && rng.chance(60) {
                        let o = SUBJECTS[rng.below(SUBJECTS.len() as u64) as usize];
                        if o != s {
                            if rng.chance(50) {
                                cell = format!("{s}, {o}");
                            } else {
                                exams.push(format!("{{\"day\":\"2026-12-{}\",\"period\":{p},\"grade\":{g},\"subject\":\"{o}\"}}", 14 + d));
                            }
                        }
                    }
                    exams.push(format!("{{\"day\":\"2026-12-{}\",\"period\":{p},\"grade\":{g},\"subject\":\"{cell}\"}}", 14 + d));
                }
            }
        }
    }
    if exams.is_empty() {
        exams.push("{\"day\":\"2026-12-14\",\"period\":1,\"grade\":1,\"subject\":\"국어\"}".to_string());
    }
    let mut rooms = Vec::new();
    let mut names = Vec::new();
    for g in 1..=grades {
        for c in 1..=rooms_per_grade {
            let asst = if tiny { u64::from(rng.chance(15)) } else { u64::from(g == 1 && rng.chance(50)) };
            rooms.push(format!("{{\"name\":\"{g}-{c}\",\"grade\":{g},\"chief\":1,\"assistant\":{asst}}}"));
            names.push(format!("{g}-{c}"));
        }
    }
    let mut halls = Vec::new();
    if rng.chance(if tiny { 30 } else { 60 }) {
        halls.push(format!("{{\"name\":\"복도\",\"grades\":[{}],\"count\":1}}", 1 + rng.below(grades as u64)));
    }
    let mut ts = Vec::new();
    let slots = days * periods;
    for t in 0..teachers {
        let mut fields = vec![format!("\"name\":\"T{t}\""), format!("\"subjects\":[\"{}\"]", SUBJECTS[rng.below(4) as usize])];
        if rng.chance(40) {
            fields.push(format!("\"homeroom\":\"{}\"", names[rng.below(names.len() as u64) as usize]));
        }
        if rng.chance(12) {
            fields.push(format!("\"reduce\":{}", [50, 100, 30][rng.below(3) as usize]));
        }
        if rng.chance(25) {
            let s = rng.below(slots as u64) as usize;
            let (d, p) = (s / periods, s % periods + 1);
            if rng.chance(50) {
                fields.push(format!("\"off\":[\"12/{}\"]", 14 + d));
            } else {
                fields.push(format!("\"off\":[\"12/{} {p}교시\"]", 14 + d));
            }
        }
        ts.push(format!("{{{}}}", fields.join(",")));
    }
    let own = ["slot", "grade", "off"][rng.below(3) as usize];
    let homeroom = rng.chance(70);
    let max_day = [0, 1, 2, 2][rng.below(4) as usize];
    let max_run = [0, 0, 1, 2][rng.below(4) as usize];
    let mut locks = Vec::new();
    if rng.chance(if tiny { 15 } else { 10 }) {
        // a lock somewhere; the slot index refers to the sorted slots of the parsed problem
        locks.push(format!(
            "{{\"teacher\":{},\"slot\":0,\"place\":{},\"role\":\"chief\"}}",
            rng.below(teachers as u64),
            rng.below((names.len() + halls.len()) as u64)
        ));
    }
    format!(
        "{{\"exams\":[{}],\"rooms\":[{}],\"halls\":[{}],\"teachers\":[{}],\"rules\":{{\"own_subject\":\"{own}\",\"homeroom\":{homeroom},\"max_per_day\":{max_day},\"max_consecutive\":{max_run}}},\"locks\":[{}],\"seed\":{}}}",
        exams.join(","),
        rooms.join(","),
        halls.join(","),
        ts.join(","),
        locks.join(","),
        rng.below(1000)
    )
}

const CLASSES: [&str; 4] = ["1-1", "1-2", "2-1", "2-2"];

/// A random school whose rooms come from a seating (students sit away from their own
/// classrooms): each room is used slot by slot with its own 정·부 posts, some of that
/// period's exams or none (students studying), and the classes whose students sit there;
/// a homeroom is a class (or a room's name), so the homeroom rule can keep a teacher from
/// several rooms at once.
fn random_seated_school(rng: &mut Rng, teachers: usize, days: usize, periods: usize, grades: usize, rooms: usize, tiny: bool) -> String {
    let mut exams = Vec::new();
    let mut slots: Vec<(usize, usize, Vec<&str>)> = Vec::new();
    for d in 0..days {
        for p in 1..=periods {
            let mut subjects: Vec<&str> = Vec::new();
            for g in 1..=grades {
                if !rng.chance(80) {
                    continue;
                }
                let mut cell = vec![SUBJECTS[rng.below(SUBJECTS.len() as u64) as usize]];
                if rng.chance(30) {
                    let o = SUBJECTS[rng.below(SUBJECTS.len() as u64) as usize];
                    if o != cell[0] {
                        cell.push(o);
                    }
                }
                exams.push(format!("{{\"day\":\"2026-12-{}\",\"period\":{p},\"grade\":{g},\"subject\":\"{}\"}}", 14 + d, cell.join(", ")));
                for x in cell {
                    if !subjects.contains(&x) {
                        subjects.push(x);
                    }
                }
            }
            if !subjects.is_empty() {
                slots.push((d, p, subjects));
            }
        }
    }
    if exams.is_empty() {
        exams.push("{\"day\":\"2026-12-14\",\"period\":1,\"grade\":1,\"subject\":\"국어\"}".to_string());
        slots.push((0, 1, vec!["국어"]));
    }
    let mut rs = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for i in 0..rooms {
        let name = if rng.chance(50) { CLASSES[i % CLASSES.len()].to_string() } else { format!("제{}고사실", i + 1) };
        let name = if names.contains(&name) { format!("제{}고사실", i + 1) } else { name };
        let mut uses = Vec::new();
        for (d, p, subjects) in &slots {
            if !rng.chance(if tiny { 70 } else { 85 }) {
                continue;
            }
            let chief = u64::from(rng.chance(92));
            let assistant = u64::from(rng.chance(if tiny { 25 } else { 60 }));
            let mut mine: Vec<&str> = Vec::new();
            if rng.chance(80) {
                for x in subjects {
                    if rng.chance(60) {
                        mine.push(x);
                    }
                }
                if mine.is_empty() {
                    mine.push(subjects[rng.below(subjects.len() as u64) as usize]);
                }
            }
            let mine = if rng.chance(50) { format!("[{}]", mine.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(",")) } else { format!("\"{}\"", mine.join(", ")) };
            let classes: Vec<String> = CLASSES.iter().filter(|_| rng.chance(if tiny { 50 } else { 35 })).map(|c| format!("\"{c}\"")).collect();
            uses.push(format!("{{\"day\":\"2026-12-{}\",\"period\":{p},\"chief\":{chief},\"assistant\":{assistant},\"subjects\":{mine},\"classes\":[{}]}}", 14 + d, classes.join(",")));
        }
        if rng.chance(5) {
            // a period the timetable does not have: left out with a warning
            uses.push("{\"day\":\"2026-12-20\",\"period\":1,\"chief\":1}".to_string());
        }
        rs.push(format!("{{\"name\":\"{name}\",\"uses\":[{}]}}", uses.join(",")));
        names.push(name);
    }
    let mut halls = Vec::new();
    if rng.chance(if tiny { 20 } else { 40 }) {
        halls.push(format!("{{\"name\":\"복도\",\"grades\":[{}],\"count\":1}}", 1 + rng.below(grades as u64)));
    }
    let mut ts = Vec::new();
    let nslots = days * periods;
    for t in 0..teachers {
        let mut subjects = vec![format!("\"{}\"", SUBJECTS[rng.below(4) as usize])];
        if rng.chance(15) {
            subjects.push(format!("\"{}\"", SUBJECTS[rng.below(4) as usize]));
        }
        let mut fields = vec![format!("\"name\":\"T{t}\""), format!("\"subjects\":[{}]", subjects.join(","))];
        if rng.chance(55) {
            let h = if rng.chance(80) { CLASSES[rng.below(CLASSES.len() as u64) as usize].to_string() } else { names[rng.below(names.len() as u64) as usize].clone() };
            fields.push(format!("\"homeroom\":\"{h}\""));
        }
        if rng.chance(12) {
            fields.push(format!("\"reduce\":{}", [50, 100, 30][rng.below(3) as usize]));
        }
        if rng.chance(25) {
            let s = rng.below(nslots as u64) as usize;
            fields.push(format!("\"off\":[\"12/{} {}교시\"]", 14 + s / periods, s % periods + 1));
        }
        ts.push(format!("{{{}}}", fields.join(",")));
    }
    let own = ["slot", "grade", "grade", "off"][rng.below(4) as usize];
    let homeroom = rng.chance(75);
    let max_day = [0, 1, 2, 2][rng.below(4) as usize];
    let max_run = [0, 0, 1, 2][rng.below(4) as usize];
    let mut locks = Vec::new();
    if rng.chance(if tiny { 15 } else { 10 }) {
        locks.push(format!(
            "{{\"teacher\":{},\"slot\":0,\"place\":{},\"role\":\"{}\"}}",
            rng.below(teachers as u64),
            rng.below((names.len() + halls.len()) as u64),
            ["chief", "assistant"][rng.below(2) as usize]
        ));
    }
    format!(
        "{{\"exams\":[{}],\"rooms\":[{}],\"halls\":[{}],\"teachers\":[{}],\"rules\":{{\"own_subject\":\"{own}\",\"homeroom\":{homeroom},\"max_per_day\":{max_day},\"max_consecutive\":{max_run}}},\"locks\":[{}],\"seed\":{}}}",
        exams.join(","),
        rs.join(","),
        halls.join(","),
        ts.join(","),
        locks.join(","),
        rng.below(1000)
    )
}

fn set(j: &mut Json, key: &str, v: Json) {
    if let Json::Obj(o) = j {
        match o.iter_mut().find(|x| x.0 == key) {
            Some(x) => x.1 = v,
            None => o.push((key.into(), v)),
        }
    }
}

/// `count` parent proctors (학부모 감독) added to a school from [`random_school`] or
/// [`random_seated_school`] (`teachers` long), and more 부감독 posts for them: a child in one
/// of the school's classes (as `1-2`, as a 학번, or none), the days and periods they come
/// (or only how many duties), sometimes a lock on the first of them.
fn add_parents(rng: &mut Rng, text: &str, seated: bool, teachers: usize, count: usize) -> String {
    let mut j = json::parse(text).unwrap();
    let mut when: Vec<(u32, u32)> = Vec::new();
    for e in j.get("exams").and_then(Json::as_arr).unwrap_or(&[]) {
        let day: u32 = e.get("day").and_then(Json::as_str).and_then(|d| d[8..].parse().ok()).unwrap();
        let period = e.get("period").and_then(Json::as_usize).unwrap() as u32;
        if !when.contains(&(day, period)) {
            when.push((day, period));
        }
    }
    let mut classes: Vec<String> = if seated { CLASSES.iter().map(|c| c.to_string()).collect() } else { Vec::new() };
    let mut places = 0;
    if let Some(Json::Arr(rooms)) = j.get("rooms").cloned() {
        let mut rooms = rooms;
        places = rooms.len();
        for r in &mut rooms {
            if seated {
                if let Some(Json::Arr(uses)) = r.get("uses").cloned() {
                    let mut uses = uses;
                    for u in &mut uses {
                        if rng.chance(70) {
                            set(u, "assistant", Json::Num(1.0));
                        }
                    }
                    set(r, "uses", Json::Arr(uses));
                }
            } else {
                classes.push(r.get("name").and_then(Json::as_str).unwrap().to_string());
                if rng.chance(70) {
                    set(r, "assistant", Json::Num(1.0));
                }
            }
        }
        set(&mut j, "rooms", Json::Arr(rooms));
    }
    places += j.get("halls").and_then(Json::as_arr).map_or(0, <[Json]>::len);
    let mut parents = Vec::new();
    for i in 0..count {
        let mut o: Vec<(String, Json)> = vec![("name".into(), Json::Str(format!("P{i}")))];
        // a class of the school (written as a class or as a 학번), one with no room here, or none
        let k = rng.below(100);
        if k < 30 {
            o.push(("child".into(), Json::Str(format!("{}-{}", 3 + rng.below(3), 5 + rng.below(4)))));
        } else if k < 75 {
            let c = &classes[rng.below(classes.len() as u64) as usize];
            let child = match (rng.chance(20), proctor::text::class_key(c)) {
                (true, Some((g, n))) => format!("{g}{n:02}{:02}", 1 + rng.below(30)),
                _ => c.clone(),
            };
            o.push(("child".into(), Json::Str(child)));
        } else if k < 85 {
            o.push(("child".into(), Json::Str("-".into())));
        }
        let given = rng.chance(55);
        if given {
            let mut cells = Vec::new();
            for _ in 0..1 + rng.below(3) {
                let (d, p) = when[rng.below(when.len() as u64) as usize];
                cells.push(Json::Str(if rng.chance(60) { format!("12/{d}") } else { format!("12/{d} {p}교시") }));
            }
            o.push(("available".into(), Json::Arr(cells)));
        }
        if !given || rng.chance(50) {
            o.push(("duties".into(), Json::Num(if rng.chance(75) { 1.0 } else { 2.0 })));
        }
        parents.push(Json::Obj(o));
    }
    set(&mut j, "parents", Json::Arr(parents));
    if rng.chance(12) && places > 0 {
        let lock = format!("{{\"teacher\":{teachers},\"slot\":0,\"place\":{},\"role\":\"{}\"}}", rng.below(places as u64), ["chief", "assistant", "assistant"][rng.below(3) as usize]);
        set(&mut j, "locks", Json::Arr(vec![json::parse(&lock).unwrap()]));
    }
    let mut out = String::new();
    json::write(&mut out, &j);
    out
}

/// Duties from earlier exams (지난 감독) for some teachers of a school from [`random_school`],
/// written as a number, as text (`3번`, `1+2`) or `없음`; the others left blank (counted as
/// the others' average).
fn add_priors(rng: &mut Rng, text: &str) -> String {
    let mut j = json::parse(text).unwrap();
    if let Some(Json::Arr(ts)) = j.get("teachers").cloned() {
        let mut ts = ts;
        let first = rng.below(ts.len() as u64) as usize;
        for (i, t) in ts.iter_mut().enumerate() {
            if i != first && rng.chance(30) {
                continue;
            }
            let n = rng.below(5);
            let v = match rng.below(4) {
                0 => Json::Str(format!("{n}번")),
                1 if n >= 2 => Json::Str(format!("{}+{}", n - 1, 1)),
                2 if n == 0 => Json::Str("없음".into()),
                _ => Json::Num(n as f64),
            };
            set(t, "prior", v);
        }
        set(&mut j, "teachers", Json::Arr(ts));
    }
    let mut out = String::new();
    json::write(&mut out, &j);
    out
}

fn parse(text: &str) -> Option<Problem> {
    problem::from_json(&json::parse(text).ok()?).ok()
}

/// Posts of slot `s`: `(place, role)`.
fn posts_of(p: &Problem, s: usize) -> Vec<(Place, Role)> {
    let mut v = Vec::new();
    for r in 0..p.rooms.len() {
        if p.room_active(s, r) {
            for _ in 0..p.room_need(s, r, Role::Chief) {
                v.push((Place::Room(r), Role::Chief));
            }
            for _ in 0..p.room_need(s, r, Role::Assistant) {
                v.push((Place::Room(r), Role::Assistant));
            }
        }
    }
    for h in 0..p.halls.len() {
        for _ in 0..p.hall_need(s, h) {
            v.push((Place::Hall(h), Role::Hall));
        }
    }
    v
}

/// The rules a list of duties breaks, as origins (`None`: broken structurally).
fn broken(p: &Problem, duties: &[Duty]) -> Option<BTreeSet<Origin>> {
    let r = check::check(p, duties);
    let mut set = BTreeSet::new();
    for v in &r.violations {
        let o = match v.rule {
            "posts" => Origin::Need(v.slot?),
            "away" => Origin::Teacher(v.teacher?),
            "subject" => Origin::Subject(v.slot?),
            "homeroom" => Origin::Homeroom(v.slot?),
            "daily" => Origin::Daily(v.day?),
            "run" => Origin::Run(v.day?),
            "lock" => Origin::Lock(v.lock?),
            // a parent's own rule: their child's class, the duties they take
            "child" | "duties" => Origin::Teacher(v.teacher?),
            _ => return None,
        };
        set.insert(o);
    }
    Some(set)
}

/// Cost of a timetable computed from it alone (the soft clauses of the model, in words:
/// the n-th duty over or under the fair share weighs n, 1st/last periods and corridors
/// over their shares likewise).
#[allow(clippy::needless_range_loop)] // teachers index the tally and the shares alike
fn cost_of(p: &Problem, duties: &[Duty]) -> u64 {
    let r = check::check(p, duties);
    let cap = model::caps(p);
    let tau = model::targets(p, &cap);
    let ns = p.slots.len();
    let total: f64 = (0..ns).map(|s| p.posts(s) as f64).sum();
    if total == 0.0 {
        return 0;
    }
    let first: f64 = (0..ns).filter(|&s| p.is_first(s)).map(|s| p.posts(s) as f64).sum();
    let last: f64 = (0..ns).filter(|&s| p.is_last(s)).map(|s| p.posts(s) as f64).sum();
    let halls: f64 = (0..ns).map(|s| (0..p.halls.len()).map(|h| p.hall_need(s, h)).sum::<usize>() as f64).sum();
    // corridors are the teachers' alone: a share of the posts the teachers fill
    let teachers = model::teacher_posts(p) as f64;
    let w = p.weights;
    let over = |x: usize, share: f64, weight: u64, n: usize| -> u64 {
        if weight == 0 || n == 0 {
            return 0;
        }
        let hi = (share - 1e-9).ceil().max(0.0) as usize;
        if hi >= n {
            return 0;
        }
        (hi + 1..=x).map(|k| weight * (k - hi) as u64).sum()
    };
    let mut cost = 0;
    for t in 0..p.teachers.len() {
        if p.teachers[t].reduce >= 100 || p.teachers[t].parent {
            continue;
        }
        let x = &r.tally[t];
        let n = (0..ns).filter(|&s| !p.away(t, s) && p.posts(s) > 0).count();
        let hi = (tau[t] - 1e-9).ceil().max(0.0) as usize;
        let lo = (tau[t] + 1e-9).floor().max(0.0) as usize;
        if w.fair > 0 && n > 0 {
            cost += (hi + 1..=x.count.min(n)).map(|k| w.fair * (k - hi) as u64).sum::<u64>();
            cost += (x.count + 1..=lo.min(n)).map(|k| w.fair * (lo - k + 1) as u64).sum::<u64>();
        }
        let nf = (0..ns).filter(|&s| p.is_first(s) && !p.away(t, s) && p.posts(s) > 0).count();
        cost += over(x.first, tau[t] * first / total, w.edge, nf);
        let nl = (0..ns).filter(|&s| p.is_last(s) && !p.away(t, s) && p.posts(s) > 0).count();
        cost += over(x.last, tau[t] * last / total, w.edge, nl);
        let nh = (0..ns).map(|s| (0..p.halls.len()).filter(|&h| p.hall_need(s, h) > 0).count()).sum();
        cost += over(x.hall, if teachers > 0.0 { tau[t] * halls / teachers } else { 0.0 }, w.hall, nh);
    }
    cost
}

/// Call `f` with every timetable of a tiny school: each post given to a teacher or left
/// empty, no teacher in two places at once (posts alike in a room in increasing teacher order).
fn each_timetable(p: &Problem, f: &mut dyn FnMut(&[Duty])) {
    let ns = p.slots.len();
    let nt = p.teachers.len();
    let posts: Vec<Vec<(Place, Role)>> = (0..ns).map(|s| posts_of(p, s)).collect();
    let flat: Vec<(usize, Place, Role)> = (0..ns).flat_map(|s| posts[s].iter().map(move |&(pl, r)| (s, pl, r))).collect();
    let mut choice: Vec<Option<usize>> = vec![None; flat.len()];
    fn rec(i: usize, nt: usize, flat: &[(usize, Place, Role)], choice: &mut Vec<Option<usize>>, f: &mut dyn FnMut(&[Duty])) {
        if i == flat.len() {
            let duties: Vec<Duty> = flat.iter().zip(choice.iter()).filter_map(|(&(s, pl, r), c)| c.map(|t| Duty { slot: s, place: pl, role: r, teacher: t })).collect();
            f(&duties);
            return;
        }
        let s = flat[i].0;
        // symmetric posts of the same room and role: keep teacher order increasing
        let prev_same = i > 0 && flat[i - 1] == flat[i];
        for c in std::iter::once(None).chain((0..nt).map(Some)) {
            if let Some(t) = c {
                if (0..i).any(|j| flat[j].0 == s && choice[j] == Some(t)) {
                    continue;
                }
                if prev_same {
                    if let Some(Some(q)) = choice.get(i - 1) {
                        if t < *q {
                            continue;
                        }
                    }
                }
            }
            choice[i] = c;
            rec(i + 1, nt, flat, choice, f);
        }
        choice[i] = None;
    }
    rec(0, nt, &flat, &mut choice, f);
}

/// Every timetable of a tiny school: the distinct sets of broken rules, and the least cost
/// of a timetable breaking none.
fn enumerate(p: &Problem) -> (Vec<BTreeSet<Origin>>, Option<u64>) {
    let mut sigs: BTreeSet<BTreeSet<Origin>> = BTreeSet::new();
    let mut best: Option<u64> = None;
    each_timetable(p, &mut |duties| {
        if let Some(sig) = broken(p, duties) {
            if sig.is_empty() {
                let c = cost_of(p, duties);
                best = Some(best.map_or(c, |b| b.min(c)));
            }
            sigs.insert(sig);
        }
    });
    (sigs.into_iter().collect(), best)
}

/// 바뀐 곳만 고치기 by enumeration: the fewest places changed from `p.from` of a timetable
/// breaking no rule, and the least cost among those (`None`: no timetable).
fn enumerate_repair(p: &Problem) -> Option<(usize, u64)> {
    let mut best: Option<(usize, u64)> = None;
    each_timetable(p, &mut |duties| {
        if check::check(p, duties).ok() {
            let x = (check::changes(&p.from, duties).1, cost_of(p, duties));
            best = Some(best.map_or(x, |b| b.min(x)));
        }
    });
    best
}

fn feasible(sigs: &[BTreeSet<Origin>], rules: &BTreeSet<Origin>) -> bool {
    sigs.iter().any(|s| s.is_disjoint(rules))
}

/// `o` is one of the problem's rules.
fn is_rule(p: &Problem, o: Origin) -> bool {
    use proctor::problem::SubjectRule;
    match o {
        Origin::Need(s) => s < p.slots.len() && p.posts(s) > 0,
        Origin::Teacher(t) => t < p.teachers.len() && (p.teachers[t].parent || (0..p.slots.len()).any(|s| p.away(t, s))),
        Origin::Subject(s) => s < p.slots.len() && p.own_subject != SubjectRule::Off,
        Origin::Homeroom(s) => s < p.slots.len() && p.homeroom,
        Origin::Daily(d) => d < p.days.len() && p.max_day > 0,
        Origin::Run(d) => d < p.days.len() && p.max_run > 0,
        Origin::Lock(i) => i < p.locks.len(),
    }
}

#[test]
fn tiny_schools_against_enumeration() {
    let n = env("PROCTOR_TINY", 5_000);
    let line = tiny_gate(n, 0x5EED_0001, Kind::Plain);
    println!("tiny: {n} schools against enumeration in {line}");
}

#[test]
fn tiny_elective_schools_against_enumeration() {
    let n = env("PROCTOR_TINY", 5_000) / 5;
    let line = tiny_gate(n, 0x5EED_0E1E, Kind::Electives);
    println!("tiny: {n} schools with electives against enumeration in {line}");
}

#[test]
fn tiny_seated_schools_against_enumeration() {
    let n = env("PROCTOR_TINY", 5_000) / 5;
    let line = tiny_gate(n, 0x5EED_5EA7, Kind::Seated);
    println!("tiny: {n} schools with rooms used period by period against enumeration in {line}");
}

#[test]
fn tiny_parent_schools_against_enumeration() {
    let n = env("PROCTOR_TINY", 5_000) / 5;
    let line = tiny_gate(n, 0x5EED_9A9E, Kind::Parents);
    println!("tiny: {n} schools with parent proctors against enumeration in {line}");
}

#[test]
fn tiny_prior_schools_against_enumeration() {
    let n = env("PROCTOR_TINY", 5_000) / 5;
    let line = tiny_gate(n, 0x5EED_9410, Kind::Prior);
    println!("tiny: {n} schools with duties from earlier exams against enumeration in {line}");
}

#[test]
fn tiny_seated_parent_schools_against_enumeration() {
    let n = env("PROCTOR_TINY", 5_000) / 5;
    let line = tiny_gate(n, 0x5EED_9A9F, Kind::SeatedParents);
    println!("tiny: {n} schools with rooms used period by period and parent proctors against enumeration in {line}");
}

/// Which random schools a gate draws.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A room per class, in use whenever its grade sits an exam.
    Plain,
    /// The same, a grade sometimes sitting two exams in one period.
    Electives,
    /// Rooms of a seating, used period by period ([`random_seated_school`]).
    Seated,
    /// [`Kind::Plain`] with one or two parent proctors ([`add_parents`]).
    Parents,
    /// [`Kind::Seated`] with one or two parent proctors.
    SeatedParents,
    /// [`Kind::Plain`] with duties from earlier exams written for some teachers
    /// ([`add_priors`]).
    Prior,
}

/// `n` tiny schools, each solved and compared with the enumeration of every timetable;
/// the counts in words.
fn tiny_gate(n: usize, seed: u64, kind: Kind) -> String {
    let mut rng = Rng(seed);
    let t0 = Instant::now();
    let (mut assigned, mut optimal, mut clash, mut minimal, mut proofs, mut precheck) = (0, 0, 0, 0, 0, 0);
    let mut not_proven = 0;
    let mut done = 0;
    let mut two_at_once = 0;
    let (mut seated_home, mut seated_mixed) = (0, 0);
    let (mut parent_duty, mut child_kept, mut parent_clash) = (0, 0, 0);
    let mut prior_moved = 0;
    let parents = matches!(kind, Kind::Parents | Kind::SeatedParents);
    let seated = matches!(kind, Kind::Seated | Kind::SeatedParents);
    while done < n {
        let teachers = 2 + rng.below(3) as usize;
        let days = 1 + rng.below(2) as usize;
        let periods = 1 + rng.below(2) as usize;
        let grades = 1 + rng.below(2) as usize;
        let text = if seated {
            let rooms = if rng.chance(70) { 2 } else { 1 };
            random_seated_school(&mut rng, teachers, days, periods, grades, rooms, true)
        } else {
            random_school(&mut rng, teachers, days, periods, grades, 1, true, kind == Kind::Electives)
        };
        let text = if parents {
            let count = 1 + rng.below(2) as usize;
            add_parents(&mut rng, &text, seated, teachers, count)
        } else if kind == Kind::Prior {
            add_priors(&mut rng, &text)
        } else {
            text
        };
        let Some(p) = parse(&text) else { continue };
        let total_posts: usize = (0..p.slots.len()).map(|s| p.posts(s)).sum();
        // parents make more people to try at each post: fewer posts keep the enumeration short
        if total_posts > if parents { 5 } else { 6 } || total_posts == 0 {
            continue;
        }
        // in so small a school a parent is often down for more duties than its few rooms
        // give (a clash in words): keep a quarter of those
        if parents && (0..p.teachers.len()).any(|t| p.need(t) > p.parent_slots(t).len()) && !rng.chance(25) {
            continue;
        }
        done += 1;
        if kind == Kind::Prior {
            // the earlier duties move some share (else this school tests nothing new)
            let mut q = p.clone();
            for t in &mut q.teachers {
                t.prior = None;
            }
            let cap = model::caps(&p);
            let (a, b) = (model::targets(&p, &cap), model::targets(&q, &cap));
            if a.iter().zip(&b).any(|(x, y)| (x - y).abs() > 1e-6) {
                prior_moved += 1;
            }
        }
        if (0..p.slots.len()).any(|s| (0..p.teachers.len()).any(|t| p.child_binds(t, s))) {
            child_kept += 1;
        }
        if p.slots.iter().any(|s| s.exams.windows(2).any(|w| w[0].0 == w[1].0)) {
            two_at_once += 1;
        }
        // a seating's rooms: one teacher kept from two rooms by their class, or a room of
        // several exams or of students studying
        let classes_apart = (0..p.slots.len()).any(|s| (0..p.teachers.len()).any(|t| (0..p.rooms.len()).filter(|&r| p.room_active(s, r) && p.is_homeroom(t, s, r)).count() >= 2));
        let mixed = (0..p.slots.len()).any(|s| (0..p.rooms.len()).any(|r| p.room_active(s, r) && p.room_exams(s, r).len() != 1));
        if p.homeroom && classes_apart {
            seated_home += 1;
        }
        if mixed {
            seated_mixed += 1;
        }
        let (sigs, best) = enumerate(&p);
        let exists = sigs.iter().any(BTreeSet::is_empty);
        let (answer, _) = solve::solve(&p);
        match answer {
            Answer::Assigned { duties, optimal: opt, cost, .. } => {
                assigned += 1;
                let r = check::check(&p, &duties);
                assert!(r.ok(), "case {done}: checker refuses the answer: {:?}\n{text}", r.violations);
                if duties.iter().any(|d| p.teachers[d.teacher].parent) {
                    parent_duty += 1;
                }
                assert!(exists, "case {done}: assigned but enumeration finds no timetable\n{text}");
                let own = cost_of(&p, &duties);
                assert_eq!(cost, own, "case {done}: solver cost {cost} but the timetable costs {own}\n{text}");
                if opt == Some(false) {
                    not_proven += 1;
                }
                if opt == Some(true) {
                    optimal += 1;
                    assert_eq!(Some(own), best, "case {done}: 'optimal' cost {own}, enumeration finds {best:?}\n{text}");
                }
            }
            Answer::Conflict { rules, minimal: min, proof, reason } => {
                clash += 1;
                assert!(!exists, "case {done}: clash reported but a timetable exists\n{text}");
                let set: BTreeSet<Origin> = rules.iter().copied().collect();
                assert!(set.iter().all(|&o| is_rule(&p, o)), "case {done}: clash names rules the problem lacks: {rules:?}\n{text}");
                assert!(!feasible(&sigs, &set), "case {done}: the rules {rules:?} can hold together\n{text}");
                if reason.is_some() {
                    precheck += 1;
                }
                if set.iter().any(|o| matches!(o, Origin::Teacher(t) if p.teachers[*t].parent)) {
                    parent_clash += 1;
                }
                if min {
                    minimal += 1;
                    for o in &set {
                        let mut less = set.clone();
                        less.remove(o);
                        assert!(feasible(&sigs, &less), "case {done}: {o:?} is not needed in {rules:?}\n{text}");
                    }
                }
                if let Some(pr) = proof {
                    proofs += 1;
                    assert!(pr.verified, "case {done}: DRAT proof does not replay\n{text}");
                } else {
                    assert!(reason.is_some(), "case {done}: SAT clash without a proof\n{text}");
                }
            }
            Answer::Unknown => panic!("case {done}: no answer within the budget\n{text}"),
        }
    }
    assert!(not_proven * 100 <= assigned, "{not_proven} of {assigned} tiny answers not proven optimal");
    let mut line = format!(
        "{:.1} s: {assigned} assigned ({optimal} proven optimal, cost = enumeration; {not_proven} not proven in budget), {clash} clashes ({precheck} counted in words, {minimal} minimal, {proofs} DRAT proofs replayed)",
        t0.elapsed().as_secs_f64()
    );
    if kind == Kind::Electives {
        assert!(two_at_once * 3 >= n, "only {two_at_once} of {n} schools have a grade sitting two exams at once");
        line.push_str(&format!("; {two_at_once} with a grade sitting two exams at once"));
    }
    if parents {
        assert!(parent_duty * 5 >= n && child_kept * 5 >= n && parent_clash * 20 >= n, "only {parent_duty}, {child_kept} and {parent_clash} of {n} schools with parents test what they are for");
        line.push_str(&format!("; {parent_duty} answers with parents' duties, {child_kept} with a parent kept from their child's class's room, {parent_clash} clashes naming a parent's rule"));
    }
    if kind == Kind::Prior {
        assert!(prior_moved * 4 >= n, "only {prior_moved} of {n} schools have shares moved by earlier duties");
        line.push_str(&format!("; {prior_moved} with shares moved by earlier duties"));
    }
    if kind == Kind::Seated {
        assert!(seated_home * 10 >= n && seated_mixed * 3 >= n, "only {seated_home} and {seated_mixed} of {n} seated schools test what they are for");
        line.push_str(&format!("; {seated_home} with a homeroom teacher kept from two rooms by their class, {seated_mixed} with a room of several exams or of students studying"));
    }
    line
}

/// 바뀐 곳만 고치기 against enumeration: tiny schools solved, then changed (a teacher or
/// parent away at one of their duties, a teacher exempt, one more 부감독 in a room, or
/// nothing), and solved again from the first timetable. Every answer passes the checker,
/// its cost is the timetable's, "optimal" answers change the fewest places that any
/// timetable keeping every rule does and are the fairest of those, nothing changed gives
/// the first timetable back post for post, and a clash means no timetable exists.
#[test]
fn tiny_repairs_against_enumeration() {
    let n = env("PROCTOR_TINY", 5_000) / 5;
    let mut rng = Rng(0x5EED_4E9A);
    let t0 = Instant::now();
    let (mut done, mut optimal, mut clash, mut kept, mut changed, mut moved) = (0, 0, 0, 0, 0, 0);
    let mut kinds = [0usize; 4];
    while done < n {
        // a teacher more than the other tiny gates: one away more often leaves a timetable
        let teachers = 3 + rng.below(3) as usize;
        let days = 1 + rng.below(2) as usize;
        let periods = 1 + rng.below(2) as usize;
        let grades = 1 + rng.below(2) as usize;
        let kind = [Kind::Plain, Kind::Seated, Kind::Parents][done % 3];
        let rooms = if rng.chance(70) { 2 } else { 1 };
        let text = match kind {
            Kind::Seated => random_seated_school(&mut rng, teachers, days, periods, grades, rooms, true),
            _ => random_school(&mut rng, teachers, days, periods, grades, 1, true, false),
        };
        let text = if kind == Kind::Parents { add_parents(&mut rng, &text, false, teachers, 1) } else { text };
        let Some(mut p) = parse(&text) else { continue };
        let total_posts: usize = (0..p.slots.len()).map(|s| p.posts(s)).sum();
        if total_posts > 5 || total_posts == 0 {
            continue;
        }
        let Answer::Assigned { duties: first, .. } = solve::solve(&p).0 else { continue };
        // the change: 0 away at a duty, 1 exempt, 2 one more 부감독, 3 nothing
        let change = rng.below(4) as usize;
        let d = first[rng.below(first.len() as u64) as usize];
        match change {
            0 => p.teachers[d.teacher].off[d.slot] = true,
            1 if !p.teachers[d.teacher].parent => p.teachers[d.teacher].reduce = 100,
            2 if !p.seated() => {
                let Place::Room(r) = d.place else { continue };
                p.rooms[r].assistant += 1;
            }
            3 => {}
            _ => continue,
        }
        p.from = first.clone();
        done += 1;
        kinds[change] += 1;
        let best = enumerate_repair(&p);
        match solve::solve(&p).0 {
            Answer::Assigned { duties, optimal: opt, cost, .. } => {
                let r = check::check(&p, &duties);
                assert!(r.ok(), "repair {done}: checker refuses the answer: {:?}\n{text}", r.violations);
                assert_eq!(cost, cost_of(&p, &duties), "repair {done}: solver cost is not the timetable's\n{text}");
                let (list, ch) = check::changes(&p.from, &duties);
                assert!(best.is_some(), "repair {done}: assigned but enumeration finds no timetable\n{text}");
                changed += ch;
                moved += list.len();
                if opt == Some(true) {
                    optimal += 1;
                    assert_eq!(Some((ch, cost)), best, "repair {done} (change {change}): 'optimal' changes {ch} places at cost {cost}, enumeration finds {best:?}\n{text}");
                    if change == 3 {
                        let (mut a, mut b) = (duties.clone(), first.clone());
                        a.sort();
                        b.sort();
                        assert_eq!(a, b, "repair {done}: nothing changed, yet the timetable did\n{text}");
                        kept += 1;
                    }
                }
            }
            Answer::Conflict { .. } => {
                clash += 1;
                assert!(best.is_none(), "repair {done}: clash reported but a timetable exists\n{text}");
            }
            Answer::Unknown => panic!("repair {done}: no answer within the budget\n{text}"),
        }
    }
    assert!((optimal + clash) * 100 >= n * 99 && clash * 5 <= n * 2, "{optimal} of {n} repairs proven fewest changes, {clash} clashes");
    assert!(kinds.iter().all(|&k| k * 8 >= n) && clash * 50 >= n, "the changes {kinds:?} and {clash} clashes of {n} repairs do not test what they are for");
    println!(
        "repair: {n} tiny schools changed and solved again from their first timetable in {:.1} s ({} away at a duty, {} exempt, {} one more 부감독, {} unchanged): {optimal} proven fewest places changed then fairest (= enumeration), {kept} unchanged kept post for post, {clash} clashes (no timetable, by enumeration); {changed} places and {moved} posts changed in all",
        t0.elapsed().as_secs_f64(),
        kinds[0],
        kinds[1],
        kinds[2],
        kinds[3]
    );
}

/// 바뀐 곳만 고치기 in random schools: a teacher with duties is away for a day after the
/// timetable went out. The repair passes the checker, costs what its timetable costs, and
/// changes no more places than a timetable made afresh for the changed school when proven.
#[test]
fn random_repairs_checked() {
    let n = env("PROCTOR_RANDOM", 300) / 3;
    let mut rng = Rng(0x5EED_4E9B);
    let t0 = Instant::now();
    let (mut done, mut repaired, mut proven, mut clash, mut unknown) = (0, 0, 0, 0, 0);
    let (mut posts, mut most, mut afresh, mut fresh_posts) = (0usize, 0usize, 0usize, 0usize);
    let mut slowest = 0f64;
    while done < n {
        let teachers = 6 + rng.below(55) as usize;
        let days = 2 + rng.below(3) as usize;
        let periods = 1 + rng.below(3) as usize;
        let grades = 1 + rng.below(3) as usize;
        let rpg = 1 + rng.below(((teachers / grades) / 2).clamp(1, 8) as u64) as usize;
        let text = random_school(&mut rng, teachers, days, periods, grades, rpg, false, false);
        let Some(mut p) = parse(&text) else { continue };
        let Answer::Assigned { duties: first, .. } = solve::solve(&p).0 else { continue };
        let Some(d) = first.get(rng.below(first.len().max(1) as u64) as usize).copied() else { continue };
        let day = p.slots[d.slot].day;
        for s in 0..p.slots.len() {
            if p.slots[s].day == day {
                p.teachers[d.teacher].off[s] = true;
            }
        }
        done += 1;
        let fresh = solve::solve(&p).0;
        p.from = first.clone();
        let t = Instant::now();
        let (answer, _) = solve::solve(&p);
        slowest = slowest.max(t.elapsed().as_secs_f64());
        match answer {
            Answer::Assigned { duties, cost, optimal, .. } => {
                repaired += 1;
                let r = check::check(&p, &duties);
                assert!(r.ok(), "repair {done}: checker refuses: {:?}\n{text}", r.violations);
                assert_eq!(cost, cost_of(&p, &duties), "repair {done}: cost differs\n{text}");
                let (list, ch) = check::changes(&p.from, &duties);
                posts += list.len();
                most = most.max(list.len());
                if let Answer::Assigned { duties: f, .. } = &fresh {
                    let (fl, fc) = check::changes(&p.from, f);
                    afresh += 1;
                    fresh_posts += fl.len();
                    if optimal == Some(true) {
                        proven += 1;
                        assert!(ch <= fc, "repair {done}: proven fewest changes {ch} but a fresh timetable changes {fc}\n{text}");
                    }
                }
            }
            Answer::Conflict { .. } => {
                clash += 1;
                assert!(!matches!(fresh, Answer::Assigned { .. }), "repair {done}: clash, but the changed school has a timetable\n{text}");
            }
            Answer::Unknown => unknown += 1,
        }
    }
    assert!(unknown * 50 <= n && repaired * 2 >= n, "{repaired} repaired and {unknown} out of budget of {n}");
    println!(
        "repair: {n} random schools of 6 to 60 teachers, a teacher away for a day, in {:.1} s (slowest repair {:.2} s): {repaired} repaired and checked ({proven} proven fewest changes), {} posts changed on average (most {most}) against {} for a timetable made afresh, {clash} clashes, {unknown} out of budget",
        t0.elapsed().as_secs_f64(),
        slowest,
        if repaired > 0 { format!("{:.1}", posts as f64 / repaired as f64) } else { "-".into() },
        if afresh > 0 { format!("{:.1}", fresh_posts as f64 / afresh as f64) } else { "-".into() }
    );
}

#[test]
fn random_seated_schools_checked() {
    let n = env("PROCTOR_RANDOM", 300) / 3;
    let mut rng = Rng(0x5EED_5EA8);
    let t0 = Instant::now();
    let (mut assigned, mut clash, mut proofs, mut unknown, mut cuts) = (0, 0, 0, 0, 0);
    let mut slowest = 0f64;
    let mut k = 0;
    while k < n {
        let teachers = 6 + rng.below(55) as usize;
        let days = 1 + rng.below(3) as usize;
        let periods = 1 + rng.below(3) as usize;
        let grades = 1 + rng.below(3) as usize;
        let rooms = 2 + rng.below((teachers / 4).clamp(1, 14) as u64) as usize;
        let text = random_seated_school(&mut rng, teachers, days, periods, grades, rooms, false);
        let Some(p) = parse(&text) else { continue };
        k += 1;
        let t = Instant::now();
        let (answer, stats) = solve::solve(&p);
        slowest = slowest.max(t.elapsed().as_secs_f64());
        cuts += stats.late_cuts;
        match answer {
            Answer::Assigned { duties, cost, .. } => {
                assigned += 1;
                let r = check::check(&p, &duties);
                assert!(r.ok(), "seated {k}: checker refuses: {:?}\n{text}", r.violations);
                assert_eq!(cost, cost_of(&p, &duties), "seated {k}: cost differs\n{text}");
            }
            Answer::Conflict { proof, reason, rules, .. } => {
                clash += 1;
                assert!(!rules.is_empty() || reason.is_some());
                if let Some(pr) = proof {
                    proofs += 1;
                    assert!(pr.verified, "seated {k}: DRAT proof does not replay\n{text}");
                }
            }
            Answer::Unknown => unknown += 1,
        }
        if k % 25 == 0 {
            assert_eq!(proctor::solve_json(&p), proctor::solve_json(&p), "seated {k}: not deterministic");
        }
    }
    assert!(unknown * 50 <= n, "{unknown} of {n} seated schools without an answer");
    println!(
        "seated: {n} schools of 6 to 60 teachers with rooms used period by period in {:.1} s (slowest {:.2} s): {assigned} assigned and checked, {clash} clashes ({proofs} DRAT proofs replayed), {unknown} out of budget, {cuts} late Hall cuts",
        t0.elapsed().as_secs_f64(),
        slowest
    );
}

#[test]
fn random_schools_checked() {
    let n = env("PROCTOR_RANDOM", 300);
    let mut rng = Rng(0x5EED_0002);
    let t0 = Instant::now();
    let (mut assigned, mut clash, mut proofs, mut unknown, mut cuts) = (0, 0, 0, 0, 0);
    let mut slowest = 0f64;
    for k in 0..n {
        let teachers = 6 + rng.below(55) as usize;
        let days = 1 + rng.below(4) as usize;
        let periods = 1 + rng.below(3) as usize;
        let grades = 1 + rng.below(3) as usize;
        let rpg = 1 + rng.below(((teachers / grades) / 2).clamp(1, 8) as u64) as usize;
        let text = random_school(&mut rng, teachers, days, periods, grades, rpg, false, false);
        let Some(p) = parse(&text) else { continue };
        let t = Instant::now();
        let (answer, stats) = solve::solve(&p);
        slowest = slowest.max(t.elapsed().as_secs_f64());
        cuts += stats.late_cuts;
        match answer {
            Answer::Assigned { duties, cost, .. } => {
                assigned += 1;
                let r = check::check(&p, &duties);
                assert!(r.ok(), "random {k}: checker refuses: {:?}\n{text}", r.violations);
                assert_eq!(cost, cost_of(&p, &duties), "random {k}: cost differs\n{text}");
            }
            Answer::Conflict { proof, reason, rules, .. } => {
                clash += 1;
                assert!(!rules.is_empty() || reason.is_some());
                if let Some(pr) = proof {
                    proofs += 1;
                    assert!(pr.verified, "random {k}: DRAT proof does not replay\n{text}");
                }
            }
            Answer::Unknown => unknown += 1,
        }
        if k % 25 == 0 {
            // same seed, same JSON
            assert_eq!(proctor::solve_json(&p), proctor::solve_json(&p), "random {k}: not deterministic");
        }
    }
    assert!(unknown * 50 <= n, "{unknown} of {n} random schools without an answer");
    println!(
        "random: {n} schools of 6 to 60 teachers in {:.1} s (slowest {:.2} s): {assigned} assigned and checked, {clash} clashes ({proofs} DRAT proofs replayed), {unknown} out of budget, {cuts} late Hall cuts",
        t0.elapsed().as_secs_f64(),
        slowest
    );
}

/// Random schools with parent proctors (a fifth to a third as many as the teachers, half of
/// them with rooms used period by period): every answer checked, its cost the timetable's,
/// the teachers' shares even, the same seed the same JSON.
#[test]
fn random_parent_schools_checked() {
    let n = env("PROCTOR_RANDOM", 300) / 3;
    let mut rng = Rng(0x5EED_9AA0);
    let t0 = Instant::now();
    let (mut assigned, mut clash, mut proofs, mut unknown, mut cuts, mut parent_duties) = (0, 0, 0, 0, 0, 0);
    let mut slowest = 0f64;
    let mut k = 0;
    while k < n {
        let teachers = 6 + rng.below(55) as usize;
        let days = 1 + rng.below(3) as usize;
        let periods = 1 + rng.below(3) as usize;
        let grades = 1 + rng.below(3) as usize;
        let seated = k % 2 == 1;
        let text = if seated {
            let rooms = 2 + rng.below((teachers / 4).clamp(1, 14) as u64) as usize;
            random_seated_school(&mut rng, teachers, days, periods, grades, rooms, false)
        } else {
            let rpg = 1 + rng.below(((teachers / grades) / 2).clamp(1, 8) as u64) as usize;
            random_school(&mut rng, teachers, days, periods, grades, rpg, false, false)
        };
        let count = 1 + rng.below((teachers / 3) as u64) as usize;
        let text = add_parents(&mut rng, &text, seated, teachers, count);
        let Some(p) = parse(&text) else { continue };
        k += 1;
        let t = Instant::now();
        let (answer, stats) = solve::solve(&p);
        slowest = slowest.max(t.elapsed().as_secs_f64());
        cuts += stats.late_cuts;
        match answer {
            Answer::Assigned { duties, cost, .. } => {
                assigned += 1;
                let r = check::check(&p, &duties);
                assert!(r.ok(), "parents {k}: checker refuses: {:?}\n{text}", r.violations);
                assert_eq!(cost, cost_of(&p, &duties), "parents {k}: cost differs\n{text}");
                parent_duties += duties.iter().filter(|d| p.teachers[d.teacher].parent).count();
            }
            Answer::Conflict { proof, reason, rules, .. } => {
                clash += 1;
                assert!(!rules.is_empty() || reason.is_some());
                if let Some(pr) = proof {
                    proofs += 1;
                    assert!(pr.verified, "parents {k}: DRAT proof does not replay\n{text}");
                }
            }
            Answer::Unknown => unknown += 1,
        }
        if k % 25 == 0 {
            assert_eq!(proctor::solve_json(&p), proctor::solve_json(&p), "parents {k}: not deterministic");
        }
    }
    assert!(unknown * 50 <= n, "{unknown} of {n} schools with parents without an answer");
    assert!(assigned * 4 >= n && parent_duties >= assigned, "only {assigned} of {n} schools with parents assigned ({parent_duties} parents' duties)");
    println!(
        "parents: {n} schools of 6 to 60 teachers with parent proctors in {:.1} s (slowest {:.2} s): {assigned} assigned and checked ({parent_duties} parents' duties), {clash} clashes ({proofs} DRAT proofs replayed), {unknown} out of budget, {cuts} late Hall cuts",
        t0.elapsed().as_secs_f64(),
        slowest
    );
}

/// 맞바꾸기 찾기: over random schools (plain, with rooms used period by period, with parent
/// proctors), for duties drawn from each answer, every way of moving the duty to someone
/// else (them covering it, or taking it and handing back any one of their duties) is tried
/// with the checker alone: the offers are exactly the moves that keep every rule and leave
/// the holder free in that period, each with its cost change recomputed from the timetables
/// ([`cost_of`]), the fairest first.
#[test]
fn swap_offers_are_every_move_that_keeps_the_rules() {
    let n = env("PROCTOR_RANDOM", 300) / 2;
    let mut rng = Rng(0x5EED_5A9F);
    let t0 = Instant::now();
    let (mut schools, mut asked, mut swaps, mut covers, mut none, mut fairer, mut parents) = (0, 0, 0, 0, 0, 0, 0);
    let mut k = 0;
    while k < n {
        let teachers = 6 + rng.below(35) as usize;
        let days = 1 + rng.below(3) as usize;
        let periods = 1 + rng.below(3) as usize;
        let grades = 1 + rng.below(3) as usize;
        let seated = k % 3 == 1;
        let text = if seated {
            let rooms = 2 + rng.below((teachers / 4).clamp(1, 10) as u64) as usize;
            random_seated_school(&mut rng, teachers, days, periods, grades, rooms, false)
        } else {
            let rpg = 1 + rng.below(((teachers / grades) / 2).clamp(1, 6) as u64) as usize;
            random_school(&mut rng, teachers, days, periods, grades, rpg, false, false)
        };
        let text = if k % 3 == 2 {
            let count = 1 + rng.below((teachers / 3) as u64) as usize;
            add_parents(&mut rng, &text, false, teachers, count)
        } else {
            text
        };
        let Some(p) = parse(&text) else { continue };
        k += 1;
        let Answer::Assigned { duties: first, .. } = solve::solve(&p).0 else { continue };
        if first.is_empty() {
            continue;
        }
        schools += 1;
        // the answer, and a less fair timetable: the least fair offer for one duty taken
        // (asked about that duty again, moving it back is fairer)
        let j = rng.below(first.len() as u64) as usize;
        let mut worse = first.clone();
        let mut asks = vec![(first.clone(), rng.below(first.len() as u64) as usize), (first.clone(), j)];
        // a parent's duty too, when there is one
        if let Some(e) = (0..first.len()).find(|&e| p.teachers[first[e].teacher].parent) {
            asks.push((first.clone(), e));
        }
        if let Some(o) = proctor::swap::offers(&p, &first, j).last() {
            worse[j].teacher = o.teacher;
            if let Some(e) = o.back {
                worse[e].teacher = first[j].teacher;
            }
            asks.push((worse.clone(), j));
            asks.push((worse.clone(), rng.below(first.len() as u64) as usize));
        }
        for (duties, i) in asks {
            let before = cost_of(&p, &duties) as i64;
            let d = duties[i];
            asked += 1;
            let mut want = Vec::new();
            for b in (0..p.teachers.len()).filter(|&b| b != d.teacher) {
                let mut moves = vec![None];
                moves.extend((0..duties.len()).filter(|&e| duties[e].teacher == b).map(Some));
                for back in moves {
                    let mut w = duties.clone();
                    w[i].teacher = b;
                    if let Some(e) = back {
                        w[e].teacher = d.teacher;
                    }
                    let free = !w.iter().any(|x| x.teacher == d.teacher && x.slot == d.slot);
                    if free && check::check(&p, &w).ok() {
                        want.push((b, back, cost_of(&p, &w) as i64 - before));
                    }
                }
            }
            let offers = proctor::swap::offers(&p, &duties, i);
            assert!(offers.windows(2).all(|w| w[0].delta <= w[1].delta), "school {k}, duty {i}: not the fairest first\n{text}");
            let mut got: Vec<(usize, Option<usize>, i64)> = offers.iter().map(|o| (o.teacher, o.back, o.delta)).collect();
            got.sort_unstable();
            want.sort_unstable();
            assert_eq!(got, want, "school {k}, duty {i}: the offers are not the moves that keep every rule\n{text}");
            swaps += offers.iter().filter(|o| o.back.is_some()).count();
            covers += offers.iter().filter(|o| o.back.is_none()).count();
            fairer += offers.iter().filter(|o| o.delta < 0).count();
            parents += offers.iter().filter(|o| p.teachers[o.teacher].parent || p.teachers[d.teacher].parent).count();
            none += usize::from(offers.is_empty());
        }
    }
    assert!(swaps >= 100 && covers >= 100 && fairer >= 10 && parents >= 10 && none >= 1, "only {swaps} swaps, {covers} covers, {fairer} fairer, {parents} with a parent, {none} without a way: the test no longer tests them");
    println!(
        "swaps: {asked} duties of {schools} random schools in {:.1} s: {swaps} swaps and {covers} covers offered ({fairer} fairer, {parents} with a parent), exactly the moves the checker passes (every move tried), {none} duties nobody could take",
        t0.elapsed().as_secs_f64()
    );
}

/// 지난 감독: the shares checked against what they promise, without the bisection that
/// finds them. Over random schools with earlier duties written for some teachers: each share
/// lies between none and what the teacher can take; they add up to the teachers' posts
/// whenever the teachers can take them; one level explains them all (a teacher in between
/// ends the year at the level times their weight, one at none had done at least that before,
/// one at what they can take ends at most at it); a blank counts as the others' average for
/// their 감면. Three schools worked by hand come out as worked.
#[test]
fn shares_spread_the_year_evenly() {
    // three teachers alike, one exam after another (no daily limit)
    let school = |slots: usize, posts: usize, priors: &[&str]| -> Problem {
        let exams: Vec<String> = (0..slots).map(|s| format!("{{\"day\":\"2026-12-{}\",\"period\":{},\"grade\":1,\"subject\":\"국어\"}}", 14 + s / 3, s % 3 + 1)).collect();
        let ts: Vec<String> = priors.iter().enumerate().map(|(i, x)| format!("{{\"name\":\"T{i}\",\"subjects\":[\"수학\"]{}}}", if x.is_empty() { String::new() } else { format!(",\"prior\":{x}") })).collect();
        let text = format!(
            "{{\"exams\":[{}],\"rooms\":[{{\"name\":\"1-1\",\"grade\":1,\"chief\":1,\"assistant\":{}}}],\"teachers\":[{}],\"rules\":{{\"own_subject\":\"off\",\"homeroom\":false,\"max_per_day\":0,\"max_consecutive\":0}}}}",
            exams.join(","),
            posts - 1,
            ts.join(",")
        );
        parse(&text).unwrap()
    };
    let shares = |p: &Problem| model::shares(p, &model::caps(p));
    let near = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
    // 12 duties, 4 before for the first: the year's 16 are 16/3 each
    let (t, l) = shares(&school(6, 2, &["4", "0", "0"]));
    assert!(near(&t, &[4.0 / 3.0, 16.0 / 3.0, 16.0 / 3.0]) && (l - 16.0 / 3.0).abs() < 1e-6, "{t:?} {l}");
    // 6 duties: the first's 4 are more than the 3 the others reach, so none now
    let (t, l) = shares(&school(6, 1, &["4", "0", "0"]));
    assert!(near(&t, &[0.0, 3.0, 3.0]) && (l - 3.0).abs() < 1e-6, "{t:?} {l}");
    // a blank beside 4 and 2 counts as 3: 9 duties, the year's 18 are 6 each
    let p = school(9, 1, &["4", "2", ""]);
    assert!(near(&model::priors(&p), &[4.0, 2.0, 3.0]));
    assert!(near(&shares(&p).0, &[2.0, 4.0, 3.0]), "{:?}", shares(&p).0);
    // nothing written: the shares of old (an even split)
    assert!(near(&shares(&school(6, 1, &["", "", ""])).0, &[2.0, 2.0, 2.0]));

    let mut rng = Rng(0x5EED_9411);
    let (mut done, mut none_now, mut at_cap, mut blank) = (0, 0, 0, 0);
    while done < 3_000 {
        let teachers = 3 + rng.below(30) as usize;
        let days = 1 + rng.below(4) as usize;
        let periods = 1 + rng.below(3) as usize;
        let grades = 1 + rng.below(3) as usize;
        let rooms = 1 + rng.below(3) as usize;
        let text = random_school(&mut rng, teachers, days, periods, grades, rooms, false, false);
        let text = add_priors(&mut rng, &text);
        let Some(p) = parse(&text) else { continue };
        done += 1;
        let nt = p.teachers.len();
        let cap = model::caps(&p);
        let (tau, level) = model::shares(&p, &cap);
        let prior = model::priors(&p);
        let w = |t: usize| f64::from(100 - p.teachers[t].reduce.min(100)) / 100.0;
        // a blank: the others' average per weight, times theirs
        let known: Vec<usize> = (0..nt).filter(|&t| p.teachers[t].prior.is_some() && w(t) > 0.0).collect();
        let per = if known.is_empty() { 0.0 } else { known.iter().map(|&t| p.teachers[t].prior.unwrap()).sum::<f64>() / known.iter().map(|&t| w(t)).sum::<f64>() };
        for (t, &got) in prior.iter().enumerate() {
            let want = p.teachers[t].prior.unwrap_or(per * w(t));
            assert!((got - want).abs() < 1e-9, "case {done}: teacher {t} counted {got} before, want {want}\n{text}");
            if p.teachers[t].prior.is_none() && w(t) > 0.0 {
                blank += 1;
            }
        }
        let total = model::teacher_posts(&p) as f64;
        let room: f64 = (0..nt).filter(|&t| w(t) > 0.0).map(|t| cap[t] as f64).sum();
        let sum: f64 = tau.iter().sum();
        if room >= total {
            assert!((sum - total).abs() < 1e-6, "case {done}: shares add up to {sum}, posts {total}\n{text}");
        }
        for t in 0..nt {
            assert!(tau[t] >= 0.0 && tau[t] <= cap[t] as f64 + 1e-9, "case {done}: share {} outside 0..{}\n{text}", tau[t], cap[t]);
            if w(t) == 0.0 || cap[t] == 0 {
                assert!(tau[t] == 0.0, "case {done}: an exempt or absent teacher's share {}\n{text}", tau[t]);
                continue;
            }
            let year = level * w(t);
            if tau[t] > 1e-6 && tau[t] < cap[t] as f64 - 1e-6 {
                assert!((tau[t] + prior[t] - year).abs() < 1e-6, "case {done}: teacher {t} ends the year at {} not {year}\n{text}", tau[t] + prior[t]);
            } else if tau[t] <= 1e-6 {
                assert!(prior[t] >= year - 1e-6, "case {done}: teacher {t} takes none though {} before is under {year}\n{text}", prior[t]);
                if total > 0.0 {
                    none_now += 1;
                }
            } else {
                assert!(cap[t] as f64 + prior[t] <= year + 1e-6, "case {done}: teacher {t} at what they can take ends above {year}\n{text}");
                at_cap += 1;
            }
        }
    }
    assert!(none_now >= 100 && at_cap >= 100 && blank >= 1_000, "only {none_now} shares of none, {at_cap} at what they can take, {blank} blanks: the test no longer tests them");
    println!("shares: {done} schools with earlier duties: one level explains every share ({none_now} none now, {at_cap} at what they can take), {blank} blanks counted as the others' average");
}

/// 지난 감독 year after year: the easy school's timetable, its counts taken as the duties
/// before, the same exams again. Whoever did fewer must now take more, which leaves the
/// MaxSAT search on one hard SAT call (it reached a cost of 190 alone); the parts solved
/// again ([`solve`]'s large-neighbourhood search) bring it down. The year's totals are even
/// (full-time teachers within one), every rule holds, and the same seed gives the same JSON.
#[test]
fn year_after_year_shares() {
    let text = fixture("easy");
    let r = solve_text(&text);
    let p = parse(&text).unwrap();
    let duties = proctor::duties_from(r.get("duties").unwrap(), &p).unwrap();
    let mut j = json::parse(&text).unwrap();
    if let Some(Json::Arr(ts)) = j.get("teachers").cloned() {
        let mut ts = ts;
        for (t, x) in ts.iter_mut().enumerate() {
            set(x, "prior", Json::Num(duties.iter().filter(|d| d.teacher == t).count() as f64));
        }
        set(&mut j, "teachers", Json::Arr(ts));
    }
    let mut next = String::new();
    json::write(&mut next, &j);
    let t0 = Instant::now();
    let a = proctor::run("solve", next.as_bytes(), b"").meta;
    let ms = t0.elapsed().as_millis();
    assert_eq!(a, proctor::run("solve", next.as_bytes(), b"").meta, "the same seed, another answer");
    let r2 = json::parse(&a).unwrap();
    assert_eq!(r2.get("status").and_then(Json::as_str), Some("assigned"), "{a}");
    let q = parse(&next).unwrap();
    let second = proctor::duties_from(r2.get("duties").unwrap(), &q).unwrap();
    assert!(check::check(&q, &second).ok());
    let year: Vec<usize> = (0..q.teachers.len())
        .filter(|&t| q.teachers[t].reduce == 0 && !q.teachers[t].off.iter().any(|b| *b))
        .map(|t| [&duties, &second].iter().map(|ds| ds.iter().filter(|d| d.teacher == t).count()).sum())
        .collect();
    let (lo, hi) = (*year.iter().min().unwrap(), *year.iter().max().unwrap());
    assert!(hi - lo <= 1, "full-time teachers' year totals spread {lo}..{hi}");
    let cost = r2.get("cost").and_then(Json::as_usize).unwrap();
    assert!(cost <= 150, "the second exam's timetable costs {cost} (190 from MaxSAT alone)");
    println!("year: the easy school twice, its counts as 지난 감독: full-time teachers {lo}-{hi} over the year, cost {cost} in {ms} ms (190 before the parts solved again)");
}

/// Answers cut short by a tiny MaxSAT budget still report the cost of the timetable they
/// give (the long gate once found 220 reported for a timetable costing 210: one-sided
/// totalizer outputs left true by a model short of the optimum).
#[test]
fn cost_is_the_timetables_when_cut_short() {
    let mut rng = Rng(0x5EED_0003);
    let (mut short, mut done) = (0, 0);
    while done < 80 {
        let teachers = 20 + rng.below(35) as usize;
        let days = 2 + rng.below(3) as usize;
        let rooms = 2 + rng.below(3) as usize;
        let text = random_school(&mut rng, teachers, days, 3, 3, rooms, false, false);
        let Some(mut p) = parse(&text) else { continue };
        done += 1;
        p.polls = 2 + rng.below(30);
        if let (Answer::Assigned { duties, cost, optimal, lower_bound }, _) = solve::solve(&p) {
            assert_eq!(cost, cost_of(&p, &duties), "cut short {done}: reported cost is not the timetable's\n{text}");
            assert!(lower_bound <= cost);
            if optimal == Some(false) {
                short += 1;
            }
        }
    }
    println!("cut short: {done} schools on a tiny budget, {short} not proven fairest, every reported cost the timetable's own");
    assert!(short >= 10, "only {short} answers cut short: the test no longer tests anything");
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn solve_text(text: &str) -> Json {
    json::parse(&proctor::run("solve", text.as_bytes(), b"").meta).unwrap()
}

#[test]
fn fixture_schools() {
    for (name, want) in [("easy", "assigned"), ("tight", "assigned"), ("impossible", "conflict")] {
        let text = fixture(name);
        let t = Instant::now();
        let r = solve_text(&text);
        let ms = t.elapsed().as_millis();
        assert_eq!(r.get("status").and_then(Json::as_str), Some(want), "{name}: {}", proctor::run("solve", text.as_bytes(), b"").meta);
        let p = parse(&text).unwrap();
        let line = if want == "assigned" {
            let duties = proctor::duties_from(r.get("duties").unwrap(), &p).unwrap();
            let rep = check::check(&p, &duties);
            assert!(rep.ok());
            let counts: Vec<usize> = (0..p.teachers.len()).filter(|&t| p.teachers[t].reduce == 0 && !p.teachers[t].off.iter().any(|b| *b)).map(|t| rep.tally[t].count).collect();
            let (lo, hi) = (counts.iter().min().unwrap(), counts.iter().max().unwrap());
            assert!(hi - lo <= 1, "{name}: full-time teachers' counts spread {lo}..{hi}");
            format!(
                "{} teachers, {} duties, full-time {lo}-{hi} each, optimal {}",
                p.teachers.len(),
                duties.len(),
                r.get("optimal").and_then(Json::as_bool).map_or("-", |b| if b { "yes" } else { "no" })
            )
        } else {
            let c = r.get("conflict").unwrap();
            let reason = c.get("reason").and_then(Json::as_str).unwrap_or("");
            assert!(reason.contains("12/16"), "{name}: {reason}");
            reason.to_string()
        };
        println!("fixture {name}: {want} in {ms} ms: {line}");
    }
}

#[test]
fn locks_are_kept_and_checked() {
    let text = fixture("easy");
    let r = solve_text(&text);
    let duties = r.get("duties").and_then(Json::as_arr).unwrap().to_vec();
    // lock every 7th duty, re-run with another seed: the locks stay, every rule holds
    let locks: Vec<Json> = duties.iter().step_by(7).cloned().collect();
    let mut j = json::parse(&text).unwrap();
    if let Json::Obj(o) = &mut j {
        o.push(("locks".into(), Json::Arr(locks.clone())));
        o.push(("seed".into(), Json::Num(99.0)));
    }
    let mut t2 = String::new();
    json::write(&mut t2, &j);
    let r2 = solve_text(&t2);
    assert_eq!(r2.get("status").and_then(Json::as_str), Some("assigned"));
    let got = r2.get("duties").and_then(Json::as_arr).unwrap();
    for l in &locks {
        assert!(got.contains(l), "lock {l:?} lost");
    }
    // a homeroom teacher locked into their own room
    let p = parse(&text).unwrap();
    let t = (0..p.teachers.len()).find(|&t| p.teachers[t].homeroom.is_some()).unwrap();
    let r_ = p.teachers[t].homeroom.unwrap();
    let s = (0..p.slots.len()).find(|&s| p.room_active(s, r_) && p.can_work(t, s)).unwrap();
    if let Json::Obj(o) = &mut j {
        o.retain(|(k, _)| k != "locks");
        o.push(("locks".into(), json::parse(&format!("[{{\"teacher\":{t},\"slot\":{s},\"place\":{r_},\"role\":\"chief\"}}]")).unwrap()));
    }
    let mut t3 = String::new();
    json::write(&mut t3, &j);
    let r3 = solve_text(&t3);
    assert_eq!(r3.get("status").and_then(Json::as_str), Some("conflict"));
    let kinds: Vec<&str> = r3.get("conflict").unwrap().get("rules").and_then(Json::as_arr).unwrap().iter().filter_map(|x| x.get("kind").and_then(Json::as_str)).collect();
    assert_eq!(kinds, vec!["homeroom", "lock"]);
}

#[test]
fn hand_edits_are_checked() {
    let text = fixture("easy");
    let p = parse(&text).unwrap();
    let r = solve_text(&text);
    let mut duties = proctor::duties_from(r.get("duties").unwrap(), &p).unwrap();
    // move a duty to a teacher who is away then: the checker names it
    let away = (0..p.teachers.len()).find_map(|t| (0..p.slots.len()).find(|&s| p.teachers[t].off[s] && p.posts(s) > 0).map(|s| (t, s))).unwrap();
    let i = duties.iter().position(|d| d.slot == away.1).unwrap();
    duties[i].teacher = away.0;
    let rep = check::check(&p, &duties);
    assert!(rep.violations.iter().any(|v| v.rule == "away"));
    // the same through the JSON operation
    let mut body = format!("{{\"problem\":{text},\"duties\":[");
    for (k, d) in duties.iter().enumerate() {
        if k > 0 {
            body.push(',');
        }
        problem::duty_json(&mut body, &p, d);
    }
    body.push_str("]}");
    let o = json::parse(&proctor::run("check", body.as_bytes(), b"").meta).unwrap();
    assert_eq!(o.get("ok").and_then(Json::as_bool), Some(false));
}

/// 바뀐 곳만 고치기 through JSON: the previous timetable as a list (this problem's numbering)
/// or as a saved work file (matched by day, period, room and name), a teacher who left the
/// list named on the list of changes, a period gone from the timetable dropped with a note,
/// what changed reported by `solve` and by `check`, and the Excel sheet of changes.
#[test]
fn repairs_read_the_previous_timetable() {
    let text = fixture("easy");
    let old = json::parse(&text).unwrap();
    let r = solve_text(&text);
    let first = r.get("duties").unwrap().clone();
    let with = |j: &Json, k: &str, v: Json| -> String {
        let mut j = j.clone();
        if let Json::Obj(o) = &mut j {
            o.retain(|(a, _)| a != k);
            o.push((k.into(), v));
        }
        let mut t = String::new();
        json::write(&mut t, &j);
        t
    };
    // nothing changed: the same timetable, nothing to tell anyone
    let same = solve_text(&with(&old, "from", first.clone()));
    assert_eq!(same.get("duties"), Some(&first));
    assert_eq!(same.get("changed").and_then(Json::as_usize), Some(0));
    assert_eq!(same.get("changes").and_then(Json::as_arr).map(<[Json]>::len), Some(0));
    // an ordinary search says nothing of changes
    assert!(r.get("changes").is_none());
    // the busiest teacher leaves the list: a saved work file matches the rest by name
    let p = parse(&text).unwrap();
    let duties = proctor::duties_from(&first, &p).unwrap();
    let gone = (0..p.teachers.len()).max_by_key(|&t| duties.iter().filter(|d| d.teacher == t).count()).unwrap();
    let theirs = duties.iter().filter(|d| d.teacher == gone).count();
    let mut new = old.clone();
    if let Some(Json::Arr(ts)) = new.get("teachers").cloned().as_ref() {
        let mut ts = ts.clone();
        ts.remove(gone);
        new = json::parse(&with(&new, "teachers", Json::Arr(ts))).unwrap();
    }
    let work = Json::Obj(vec![("proctor".into(), Json::Num(1.0)), ("problem".into(), old.clone()), ("duties".into(), first.clone())]);
    let fixed_text = with(&new, "from", work);
    let fixed = solve_text(&fixed_text);
    assert_eq!(fixed.get("status").and_then(Json::as_str), Some("assigned"), "{fixed:?}");
    assert_eq!(fixed.get("ok").and_then(Json::as_bool), Some(true));
    let changes = fixed.get("changes").and_then(Json::as_arr).unwrap();
    let named = changes.iter().filter(|c| c.get("gone").and_then(Json::as_str) == Some(p.teachers[gone].name.as_str())).count();
    assert_eq!(named, theirs, "every duty of the teacher who left is on the list of changes by name: {changes:?}");
    assert!(changes.len() < theirs + 4, "a teacher's {theirs} duties moved {} posts", changes.len());
    let notes = fixed.get("warnings").and_then(Json::as_arr).unwrap();
    assert!(notes.iter().any(|w| w.as_str().is_some_and(|w| w.contains(&p.teachers[gone].name) && w.contains("다른 사람이 맡아요"))), "{notes:?}");
    // everyone else keeps their duties (the teachers after the one who left move up a row)
    let q = parse(&fixed_text).unwrap();
    let after = proctor::duties_from(fixed.get("duties").unwrap(), &q).unwrap();
    let kept = duties.iter().filter(|d| d.teacher != gone).filter(|d| after.contains(&Duty { teacher: if d.teacher > gone { d.teacher - 1 } else { d.teacher }, ..**d })).count();
    assert!(kept + 2 * theirs >= duties.len() - theirs, "only {kept} of {} duties kept", duties.len() - theirs);
    // check reports the changes of a hand-edited timetable too
    let body = format!("{{\"problem\":{fixed_text},\"duties\":{}}}", {
        let mut t = String::new();
        json::write(&mut t, fixed.get("duties").unwrap());
        t
    });
    let c = json::parse(&proctor::run("check", body.as_bytes(), b"").meta).unwrap();
    assert_eq!(c.get("changed"), fixed.get("changed"));
    // the workbook gains a sheet of the changes, a row per post that changed hands
    let x = proctor::run("xlsx", body.as_bytes(), b"");
    let ar = zipkit::read::Archive::open(&x.data[..]).unwrap();
    let parts: Vec<(String, Vec<u8>)> = ar.entries.iter().map(|e| (String::from_utf8_lossy(&e.name).into_owned(), ar.extract(&x.data[..], e, 1 << 26).unwrap())).collect();
    let get = |n: &str| parts.iter().find(|p| p.0 == n).map(|p| p.1.as_slice());
    let wb = xlsxread::Workbook::open(&get).unwrap();
    let names: Vec<&str> = wb.sheets().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["교사별", "고사실별", "바뀐 곳"]);
    let sheet = wb.read(2).unwrap();
    let head = sheet.rows.iter().position(|r| r.first().is_some_and(|c| c.display == "날짜·교시")).unwrap();
    assert_eq!(sheet.rows.len() - head - 1, changes.len());
    assert!(sheet.rows.iter().flatten().any(|c| c.display == format!("{}(명단에서 빠짐)", p.teachers[gone].name)));
    // a period no longer in the timetable: its duties dropped, with a note
    let mut exams = old.get("exams").and_then(Json::as_arr).unwrap().to_vec();
    let day = exams[0].get("day").cloned().unwrap();
    exams.retain(|e| !(e.get("day") == Some(&day) && e.get("period").and_then(Json::as_usize) == Some(1)));
    let shorter = json::parse(&with(&old, "exams", Json::Arr(exams))).unwrap();
    let work = Json::Obj(vec![("problem".into(), old.clone()), ("duties".into(), first.clone())]);
    let o = solve_text(&with(&shorter, "from", work));
    assert_eq!(o.get("status").and_then(Json::as_str), Some("assigned"));
    assert!(o.get("warnings").and_then(Json::as_arr).unwrap().iter().any(|w| w.as_str().is_some_and(|w| w.contains("시간표·고사실에 없어"))));
    // not a timetable: an error in words
    let bad = proctor::run("solve", with(&old, "from", Json::Str("x".into())).as_bytes(), b"");
    assert!(bad.meta.contains("지난 배정"), "{}", bad.meta);
}

#[test]
fn mutated_inputs_never_panic() {
    let mut rng = Rng(0x5EED_0003);
    let base = [fixture("easy"), fixture("tight")];
    let ops = ["prepare", "solve", "check", "xlsx", "ics", "read"];
    let mut n = 0;
    for k in 0..3_000 {
        let mut b = base[k % 2].clone().into_bytes();
        for _ in 0..1 + rng.below(6) {
            if b.is_empty() {
                b.push(b'{');
            }
            let i = rng.below(b.len() as u64) as usize;
            match rng.below(4) {
                0 => b[i] = rng.below(256) as u8,
                1 => {
                    b.remove(i);
                }
                2 => b.insert(i, b"0123456789-,[]{}\":"[rng.below(18) as usize]),
                _ => b.truncate(i),
            }
        }
        let op = ops[k % ops.len()];
        let input = if op == "check" || op == "xlsx" || op == "ics" {
            let mut v = b"{\"problem\":".to_vec();
            v.extend_from_slice(&b);
            v.extend_from_slice(b",\"duties\":[{\"slot\":0,\"place\":0,\"role\":\"chief\",\"teacher\":0}]}");
            v
        } else {
            b
        };
        // small budgets: this is about not panicking
        let o = proctor::run(op, &input, b"{}");
        assert!(o.meta.starts_with('{'));
        n += 1;
    }
    println!("mutated: {n} inputs through every operation, no panic");
}
