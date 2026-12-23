//! A timetable for the week, its JSON, and the independent checker: every rule read
//! straight from the problem, no encoding involved, with what is wrong in plain Korean.

use blockmodel::json::{self, Value};

use crate::problem::Problem;

/// When each lesson takes place and who teaches each part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Week {
    /// Slots of each lesson, increasing.
    pub slots: Vec<Vec<usize>>,
    /// Teacher of each part of each lesson.
    pub teachers: Vec<Vec<Option<usize>>>,
}

/// A rule a timetable breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// A lesson has too few or too many periods.
    Hours,
    /// A lesson has too many periods on one day, or not the double periods asked for.
    Spread,
    /// A lesson is not where it is pinned, or is where it must not be.
    Pinned,
    /// A class has two lessons at once, or one in an hour already taken.
    Class,
    /// A teacher has two lessons at once.
    Teacher,
    /// A teacher has a lesson when they cannot come.
    Off,
    /// A teacher has too many lessons a day.
    Day,
    /// A teacher has too many lessons in a row.
    Run,
    /// More lessons need a special room than there are rooms.
    Room,
    /// A teacher has more hours a week than allowed.
    Week,
    /// A part is taught by someone who may not teach it.
    Able,
}

impl Rule {
    /// Name in JSON.
    pub fn code(self) -> &'static str {
        match self {
            Rule::Hours => "hours",
            Rule::Spread => "spread",
            Rule::Pinned => "pinned",
            Rule::Class => "class",
            Rule::Teacher => "teacher",
            Rule::Off => "off",
            Rule::Day => "day",
            Rule::Run => "run",
            Rule::Room => "room",
            Rule::Week => "week",
            Rule::Able => "able",
        }
    }
}

/// One thing wrong with a timetable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// Which rule.
    pub rule: Rule,
    /// In words.
    pub text: String,
}

/// Everything wrong with `w`; empty = every rule holds.
pub fn check(p: &Problem, w: &Week) -> Vec<Fault> {
    let g = &p.grid;
    let n = g.len();
    let mut out: Vec<Fault> = Vec::new();
    let mut bad = |rule: Rule, text: String| out.push(Fault { rule, text });
    if w.slots.len() != p.lessons.len() || w.teachers.len() != p.lessons.len() {
        bad(Rule::Hours, format!("수업이 {}개인데 시간표에는 {}개예요", p.lessons.len(), w.slots.len()));
        return out;
    }
    for (l, x) in p.lessons.iter().enumerate() {
        let name = p.lesson_label(l);
        let s = &w.slots[l];
        if s.windows(2).any(|a| a[0] >= a[1]) || s.iter().any(|&s| s >= n) || w.teachers[l].len() != x.parts.len() {
            bad(Rule::Hours, format!("{name}: 시간표가 잘못되었어요"));
            return out;
        }
        if s.len() != x.hours {
            bad(Rule::Hours, format!("{name}: 한 주 {}시간인데 {}시간 놓임", x.hours, s.len()));
        }
        for &q in &x.pins {
            if !s.contains(&q) {
                bad(Rule::Pinned, format!("{name}: {}에 고정했는데 비어 있음", g.name(q)));
            }
        }
        for &q in s {
            if x.off.contains(&q) {
                bad(Rule::Pinned, format!("{name}: 두지 않기로 한 {}에 놓임", g.name(q)));
            }
        }
        let most = p.per_day(l);
        let mut pairs = 0;
        for d in 0..g.days.len() {
            let today: Vec<usize> = s.iter().copied().filter(|&q| g.day(q) == d).collect();
            if today.len() > most {
                bad(Rule::Spread, format!("{name}: {}요일에 {}번 (하루 {most}번까지)", g.days[d].name, today.len()));
            } else if x.doubles > 0 && today.len() == 2 {
                if today[1] == today[0] + 1 && g.joined(today[0]) {
                    pairs += 1;
                } else {
                    bad(Rule::Spread, format!("{name}: {}요일 두 시간이 이어지지 않음", g.days[d].name));
                }
            }
        }
        if x.doubles > 0 && pairs != x.doubles && s.len() == x.hours {
            bad(Rule::Spread, format!("{name}: 연강이 {}번이어야 하는데 {pairs}번", x.doubles));
        }
    }

    // Classes.
    for (c, name) in p.classes.iter().enumerate() {
        for (q, closed) in p.class_off(c).into_iter().enumerate() {
            let here: Vec<usize> = (0..p.lessons.len())
                .filter(|&l| p.lessons[l].classes.contains(&c) && w.slots[l].contains(&q))
                .collect();
            if here.len() > 1 {
                let what: Vec<&str> = here.iter().map(|&l| p.lessons[l].name.as_str()).collect();
                bad(Rule::Class, format!("{name}반 {}: {}이(가) 겹침", g.name(q), what.join(", ")));
            }
            if closed && !here.is_empty() {
                let f = p.fixed.iter().find(|f| f.classes.contains(&c) && f.slots.contains(&q));
                let f = f.map_or("", |f| f.name.as_str());
                bad(Rule::Class, format!("{name}반 {}: {f} 시간에 {}", g.name(q), p.lessons[here[0]].name));
            }
        }
    }

    // Teachers.
    let limits = p.week_limits();
    let able = p.able();
    for (t, x) in p.teachers.iter().enumerate() {
        let off = p.teacher_off(t);
        let mut at: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
        let mut load = 0;
        for l in 0..p.lessons.len() {
            for (k, &who) in w.teachers[l].iter().enumerate() {
                if who == Some(t) {
                    load += w.slots[l].len();
                    w.slots[l].iter().for_each(|&q| at[q].push((l, k)));
                }
            }
        }
        for q in 0..n {
            if at[q].len() > 1 {
                let what: Vec<String> = at[q].iter().map(|&(l, k)| p.part_label(l, k)).collect();
                bad(Rule::Teacher, format!("{} 선생님 {}: {}이(가) 겹침", x.name, g.name(q), what.join(", ")));
            }
            if off[q] && !at[q].is_empty() {
                let (l, k) = at[q][0];
                bad(Rule::Off, format!("{} 선생님 {}: 올 수 없는 시간에 {}", x.name, g.name(q), p.part_label(l, k)));
            }
        }
        for d in 0..g.days.len() {
            let c = g.slots(d).filter(|&q| !at[q].is_empty()).count();
            if c > p.day_limit(t) {
                let day = &g.days[d].name;
                bad(Rule::Day, format!("{} 선생님 {day}요일: {c}시간 (하루 {}시간까지)", x.name, p.day_limit(t)));
            }
        }
        for (a, len) in runs(p, |q| !at[q].is_empty()) {
            if len > p.run_limit(t) {
                let (from, limit) = (g.name(a), p.run_limit(t));
                bad(Rule::Run, format!("{} 선생님 {from}부터 {len}시간 연달아 (연속 {limit}시간까지)", x.name));
            }
        }
        if load > limits[t] {
            bad(Rule::Week, format!("{} 선생님: 한 주 {load}시간 ({}시간까지)", x.name, limits[t]));
        }
    }
    for l in 0..p.lessons.len() {
        for (k, &who) in w.teachers[l].iter().enumerate() {
            let now = p.lessons[l].parts[k].teacher;
            if who == now {
                continue;
            }
            let ok = who.is_some_and(|t| p.candidates(l, k, &able).contains(&t));
            if !ok {
                let name = who.and_then(|t| p.teachers.get(t)).map_or("아무도 없음", |t| t.name.as_str());
                bad(Rule::Able, format!("{}: {name} 선생님은 맡을 수 없는 수업", p.part_label(l, k)));
            }
        }
    }

    // Special rooms.
    for (r, room) in p.rooms.iter().enumerate() {
        for q in 0..n {
            let mut what: Vec<String> = Vec::new();
            for (l, x) in p.lessons.iter().enumerate() {
                if w.slots[l].contains(&q) {
                    what.extend((0..x.parts.len()).filter(|&k| x.parts[k].room == Some(r)).map(|k| p.part_label(l, k)));
                }
            }
            if what.len() > room.count {
                bad(
                    Rule::Room,
                    format!(
                        "{} {}: {}개뿐인데 {}개 수업 ({})",
                        room.name,
                        g.name(q),
                        room.count,
                        what.len(),
                        what.join(", ")
                    ),
                );
            }
        }
    }
    out
}

/// Runs of consecutive busy slots (a lunch break and a night end a run): first slot, length.
pub fn runs(p: &Problem, busy: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let g = &p.grid;
    let mut out = Vec::new();
    let mut s = 0;
    while s < g.len() {
        if !busy(s) {
            s += 1;
            continue;
        }
        let a = s;
        while g.joined(s) && busy(s + 1) {
            s += 1;
        }
        out.push((a, s - a + 1));
        s += 1;
    }
    out
}

/// A part whose teacher is not the one the plan gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    /// Lesson.
    pub lesson: usize,
    /// Part of the lesson.
    pub part: usize,
    /// Teacher in the plan.
    pub from: usize,
    /// Teacher in the timetable.
    pub to: usize,
}

/// Parts whose teacher changed.
pub fn changes(p: &Problem, w: &Week) -> Vec<Change> {
    let mut out = Vec::new();
    for (l, x) in p.lessons.iter().enumerate() {
        for (k, part) in x.parts.iter().enumerate() {
            if let (Some(from), Some(to)) = (part.teacher, w.teachers[l][k]) {
                if from != to {
                    out.push(Change { lesson: l, part: k, from, to });
                }
            }
        }
    }
    out
}

impl Week {
    /// The timetable as JSON: each lesson's times, and the parts whose teacher changed.
    pub fn to_value(&self, p: &Problem) -> Value {
        let times = self.slots.iter().map(|s| Value::Arr(s.iter().map(|&q| json::s(&p.grid.name(q))).collect()));
        let changed = changes(p, self).into_iter().map(|c| {
            json::obj([
                ("lesson", json::int(c.lesson)),
                ("part", json::int(c.part)),
                ("from", json::s(&p.teachers[c.from].name)),
                ("to", json::s(&p.teachers[c.to].name)),
            ])
        });
        json::obj([("times", Value::Arr(times.collect())), ("changed", Value::Arr(changed.collect()))])
    }

    /// Read a timetable for `p` as [`Week::to_value`] writes it.
    pub fn from_value(p: &Problem, v: &Value) -> Result<Week, String> {
        let Some(Value::Arr(times)) = v.get("times") else {
            return Err("times(수업마다 놓인 시간)가 없어요".into());
        };
        if times.len() != p.lessons.len() {
            return Err(format!("시간표의 수업은 {}개인데 파일의 수업은 {}개예요", times.len(), p.lessons.len()));
        }
        let mut slots = Vec::with_capacity(times.len());
        for (l, x) in times.iter().enumerate() {
            let Value::Arr(a) = x else { return Err(format!("times[{l}]: 시간 목록이어야 해요")) };
            let mut s = Vec::new();
            for y in a {
                let Value::Str(y) = y else { return Err(format!("times[{l}]: 시간은 '월1'처럼 적어요")) };
                s.extend(p.grid.parse(y).map_err(|e| format!("times[{l}]: {e}"))?);
            }
            s.sort_unstable();
            s.dedup();
            slots.push(s);
        }
        let mut teachers: Vec<Vec<Option<usize>>> =
            p.lessons.iter().map(|x| x.parts.iter().map(|k| k.teacher).collect()).collect();
        if let Some(Value::Arr(a)) = v.get("changed") {
            for (i, c) in a.iter().enumerate() {
                let num = |k: &str| match c.get(k) {
                    Some(Value::Int(n)) if *n >= 0 => Some(*n as usize),
                    _ => None,
                };
                let to = match c.get("to") {
                    Some(Value::Str(s)) => p.teachers.iter().position(|t| t.name == *s),
                    _ => None,
                };
                let (Some(l), Some(k), Some(to)) = (num("lesson"), num("part"), to) else {
                    return Err(format!("changed[{i}]: lesson, part, to(선생님 이름)가 있어야 해요"));
                };
                let place = teachers.get_mut(l).and_then(|x| x.get_mut(k));
                *place.ok_or_else(|| format!("changed[{i}]: 없는 수업이에요"))? = Some(to);
            }
        }
        Ok(Week { slots, teachers })
    }
}
