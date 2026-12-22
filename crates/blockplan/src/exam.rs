//! 고사 시간표: the period each course's written exam goes in.
//!
//! Under 고교학점제 every student has their own courses, so before each exam week the school
//! has to find which exams may share a period (no student takes both) and spread each
//! student's exams over the days. This module is that problem as weighted MaxSAT with its
//! own checker, in the same shape as the block plan:
//!
//! - hard: every exam in exactly one period it may use (a day and/or a period the school
//!   fixed); no student with two exams in one period; no student with more than
//!   `max_per_day` exams in a day;
//! - soft: each exam a student has in a day beyond `easy_per_day` costs 1 (students with
//!   the same exams are counted together, weighted by their number).
//!
//! [`bound`] gives reasons a person can check by hand before solving: a student with more
//! exams than the days hold, courses that pairwise share students and outnumber the
//! periods, two fixed exams in one period with a student in both, and students whose exam
//! count forces a day heavier than `easy_per_day`. [`check`] judges any timetable (the
//! solver's or one edited by hand) from the model alone; [`solve`] (linear search, then
//! simulated annealing with Kempe-chain moves, then core-guided search) keeps only
//! timetables the checker passes, at the checker's cost. [`draft`] makes the exam week of a
//! project and its block plan.

use std::collections::BTreeMap;

use blockmodel::json::{self, Value};
use satkit::maxsat::{self, Algorithm, Hooks, Options, Outcome};

use crate::josa;
use crate::solve::Status;

/// Most exam days accepted.
pub const MAX_DAYS: usize = 31;
/// Most periods in a day.
pub const MAX_PERIODS: u32 = 12;
/// Most exams accepted.
pub const MAX_EXAMS: usize = 2048;
/// Most students accepted.
pub const MAX_STUDENTS: usize = 50_000;
/// Most exams one student may have.
pub const MAX_PER_STUDENT: usize = 64;

/// An exam day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    /// Its name on the timetable ("12/15(월)", "1일차").
    pub name: String,
    /// Exam periods that day (1, 2, ...).
    pub periods: u32,
}

/// A course's written exam.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exam {
    /// The course name.
    pub id: String,
    /// The day it must be on, when the school fixed one.
    pub day: Option<usize>,
    /// The period it must be in (1-based), when the school fixed one.
    pub period: Option<u32>,
}

/// A student and the exams they sit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taker {
    /// 학번 or another unique id.
    pub id: String,
    /// Name, empty when unknown.
    pub name: String,
    /// Exam indices, no repeats.
    pub exams: Vec<usize>,
}

/// An exam week.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExamModel {
    /// Title for files and sheets ("2027학년도 1학기 기말고사").
    pub title: String,
    /// The days, in order.
    pub days: Vec<Day>,
    /// The exams.
    pub exams: Vec<Exam>,
    /// The students.
    pub students: Vec<Taker>,
    /// No student sits more exams than this in a day.
    pub max_per_day: u32,
    /// Each exam a student has in a day beyond this costs 1.
    pub easy_per_day: u32,
}

/// A period of a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slot {
    /// Day index.
    pub day: usize,
    /// Period, from 1.
    pub period: u32,
}

/// Where each exam is: `at[e]` for exam `e`, `None` when it has no period (a hand edit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timetable {
    /// Per exam.
    pub at: Vec<Option<Slot>>,
}

fn err(path: impl core::fmt::Display, msg: impl core::fmt::Display) -> String {
    let p = path.to_string();
    if p.is_empty() { msg.to_string() } else { format!("{p}: {msg}") }
}

fn uint(v: Option<&Value>, path: &str, lo: i64, hi: i64) -> Result<Option<u32>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Int(n)) if (lo..=hi).contains(n) => Ok(Some(*n as u32)),
        Some(Value::Int(n)) => Err(err(path, format!("{n}은(는) {lo}부터 {hi}까지여야 해요"))),
        Some(Value::Str(s)) => match s.trim().parse::<i64>() {
            Ok(n) if (lo..=hi).contains(&n) => Ok(Some(n as u32)),
            _ => Err(err(path, format!("'{s}'은(는) {lo}부터 {hi}까지의 수여야 해요"))),
        },
        Some(x) => Err(err(path, format!("수여야 하는데 {}이에요", x.type_name()))),
    }
}

fn text(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::Str(s)) => Some(s.trim()),
        _ => None,
    }
}

fn list<'a>(v: &'a Value, key: &str) -> Result<&'a [Value], String> {
    match v.get(key) {
        Some(Value::Arr(a)) => Ok(a),
        None => Ok(&[]),
        Some(x) => Err(err(key, format!("목록이어야 하는데 {}이에요", x.type_name()))),
    }
}

impl ExamModel {
    /// Every period of every day, in order.
    pub fn slots(&self) -> Vec<Slot> {
        let mut out = Vec::new();
        for (d, day) in self.days.iter().enumerate() {
            for p in 1..=day.periods {
                out.push(Slot { day: d, period: p });
            }
        }
        out
    }

    /// "12/15(월) 2교시".
    pub fn slot_name(&self, s: Slot) -> String {
        match self.days.get(s.day) {
            Some(d) => format!("{} {}교시", d.name, s.period),
            None => format!("{}일 {}교시", s.day + 1, s.period),
        }
    }

    /// May exam `e` go in `s`?
    pub fn allows(&self, e: usize, s: Slot) -> bool {
        let x = &self.exams[e];
        s.day < self.days.len()
            && s.period >= 1
            && s.period <= self.days[s.day].periods
            && x.day.is_none_or(|d| d == s.day)
            && x.period.is_none_or(|p| p == s.period)
    }

    /// The students who sit each exam.
    pub fn takers(&self) -> Vec<Vec<usize>> {
        let mut out = vec![Vec::new(); self.exams.len()];
        for (s, st) in self.students.iter().enumerate() {
            for &e in &st.exams {
                out[e].push(s);
            }
        }
        out
    }

    /// Students with the same exams, together: (sorted exams, their students).
    pub fn groups(&self) -> Vec<(Vec<usize>, Vec<usize>)> {
        let mut by: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
        for (s, st) in self.students.iter().enumerate() {
            let mut k = st.exams.clone();
            k.sort_unstable();
            by.entry(k).or_default().push(s);
        }
        by.into_iter().collect()
    }

    /// Pairs of exams with a student in both, with that number of students.
    pub fn shared(&self) -> BTreeMap<(usize, usize), u32> {
        let mut out = BTreeMap::new();
        for (exams, who) in self.groups() {
            for (i, &a) in exams.iter().enumerate() {
                for &b in &exams[i + 1..] {
                    *out.entry((a.min(b), a.max(b))).or_insert(0) += who.len() as u32;
                }
            }
        }
        out
    }

    /// The exams a day can hold for one student before the limit, and before it gets heavy.
    fn caps(&self) -> (u64, u64) {
        let max = self.days.iter().map(|d| u64::from(d.periods.min(self.max_per_day))).sum();
        let easy = self.days.iter().map(|d| u64::from(d.periods.min(self.easy_per_day))).sum();
        (max, easy)
    }

    /// Read a model from JSON (see the module docs; the page and the CLI write it).
    pub fn from_value(v: &Value) -> Result<ExamModel, String> {
        if !matches!(v, Value::Obj(_)) {
            return Err(String::from("고사 설정은 JSON 객체여야 해요"));
        }
        let title = text(v.get("title")).unwrap_or("").to_string();
        let mut days = Vec::new();
        let mut day_at: BTreeMap<String, usize> = BTreeMap::new();
        for (i, d) in list(v, "days")?.iter().enumerate() {
            let path = format!("days[{i}]");
            let name = text(d.get("name")).filter(|s| !s.is_empty()).unwrap_or("").to_string();
            if name.is_empty() {
                return Err(err(&path, "시험 날의 이름이 비었어요"));
            }
            if day_at.insert(name.clone(), i).is_some() {
                return Err(err(&path, format!("시험 날 '{name}'이(가) 두 번 나와요")));
            }
            let periods = uint(d.get("periods"), &format!("{path}.periods"), 1, i64::from(MAX_PERIODS))?.unwrap_or(3);
            days.push(Day { name, periods });
        }
        if days.is_empty() {
            return Err(String::from("days: 시험 날이 하루도 없어요"));
        }
        if days.len() > MAX_DAYS {
            return Err(format!("days: 시험 날은 {MAX_DAYS}일까지예요"));
        }
        let most = days.iter().map(|d| d.periods).max().unwrap_or(1);
        let max_per_day = uint(v.get("max_per_day"), "max_per_day", 1, i64::from(MAX_PERIODS))?.unwrap_or(most);
        let easy_per_day =
            uint(v.get("easy_per_day"), "easy_per_day", 0, i64::from(MAX_PERIODS))?.unwrap_or(2).min(max_per_day);
        let mut exams = Vec::new();
        let mut exam_at: BTreeMap<String, usize> = BTreeMap::new();
        for (i, x) in list(v, "exams")?.iter().enumerate() {
            let path = format!("exams[{i}]");
            let id = match x {
                Value::Str(s) => s.trim(),
                _ => text(x.get("id")).unwrap_or(""),
            }
            .to_string();
            if id.is_empty() {
                return Err(err(&path, "과목 이름이 비었어요"));
            }
            if exam_at.insert(id.clone(), i).is_some() {
                return Err(err(&path, format!("과목 '{id}'이(가) 두 번 나와요")));
            }
            let day = match x.get("day") {
                None | Some(Value::Null) => None,
                Some(Value::Str(s)) if s.trim().is_empty() => None,
                Some(Value::Str(s)) => match day_at.get(s.trim()) {
                    Some(&d) => Some(d),
                    None => return Err(err(format!("{path}.day"), format!("'{s}'은(는) 시험 날에 없어요"))),
                },
                Some(o) => {
                    return Err(err(format!("{path}.day"), format!("날 이름이어야 하는데 {}이에요", o.type_name())));
                }
            };
            let period = uint(x.get("period"), &format!("{path}.period"), 1, i64::from(MAX_PERIODS))?;
            if let (Some(d), Some(p)) = (day, period) {
                if p > days[d].periods {
                    return Err(err(
                        format!("{path}.period"),
                        format!("{}에는 {}교시까지만 있어요", days[d].name, days[d].periods),
                    ));
                }
            }
            if let (None, Some(p)) = (day, period) {
                if !days.iter().any(|d| d.periods >= p) {
                    return Err(err(format!("{path}.period"), format!("{p}교시가 있는 날이 없어요")));
                }
            }
            exams.push(Exam { id, day, period });
        }
        if exams.len() > MAX_EXAMS {
            return Err(format!("exams: 과목은 {MAX_EXAMS}개까지예요"));
        }
        let mut students = Vec::new();
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for (i, s) in list(v, "students")?.iter().enumerate() {
            let path = format!("students[{i}]");
            let id = text(s.get("id")).unwrap_or("").to_string();
            if id.is_empty() {
                return Err(err(&path, "학번이 비었어요"));
            }
            if seen.insert(id.clone(), i).is_some() {
                return Err(err(&path, format!("학생 '{id}'이(가) 두 번 나와요")));
            }
            let name = text(s.get("name")).unwrap_or("").to_string();
            let mut mine = Vec::new();
            for (j, c) in list(s, "exams").map_err(|e| err(&path, e))?.iter().enumerate() {
                let Value::Str(c) = c else {
                    return Err(err(format!("{path}.exams[{j}]"), "과목 이름이어야 해요"));
                };
                let Some(&e) = exam_at.get(c.trim()) else {
                    return Err(err(format!("{path}.exams[{j}]"), format!("'{c}'은(는) 과목 목록에 없어요")));
                };
                if mine.contains(&e) {
                    return Err(err(format!("{path}.exams[{j}]"), format!("'{c}'이(가) 두 번 나와요")));
                }
                mine.push(e);
            }
            if mine.len() > MAX_PER_STUDENT {
                return Err(err(&path, format!("한 학생의 시험은 {MAX_PER_STUDENT}과목까지예요")));
            }
            students.push(Taker { id, name, exams: mine });
        }
        if students.len() > MAX_STUDENTS {
            return Err(format!("students: 학생은 {MAX_STUDENTS}명까지예요"));
        }
        Ok(ExamModel { title, days, exams, students, max_per_day, easy_per_day })
    }

    /// Parse JSON text.
    pub fn parse(text: &str) -> Result<ExamModel, String> {
        let v =
            json::parse(text).map_err(|e| format!("고사 설정이 JSON이 아니에요 ({}번째 바이트: {})", e.pos, e.msg))?;
        ExamModel::from_value(&v)
    }

    /// The model as JSON (what [`ExamModel::from_value`] reads).
    pub fn to_value(&self) -> Value {
        let days = self
            .days
            .iter()
            .map(|d| json::obj([("name", json::s(&d.name)), ("periods", json::int(d.periods))]))
            .collect();
        let exams = self
            .exams
            .iter()
            .map(|x| {
                let mut f = vec![(String::from("id"), json::s(&x.id))];
                if let Some(d) = x.day {
                    f.push((String::from("day"), json::s(&self.days[d].name)));
                }
                if let Some(p) = x.period {
                    f.push((String::from("period"), json::int(p)));
                }
                Value::Obj(f)
            })
            .collect();
        let students = self
            .students
            .iter()
            .map(|s| {
                let mut f = vec![(String::from("id"), json::s(&s.id))];
                if !s.name.is_empty() {
                    f.push((String::from("name"), json::s(&s.name)));
                }
                f.push((
                    String::from("exams"),
                    Value::Arr(s.exams.iter().map(|&e| json::s(&self.exams[e].id)).collect()),
                ));
                Value::Obj(f)
            })
            .collect();
        json::obj([
            ("title", json::s(&self.title)),
            ("days", Value::Arr(days)),
            ("max_per_day", json::int(self.max_per_day)),
            ("easy_per_day", json::int(self.easy_per_day)),
            ("exams", Value::Arr(exams)),
            ("students", Value::Arr(students)),
        ])
    }
}

impl Timetable {
    /// Read `{"exams": [{"exam", "day", "period"}, ...]}`; exams not listed have no period.
    pub fn from_value(m: &ExamModel, v: &Value) -> Result<Timetable, String> {
        let mut at = vec![None; m.exams.len()];
        for (i, x) in list(v, "exams")?.iter().enumerate() {
            let path = format!("exams[{i}]");
            let name = text(x.get("exam")).unwrap_or("");
            let Some(e) = m.exams.iter().position(|c| c.id == name) else {
                return Err(err(&path, format!("'{name}'은(는) 과목 목록에 없어요")));
            };
            let day = text(x.get("day")).unwrap_or("");
            let Some(d) = m.days.iter().position(|d| d.name == day) else {
                return Err(err(&path, format!("'{day}'은(는) 시험 날에 없어요")));
            };
            let p = uint(x.get("period"), &format!("{path}.period"), 1, i64::from(m.days[d].periods))?
                .ok_or_else(|| err(&path, "교시가 없어요"))?;
            if at[e].is_some() {
                return Err(err(&path, format!("'{name}'이(가) 두 번 나와요")));
            }
            at[e] = Some(Slot { day: d, period: p });
        }
        Ok(Timetable { at })
    }

    /// Parse JSON text.
    pub fn parse(m: &ExamModel, text: &str) -> Result<Timetable, String> {
        let v = json::parse(text)
            .map_err(|e| format!("시간표 파일이 JSON이 아니에요 ({}번째 바이트: {})", e.pos, e.msg))?;
        Timetable::from_value(m, &v)
    }

    /// The timetable as JSON, by day and period.
    pub fn to_value(&self, m: &ExamModel) -> Value {
        let mut order: Vec<usize> = (0..m.exams.len()).filter(|&e| self.at[e].is_some()).collect();
        order.sort_by_key(|&e| (self.at[e], e));
        Value::Arr(
            order
                .into_iter()
                .map(|e| {
                    let s = self.at[e].unwrap_or(Slot { day: 0, period: 1 });
                    json::obj([
                        ("exam", json::s(&m.exams[e].id)),
                        ("day", json::s(&m.days[s.day].name)),
                        ("period", json::int(s.period)),
                    ])
                })
                .collect(),
        )
    }
}

// ---- the checker ----------------------------------------------------------------------

/// Two exams in one period with students in both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    /// Where.
    pub slot: Slot,
    /// The two exams.
    pub exams: (usize, usize),
    /// The students in both.
    pub students: Vec<usize>,
}

/// A student's day with more exams than wanted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Load {
    /// The student.
    pub student: usize,
    /// The day.
    pub day: usize,
    /// The exams that day, by period.
    pub exams: Vec<usize>,
}

/// The checker's verdict on a timetable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExamReport {
    /// Exams with no period.
    pub unplaced: Vec<usize>,
    /// Exams outside the day or period fixed for them.
    pub misplaced: Vec<usize>,
    /// Students with two exams at once.
    pub clashes: Vec<Clash>,
    /// Student days over `max_per_day`.
    pub over: Vec<Load>,
    /// Student days over `easy_per_day` (the over ones too).
    pub heavy: Vec<Load>,
    /// Exams beyond `easy_per_day`, summed over every student and day.
    pub cost: u64,
}

impl ExamReport {
    /// Broken hard rules.
    pub fn hard(&self) -> usize {
        self.unplaced.len() + self.misplaced.len() + self.clashes.len() + self.over.len()
    }

    /// Every hard rule kept.
    pub fn feasible(&self) -> bool {
        self.hard() == 0
    }

    /// One Korean line per broken hard rule.
    pub fn messages(&self, m: &ExamModel) -> Vec<String> {
        let mut out = Vec::new();
        for &e in &self.unplaced {
            out.push(format!("{}: 시험 시간이 없어요", m.exams[e].id));
        }
        for &e in &self.misplaced {
            let x = &m.exams[e];
            let want = match (x.day, x.period) {
                (Some(d), Some(p)) => format!("{} {}교시", m.days[d].name, p),
                (Some(d), None) => m.days[d].name.clone(),
                (None, Some(p)) => format!("{p}교시"),
                (None, None) => String::new(),
            };
            out.push(format!("{}: {want}에 보기로 정했는데 다른 시간에 있어요", x.id));
        }
        for c in &self.clashes {
            let (a, b) = (&m.exams[c.exams.0].id, &m.exams[c.exams.1].id);
            out.push(format!(
                "{}: {}{} {}{} 함께 보는 학생 {}명이 같은 시간에 두 시험을 봐요 ({})",
                m.slot_name(c.slot),
                a,
                josa(a, "과", "와"),
                b,
                josa(b, "을", "를"),
                c.students.len(),
                who(m, &c.students, 3)
            ));
        }
        for l in &self.over {
            out.push(format!(
                "{}: {}에 시험이 {}과목이라 하루 최대 {}과목을 넘어요 ({})",
                who(m, &[l.student], 1),
                m.days[l.day].name,
                l.exams.len(),
                m.max_per_day,
                names(m, &l.exams)
            ));
        }
        out
    }
}

/// "20101 김하늘, 20102 이바다 외 3명".
pub fn who(m: &ExamModel, students: &[usize], most: usize) -> String {
    let mut parts: Vec<String> = students
        .iter()
        .take(most)
        .map(|&s| {
            let st = &m.students[s];
            if st.name.is_empty() { st.id.clone() } else { format!("{} {}", st.id, st.name) }
        })
        .collect();
    if students.len() > most {
        parts.push(format!("외 {}명", students.len() - most));
        let tail = parts.pop().unwrap_or_default();
        return format!("{} {tail}", parts.join(", "));
    }
    parts.join(", ")
}

/// "물리학, 화학".
pub fn names(m: &ExamModel, exams: &[usize]) -> String {
    exams.iter().map(|&e| m.exams[e].id.as_str()).collect::<Vec<_>>().join(", ")
}

/// Judge `t` against every rule of `m`, from the model alone.
pub fn check(m: &ExamModel, t: &Timetable) -> ExamReport {
    let mut r = ExamReport {
        unplaced: Vec::new(),
        misplaced: Vec::new(),
        clashes: Vec::new(),
        over: Vec::new(),
        heavy: Vec::new(),
        cost: 0,
    };
    for e in 0..m.exams.len() {
        match t.at.get(e).copied().flatten() {
            None => r.unplaced.push(e),
            Some(s) if !m.allows(e, s) => r.misplaced.push(e),
            Some(_) => {}
        }
    }
    let at = |e: usize| t.at.get(e).copied().flatten();
    // Clashes: per pair of exams in one period, the students in both.
    let mut clash: BTreeMap<(Slot, usize, usize), Vec<usize>> = BTreeMap::new();
    for (s, st) in m.students.iter().enumerate() {
        let mut mine: Vec<(Slot, usize)> = st.exams.iter().filter_map(|&e| at(e).map(|x| (x, e))).collect();
        mine.sort_unstable();
        for (i, &(x, a)) in mine.iter().enumerate() {
            for &(y, b) in &mine[i + 1..] {
                if x != y {
                    break;
                }
                clash.entry((x, a.min(b), a.max(b))).or_default().push(s);
            }
        }
        // Days.
        let mut i = 0;
        while i < mine.len() {
            let d = mine[i].0.day;
            let mut j = i;
            while j < mine.len() && mine[j].0.day == d {
                j += 1;
            }
            let n = (j - i) as u32;
            if n > m.easy_per_day {
                let l = Load { student: s, day: d, exams: mine[i..j].iter().map(|&(_, e)| e).collect() };
                r.cost += u64::from(n - m.easy_per_day);
                if n > m.max_per_day {
                    r.over.push(l.clone());
                }
                r.heavy.push(l);
            }
            i = j;
        }
    }
    r.clashes = clash.into_iter().map(|((slot, a, b), students)| Clash { slot, exams: (a, b), students }).collect();
    r
}

// ---- reasons before solving -----------------------------------------------------------

/// A reason a person can check by hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExamReason {
    /// A student has more exams than the days hold at `max_per_day` (no timetable).
    TooMany {
        /// The student.
        student: usize,
        /// Their exams.
        exams: usize,
        /// What the days hold.
        cap: u64,
    },
    /// Exams that pairwise share a student, more of them than there are periods (no
    /// timetable).
    Clique {
        /// The exams.
        exams: Vec<usize>,
        /// Periods in all.
        slots: usize,
    },
    /// Two exams fixed to the same period with a student in both (no timetable).
    Fixed {
        /// The two exams.
        exams: (usize, usize),
        /// The period.
        slot: Slot,
        /// Students in both.
        students: u32,
    },
    /// Students with `exams` exams each, more than the days hold at `easy_per_day`: each
    /// has at least `each` exams beyond it.
    Heavy {
        /// Exams per student.
        exams: usize,
        /// How many such students.
        students: usize,
        /// Exams beyond `easy_per_day` each, at least.
        each: u64,
    },
}

/// Reasons and what they prove.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExamBound {
    /// No timetable keeps the hard rules.
    pub none: bool,
    /// Lower bound on the cost of any timetable.
    pub cost: u64,
    /// Largest set of exams found that pairwise share students (a lower bound on the
    /// periods needed).
    pub clique: Vec<usize>,
    /// The reasons, hard ones first.
    pub reasons: Vec<ExamReason>,
}

impl ExamBound {
    /// One Korean line per reason.
    pub fn messages(&self, m: &ExamModel) -> Vec<String> {
        let days = m.days.len();
        self.reasons
            .iter()
            .map(|r| match r {
                ExamReason::TooMany { student, exams, cap } => format!(
                    "{}: 시험이 {exams}과목인데 하루 최대 {}과목씩 {days}일이면 {cap}과목까지라 시간표가 없어요",
                    who(m, &[*student], 1),
                    m.max_per_day
                ),
                ExamReason::Clique { exams, slots } => format!(
                    "과목 {}개({})는 둘씩 모두 함께 보는 학생이 있어 서로 다른 시간이 {}개 필요한데, 시험 시간은 {slots}개뿐이에요",
                    exams.len(),
                    names(m, exams),
                    exams.len()
                ),
                ExamReason::Fixed { exams, slot, students } => {
                    let (a, b) = (&m.exams[exams.0].id, &m.exams[exams.1].id);
                    format!(
                        "{}{} {}{} 둘 다 {}에 정했는데 함께 보는 학생이 {students}명 있어요",
                        a,
                        josa(a, "과", "와"),
                        b,
                        josa(b, "을", "를"),
                        m.slot_name(*slot)
                    )
                }
                ExamReason::Heavy { exams, students, each } => format!(
                    "시험이 {exams}과목인 학생 {students}명은 {days}일 동안 하루 {}과목까지 보면 {}과목만 볼 수 있어서, 한 사람에 {each}과목씩은 하루 {}과목을 넘겨 봐요 (모두 {})",
                    m.easy_per_day,
                    m.caps().1,
                    m.easy_per_day,
                    *each * *students as u64
                ),
            })
            .collect()
    }
}

/// A large set of exams that pairwise share students (greedy from each exam).
fn clique(n: usize, shared: &BTreeMap<(usize, usize), u32>) -> Vec<usize> {
    let mut adj = vec![Vec::new(); n];
    for &(a, b) in shared.keys() {
        adj[a].push(b);
        adj[b].push(a);
    }
    for a in adj.iter_mut() {
        a.sort_unstable();
    }
    let mut best: Vec<usize> = Vec::new();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&v| core::cmp::Reverse(adj[v].len()));
    for &v in order.iter().take(64) {
        let mut c = vec![v];
        let mut cand: Vec<usize> = adj[v].clone();
        cand.sort_by_key(|&u| core::cmp::Reverse(adj[u].len()));
        for u in cand {
            if c.iter().all(|&w| adj[u].binary_search(&w).is_ok()) {
                c.push(u);
            }
        }
        if c.len() > best.len() {
            best = c;
        }
    }
    best.sort_unstable();
    best
}

/// Reasons before solving (see [`ExamReason`]).
pub fn bound(m: &ExamModel) -> ExamBound {
    let mut reasons = Vec::new();
    let (cap, easy_cap) = m.caps();
    for (s, st) in m.students.iter().enumerate() {
        if st.exams.len() as u64 > cap {
            reasons.push(ExamReason::TooMany { student: s, exams: st.exams.len(), cap });
        }
    }
    let shared = m.shared();
    let slots = m.slots().len();
    let big = clique(m.exams.len(), &shared);
    if big.len() > slots {
        reasons.push(ExamReason::Clique { exams: big.clone(), slots });
    }
    for (&(a, b), &k) in &shared {
        let (x, y) = (&m.exams[a], &m.exams[b]);
        if let (Some(d1), Some(p1), Some(d2), Some(p2)) = (x.day, x.period, y.day, y.period) {
            if d1 == d2 && p1 == p2 {
                reasons.push(ExamReason::Fixed { exams: (a, b), slot: Slot { day: d1, period: p1 }, students: k });
            }
        }
    }
    let none = !reasons.is_empty();
    // Heavy days that every timetable has.
    let mut by: BTreeMap<usize, usize> = BTreeMap::new();
    for st in &m.students {
        if st.exams.len() as u64 > easy_cap && st.exams.len() as u64 <= cap {
            *by.entry(st.exams.len()).or_insert(0) += 1;
        }
    }
    let mut cost = 0;
    for (&n, &k) in by.iter().rev() {
        let each = n as u64 - easy_cap;
        cost += each * k as u64;
        reasons.push(ExamReason::Heavy { exams: n, students: k, each });
    }
    ExamBound { none, cost, clique: big, reasons }
}

// ---- the encoding ---------------------------------------------------------------------

/// Weighted MaxSAT for `satkit`, with the map back to a timetable.
pub struct Encoding {
    /// The instance.
    pub wcnf: satkit::Wcnf,
    /// Variables, hard clauses, soft clauses.
    pub size: (u32, usize, usize),
    /// Per exam: (slot, variable) for each period it may use.
    x: Vec<Vec<(Slot, i32)>>,
    /// Per (exam, day) used by a counter: its variable.
    y: BTreeMap<(usize, usize), i32>,
    /// Counters, one per group of students and day.
    counters: Vec<Counter>,
}

/// A counter's inputs (exam, day) and registers `r[i][j]` (at least `j + 1` of the first
/// `i + 1` inputs).
type Counter = (Vec<(usize, usize)>, Vec<Vec<i32>>);

struct Builder {
    nv: i32,
    hard: Vec<Vec<i32>>,
    soft: Vec<(Vec<i32>, u64)>,
}

impl Builder {
    fn var(&mut self) -> i32 {
        self.nv += 1;
        self.nv
    }
}

/// Encode `m` (see the module docs).
pub fn encode(m: &ExamModel) -> Encoding {
    let mut b = Builder { nv: 0, hard: Vec::new(), soft: Vec::new() };
    let slots = m.slots();
    let mut x: Vec<Vec<(Slot, i32)>> = Vec::with_capacity(m.exams.len());
    for e in 0..m.exams.len() {
        let mine: Vec<(Slot, i32)> = slots.iter().filter(|&&s| m.allows(e, s)).map(|&s| (s, b.var())).collect();
        // Exactly one period.
        b.hard.push(mine.iter().map(|&(_, v)| v).collect());
        for (i, &(_, u)) in mine.iter().enumerate() {
            for &(_, v) in &mine[i + 1..] {
                b.hard.push(vec![-u, -v]);
            }
        }
        x.push(mine);
    }
    // No two exams of a student at once.
    for &(a, c) in m.shared().keys() {
        let (xa, xc) = (&x[a], &x[c]);
        let mut j = 0;
        for &(s, u) in xa {
            while j < xc.len() && xc[j].0 < s {
                j += 1;
            }
            if j < xc.len() && xc[j].0 == s {
                b.hard.push(vec![-u, -xc[j].1]);
            }
        }
    }
    // Exams per day: a counter per group of students with the same exams and per day.
    let mut y: BTreeMap<(usize, usize), i32> = BTreeMap::new();
    let mut counters = Vec::new();
    for (exams, who) in m.groups() {
        if exams.is_empty() {
            continue;
        }
        let weight = who.len() as u64;
        for (d, day) in m.days.iter().enumerate() {
            let inputs: Vec<usize> = exams.iter().copied().filter(|&e| x[e].iter().any(|(s, _)| s.day == d)).collect();
            let n = inputs.len() as u32;
            let top = n.min(day.periods); // a student has at most one exam a period
            let need_hard = top > m.max_per_day;
            let need_soft = top.min(m.max_per_day) > m.easy_per_day;
            if !need_hard && !need_soft {
                continue;
            }
            let k = if need_hard { m.max_per_day + 1 } else { top.min(m.max_per_day) } as usize;
            let ins: Vec<i32> = inputs
                .iter()
                .map(|&e| {
                    *y.entry((e, d)).or_insert_with(|| {
                        let v = b.var();
                        for &(s, xv) in &x[e] {
                            if s.day == d {
                                b.hard.push(vec![-xv, v]);
                            }
                        }
                        v
                    })
                })
                .collect();
            // r[i][j]: at least j + 1 of the first i + 1 inputs (only upward: enough true
            // inputs force the register, which is all a limit or a cost needs).
            let mut r: Vec<Vec<i32>> = Vec::with_capacity(ins.len());
            for (i, &inp) in ins.iter().enumerate() {
                let width = (i + 1).min(k);
                let row: Vec<i32> = (0..width).map(|_| b.var()).collect();
                b.hard.push(vec![-inp, row[0]]);
                if i > 0 {
                    let prev = &r[i - 1];
                    for j in 0..width {
                        if j < prev.len() {
                            b.hard.push(vec![-prev[j], row[j]]);
                        }
                        if j >= 1 && j - 1 < prev.len() {
                            b.hard.push(vec![-inp, -prev[j - 1], row[j]]);
                        }
                    }
                }
                r.push(row);
            }
            let last = &r[r.len() - 1];
            if need_hard {
                b.hard.push(vec![-last[m.max_per_day as usize]]);
            }
            for &v in &last[m.easy_per_day as usize..top.min(m.max_per_day) as usize] {
                b.soft.push((vec![-v], weight));
            }
            counters.push((inputs.iter().map(|&e| (e, d)).collect(), r));
        }
    }
    let mut w = satkit::Wcnf::new();
    w.hard.reserve_vars(b.nv as u32);
    for c in &b.hard {
        w.add_hard(&satkit::lits(c));
    }
    for (c, wt) in &b.soft {
        w.add_soft(&satkit::lits(c), *wt);
    }
    Encoding { wcnf: w, size: (b.nv as u32, b.hard.len(), b.soft.len()), x, y, counters }
}

impl Encoding {
    /// The timetable in solver bits (`bits[v - 1]` for variable `v`).
    pub fn decode(&self, bits: &[bool]) -> Timetable {
        let on = |v: i32| bits.get(v as usize - 1).copied().unwrap_or(false);
        Timetable { at: self.x.iter().map(|mine| mine.iter().find(|&&(_, v)| on(v)).map(|&(s, _)| s)).collect() }
    }

    /// Solver bits for `t` (a hint): every variable as the timetable makes it.
    pub fn bits(&self, t: &Timetable) -> Vec<bool> {
        let mut bits = vec![false; self.size.0 as usize];
        let mut set = |v: i32, on: bool| bits[v as usize - 1] = on;
        for (e, mine) in self.x.iter().enumerate() {
            for &(s, v) in mine {
                set(v, t.at.get(e).copied().flatten() == Some(s));
            }
        }
        let on_day = |e: usize, d: usize| t.at.get(e).copied().flatten().is_some_and(|s| s.day == d);
        for (&(e, d), &v) in &self.y {
            set(v, on_day(e, d));
        }
        for (inputs, r) in &self.counters {
            let mut count = 0;
            for (i, &(e, d)) in inputs.iter().enumerate() {
                if on_day(e, d) {
                    count += 1;
                }
                for (j, &v) in r[i].iter().enumerate() {
                    set(v, count > j);
                }
            }
        }
        bits
    }
}

// ---- local search ---------------------------------------------------------------------

/// e^-x for x ≥ 0 from + - × / alone, so a search gives the same answer natively and in
/// WebAssembly (the platforms' `exp` may differ in the last bit, which would change which
/// moves are taken).
fn exp_neg(x: f64) -> f64 {
    if x.is_nan() || x <= 0.0 {
        return 1.0;
    }
    if x > 40.0 {
        return 0.0;
    }
    const LN2: f64 = core::f64::consts::LN_2;
    let n = (x / LN2) as u32;
    let r = x - f64::from(n) * LN2;
    let (mut term, mut sum) = (1.0f64, 1.0f64);
    for k in 1..=18 {
        term *= -r / f64::from(k);
        sum += term;
    }
    for _ in 0..n {
        sum *= 0.5;
    }
    sum
}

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

/// Simulated annealing over timetables that keep every hard rule. A move takes an exam to
/// another period it may use together with its Kempe chain (the exams of the two periods
/// linked to it by shared students swap periods), so no student ever has two exams at once;
/// a move that puts more than `max_per_day` exams in someone's day is undone. The cost is
/// kept exactly as the checker counts it, by each student's exams per day.
struct Anneal<'a> {
    m: &'a ExamModel,
    slots: Vec<Slot>,
    /// Periods (slot indices) each exam may use.
    allowed: Vec<Vec<usize>>,
    takers: Vec<Vec<usize>>,
    /// Exams sharing a student, per exam.
    adj: Vec<Vec<usize>>,
    at: Vec<usize>,
    /// Exams per student per day.
    count: Vec<u8>,
    cost: u64,
    /// Student days over `max_per_day`.
    over: usize,
    chain: Vec<usize>,
    mark: Vec<u32>,
    stamp: u32,
    undo: Vec<(usize, usize)>,
}

impl<'a> Anneal<'a> {
    /// From `t`, which must place every exam and keep the hard rules.
    fn new(m: &'a ExamModel, t: &Timetable) -> Option<Anneal<'a>> {
        let slots = m.slots();
        let index = |s: Slot| slots.iter().position(|&x| x == s);
        let at: Vec<usize> = t.at.iter().map(|s| s.and_then(index)).collect::<Option<_>>()?;
        let allowed =
            (0..m.exams.len()).map(|e| (0..slots.len()).filter(|&i| m.allows(e, slots[i])).collect()).collect();
        let mut adj = vec![Vec::new(); m.exams.len()];
        for &(a, b) in m.shared().keys() {
            adj[a].push(b);
            adj[b].push(a);
        }
        let days = m.days.len();
        let mut count = vec![0u8; m.students.len() * days];
        for (s, st) in m.students.iter().enumerate() {
            for &e in &st.exams {
                let c = &mut count[s * days + slots[at[e]].day];
                *c = c.saturating_add(1);
            }
        }
        let pen = |c: u8| u64::from(c).saturating_sub(u64::from(m.easy_per_day));
        let cost = count.iter().map(|&c| pen(c)).sum();
        let over = count.iter().filter(|&&c| u32::from(c) > m.max_per_day).count();
        if over > 0 {
            return None;
        }
        let n = m.exams.len();
        Some(Anneal {
            m,
            slots,
            allowed,
            takers: m.takers(),
            adj,
            at,
            count,
            cost,
            over,
            chain: Vec::new(),
            mark: vec![0; n],
            stamp: 0,
            undo: Vec::new(),
        })
    }

    /// Move exam `a` to slot `to`, keeping the counts, the cost and `over` exact.
    fn place(&mut self, a: usize, to: usize) {
        let from = self.at[a];
        self.at[a] = to;
        let (d1, d2) = (self.slots[from].day, self.slots[to].day);
        if d1 == d2 {
            return;
        }
        let days = self.m.days.len();
        let (easy, max) = (self.m.easy_per_day, self.m.max_per_day);
        let mut cost = self.cost as i64;
        for &s in &self.takers[a] {
            let (i, j) = (s * days + d1, s * days + d2);
            let (c1, c2) = (u32::from(self.count[i]), u32::from(self.count[j]));
            if c1 > easy {
                cost -= 1;
            }
            if c1 == max + 1 {
                self.over -= 1;
            }
            if c2 >= easy {
                cost += 1;
            }
            if c2 == max {
                self.over += 1;
            }
            self.count[i] -= 1;
            self.count[j] += 1;
        }
        self.cost = cost as u64;
    }

    /// Try exam `e` in slot `s2` with its Kempe chain; keep it by the annealing rule at
    /// temperature `temp`.
    fn step(&mut self, e: usize, s2: usize, temp: f64, rng: &mut Rng) {
        let s1 = self.at[e];
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.mark.iter_mut().for_each(|x| *x = 0);
            self.stamp = 1;
        }
        self.chain.clear();
        self.chain.push(e);
        self.mark[e] = self.stamp;
        let mut i = 0;
        while i < self.chain.len() {
            let a = self.chain[i];
            i += 1;
            let other = if self.at[a] == s1 { s2 } else { s1 };
            for &b in &self.adj[a] {
                if self.mark[b] != self.stamp && self.at[b] == other {
                    self.mark[b] = self.stamp;
                    self.chain.push(b);
                }
            }
        }
        let target = |at: usize| if at == s1 { s2 } else { s1 };
        if self.chain.iter().any(|&a| self.allowed[a].binary_search(&target(self.at[a])).is_err()) {
            return;
        }
        let before = self.cost;
        self.undo.clear();
        for k in 0..self.chain.len() {
            let a = self.chain[k];
            let from = self.at[a];
            self.undo.push((a, from));
            self.place(a, target(from));
        }
        let worse = self.cost.saturating_sub(before) as f64;
        if self.over > 0 || (self.cost > before && rng.unit() >= exp_neg(worse / temp)) {
            for k in (0..self.undo.len()).rev() {
                let (a, from) = self.undo[k];
                self.place(a, from);
            }
        }
    }

    fn timetable(&self, at: &[usize]) -> Timetable {
        Timetable { at: at.iter().map(|&i| Some(self.slots[i])).collect() }
    }

    /// Anneal for `iters` moves, or by the clock until `end_ms` when `iters` is `None`,
    /// from a temperature of 2 down to 0.05; stops early at `floor`. `better` gets the best
    /// timetable when it has improved, at most every 4,096 moves and at the end.
    fn run(
        &mut self,
        iters: Option<u64>,
        now: &mut dyn FnMut() -> f64,
        end_ms: f64,
        floor: u64,
        better: &mut dyn FnMut(Timetable),
    ) {
        let n = self.at.len();
        if n == 0 {
            return;
        }
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (n as u64) ^ ((self.m.students.len() as u64) << 20));
        let (t_start, mut frac) = (now(), 0.0f64);
        let span = (end_ms - t_start).max(1.0);
        let (mut best, mut best_at) = (self.cost, self.at.clone());
        let mut told = best;
        let mut it = 0u64;
        loop {
            if it % 256 == 0 {
                frac = match iters {
                    Some(total) => it as f64 / total.max(1) as f64,
                    None => (now() - t_start) / span,
                };
                if frac >= 1.0 || best <= floor {
                    break;
                }
                if it % 4096 == 0 && best < told {
                    better(self.timetable(&best_at));
                    told = best;
                }
            }
            it += 1;
            let e = rng.below(n);
            let opts = &self.allowed[e];
            if opts.len() < 2 {
                continue;
            }
            let s2 = opts[rng.below(opts.len())];
            if s2 == self.at[e] {
                continue;
            }
            self.step(e, s2, 2.0 * (1.0 - frac) + 0.05, &mut rng);
            if self.cost < best {
                best = self.cost;
                best_at.clone_from(&self.at);
            }
        }
        if best < told {
            better(self.timetable(&best_at));
        }
    }
}

// ---- solving --------------------------------------------------------------------------

/// How long to search, and where to start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExamOptions {
    /// Seconds by the clock given to [`solve`].
    pub seconds: f64,
    /// A deterministic budget instead (solver polls), for tests and the CLI.
    pub polls: Option<u64>,
    /// A timetable to start from: when it keeps the hard rules, the answer is no worse.
    pub start: Option<Timetable>,
}

/// A solve's answer.
#[derive(Clone, Debug)]
pub struct ExamSolved {
    /// How it ended.
    pub status: Status,
    /// The timetable (absent for [`Status::NoPlan`] and [`Status::NotFound`]).
    pub timetable: Option<Timetable>,
    /// The checker's verdict on it.
    pub report: Option<ExamReport>,
    /// Its cost.
    pub cost: Option<u64>,
    /// Proven lower bound on the cost of any timetable.
    pub lower_bound: u64,
    /// Reasons before solving.
    pub bound: ExamBound,
    /// Variables, hard clauses, soft clauses.
    pub size: (u32, usize, usize),
    /// Milliseconds spent.
    pub elapsed_ms: f64,
    /// Better timetables found.
    pub improvements: usize,
    /// The start timetable's cost, when the search began from it.
    pub started: Option<u64>,
}

/// Moves of the annealing search per solver poll, for a budget in polls.
const MOVES_PER_POLL: u64 = 64;

/// Solve `m`: linear search for a first timetable (and the optimum when it is easy, 20% of
/// the time once it has one), simulated annealing from the best one (until 75%), then
/// core-guided search for a lower bound (and often the optimum). `progress` gets each
/// better timetable with its cost.
pub fn solve(
    m: &ExamModel,
    opts: &ExamOptions,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(u64, &Timetable),
) -> ExamSolved {
    let t0 = now();
    let b = bound(m);
    let mut out = ExamSolved {
        status: Status::NoPlan,
        timetable: None,
        report: None,
        cost: None,
        lower_bound: b.cost,
        bound: b,
        size: (0, 0, 0),
        elapsed_ms: 0.0,
        improvements: 0,
        started: None,
    };
    if out.bound.none {
        out.elapsed_ms = now() - t0;
        return out;
    }
    let enc = encode(m);
    out.size = enc.size;
    let mut best: Option<(u64, Timetable, ExamReport)> = None;
    let mut improvements = 0usize;
    let mut offer =
        |t: Timetable, best: &mut Option<(u64, Timetable, ExamReport)>, progress: &mut dyn FnMut(u64, &Timetable)| {
            let r = check(m, &t);
            if !r.feasible() || best.as_ref().is_some_and(|(c, _, _)| r.cost >= *c) {
                return false;
            }
            progress(r.cost, &t);
            *best = Some((r.cost, t, r));
            improvements += 1;
            true
        };
    let mut hint = Vec::new();
    if let Some(t) = &opts.start {
        if t.at.len() == m.exams.len() && check(m, t).feasible() {
            hint = enc.bits(t);
            if offer(t.clone(), &mut best, progress) {
                out.started = best.as_ref().map(|(c, _, _)| *c);
            }
        }
    }
    let limit = opts.seconds.max(0.0) * 1000.0;
    let budget = opts.polls;
    let mut lb = out.bound.cost;
    let mut proven = false;
    let mut hard_unsat = false;
    // Phase 1: linear search, until it has a timetable and 20% of the time is gone (70% at
    // most).
    if best.as_ref().is_none_or(|(c, _, _)| *c > lb) {
        let found = core::cell::Cell::new(best.is_some());
        let mut polls = 0u64;
        let mut stop = || {
            polls += 1;
            match budget {
                Some(n) => (found.get() && polls >= n * 2 / 10) || polls >= n * 7 / 10,
                None => {
                    let t = now() - t0;
                    (found.get() && t >= 0.2 * limit) || t >= 0.7 * limit
                }
            }
        };
        let mut imp = |_: u64, bits: &[bool]| {
            offer(enc.decode(bits), &mut best, progress);
            found.set(true);
        };
        let o = Options { algorithm: Algorithm::Linear, hint: hint.clone(), ..Options::default() };
        let r = maxsat::solve(&enc.wcnf, &o, &mut Hooks { terminate: Some(&mut stop), improved: Some(&mut imp) });
        if matches!(r.outcome, Outcome::Optimum | Outcome::Feasible) {
            offer(enc.decode(&r.model), &mut best, progress);
        }
        lb = lb.max(r.lower_bound);
        match r.outcome {
            Outcome::Optimum => proven = true,
            Outcome::HardUnsat => hard_unsat = true,
            _ => {}
        }
    }
    // Phase 2: simulated annealing from the best timetable, until 75% of the time.
    if !proven && !hard_unsat {
        let start = best.as_ref().filter(|(c, _, _)| *c > lb).map(|(_, t, _)| t.clone());
        if let Some(mut search) = start.as_ref().and_then(|t| Anneal::new(m, t)) {
            let iters = budget.map(|n| n * 55 / 100 * MOVES_PER_POLL);
            let mut better = |t: Timetable| {
                offer(t, &mut best, progress);
            };
            search.run(iters, now, t0 + 0.75 * limit, lb, &mut better);
        }
    }
    // Phase 3: core-guided search for the rest of the time, from the best timetable.
    if !proven && !hard_unsat && best.as_ref().is_none_or(|(c, _, _)| *c > lb) {
        let mut polls = 0u64;
        let mut stop = || {
            polls += 1;
            match budget {
                Some(n) => polls >= n * 25 / 100,
                None => now() - t0 >= limit,
            }
        };
        let hint = best.as_ref().map(|(_, t, _)| enc.bits(t)).unwrap_or_default();
        let o = Options { algorithm: Algorithm::Oll, hint, ..Options::default() };
        let r = maxsat::solve(&enc.wcnf, &o, &mut Hooks { terminate: Some(&mut stop), improved: None });
        if matches!(r.outcome, Outcome::Optimum | Outcome::Feasible) {
            offer(enc.decode(&r.model), &mut best, progress);
        }
        lb = lb.max(r.lower_bound);
        match r.outcome {
            Outcome::Optimum => proven = true,
            Outcome::HardUnsat => hard_unsat = true,
            _ => {}
        }
    }
    out.improvements = improvements;
    out.elapsed_ms = now() - t0;
    match best {
        Some((c, t, r)) => {
            if proven {
                lb = lb.max(c);
            }
            out.lower_bound = lb.min(c);
            out.status = if c <= lb { Status::Optimal } else { Status::Best };
            out.cost = Some(c);
            out.timetable = Some(t);
            out.report = Some(r);
        }
        None => {
            out.lower_bound = lb;
            out.status = if hard_unsat { Status::NoPlan } else { Status::NotFound };
        }
    }
    out
}

// ---- dates ------------------------------------------------------------------------------

/// Days since 1970-01-01 of a Gregorian date.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12; // March is 0
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The Gregorian date of a day count since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `n` school days (Monday to Friday) from `first` (`2027-07-06`) as `YYYY-MM-DD`: the
/// dates of the exam days, by the rule the web page names the days by (a first day on a
/// weekend starts on the Monday).
pub fn weekdays_from(first: &str, n: usize) -> Result<Vec<String>, String> {
    let first = first.trim();
    let bad = || format!("첫 시험 날 '{first}'을(를) 읽지 못했어요: 2027-07-06처럼 적어 주세요");
    let p: Vec<&str> = first.split('-').collect();
    if p.len() != 3 || p[0].len() != 4 || p[1].len() != 2 || p[2].len() != 2 {
        return Err(bad());
    }
    let num = |s: &str| if s.bytes().all(|b| b.is_ascii_digit()) { s.parse::<u32>().ok() } else { None };
    let (Some(y), Some(m), Some(d)) = (num(p[0]), num(p[1]), num(p[2])) else { return Err(bad()) };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let month = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1900..=2200).contains(&y) || !(1..=12).contains(&m) || d == 0 || d > month[m as usize - 1] {
        return Err(bad());
    }
    let mut z = days_from_civil(i64::from(y), m, d);
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let weekday = (z + 4).rem_euclid(7); // 0 Sunday: 1970-01-01 was a Thursday
        if weekday != 0 && weekday != 6 {
            let (y, m, d) = civil_from_days(z);
            out.push(format!("{y:04}-{m:02}-{d:02}"));
        }
        z += 1;
    }
    Ok(out)
}

// ---- a first exam week from a project -------------------------------------------------

/// Settings for [`draft`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExamDraft {
    /// Day names; empty for "1일차", "2일차", ... (`day_count` of them).
    pub days: Vec<String>,
    /// Days when `days` is empty; 0 for enough days that nobody needs more than two exams a
    /// day (at least 2).
    pub day_count: usize,
    /// Periods each day (default 3).
    pub periods: Option<u32>,
    /// No student sits more than this in a day (default: the periods).
    pub max_per_day: Option<u32>,
    /// Exams beyond this in a day cost 1 each (default 2).
    pub easy_per_day: Option<u32>,
    /// Courses without a written exam.
    pub skip: Vec<String>,
    /// Exams every student sits (공통과목 such as 문학 or 영어Ⅰ, which the registration of
    /// electives does not list); a name that is also a course makes that exam everyone's.
    pub common: Vec<String>,
    /// Title (default: the project's, with "고사").
    pub title: Option<String>,
}

/// The exam week of a project: every course someone takes (in the plan's sections when a
/// plan is given, otherwise as chosen) gets an exam, unless skipped, and so does each of
/// `common`, which every student sits.
pub fn draft(p: &crate::project::Project, plan: Option<&blockmodel::Plan>, o: &ExamDraft) -> Result<ExamModel, String> {
    let m = &p.model;
    let mut takes: Vec<Vec<usize>> = match plan {
        Some(plan) => {
            let mut t = vec![Vec::new(); m.students.len()];
            for sec in &plan.sections {
                for &s in &sec.students {
                    if let Some(list) = t.get_mut(s) {
                        if !list.contains(&sec.course) {
                            list.push(sec.course);
                        }
                    }
                }
            }
            t
        }
        None => m.students.iter().map(|s| s.courses.clone()).collect(),
    };
    let skip: Vec<&str> = o.skip.iter().map(|s| s.trim()).collect();
    let mut used = vec![false; m.courses.len()];
    for list in &mut takes {
        list.retain(|&c| c < m.courses.len() && !skip.contains(&m.courses[c].id.as_str()));
        list.sort_unstable();
        for &c in list.iter() {
            used[c] = true;
        }
    }
    let mut index = vec![usize::MAX; m.courses.len()];
    let mut exams = Vec::new();
    for (c, course) in m.courses.iter().enumerate() {
        if used[c] {
            index[c] = exams.len();
            exams.push(Exam { id: course.id.clone(), day: None, period: None });
        }
    }
    let takers = m
        .students
        .iter()
        .enumerate()
        .map(|(s, st)| Taker {
            id: st.id.clone(),
            name: p.names.get(s).cloned().unwrap_or_default(),
            exams: takes[s].iter().map(|&c| index[c]).collect(),
        })
        .collect();
    let title = o.title.clone().unwrap_or_else(|| {
        if p.title.is_empty() { String::from("고사 시간표") } else { format!("{} 고사", p.title) }
    });
    build(title, exams, takers, o)
}

/// The week of these exams and takers with the days, periods and limits of `o`, and its
/// `common` exams added for every student (after the others; a name that is already an
/// exam makes that exam everyone's). Fixed days and periods are kept where the days have
/// them. `o.skip` and `o.title` are the caller's.
fn build(title: String, mut exams: Vec<Exam>, mut takers: Vec<Taker>, o: &ExamDraft) -> Result<ExamModel, String> {
    // Everyone's exams, after the others.
    let mut common: Vec<usize> = Vec::new();
    for name in o.common.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let e = match exams.iter().position(|x| x.id == name) {
            Some(e) => e,
            None => {
                exams.push(Exam { id: name.to_string(), day: None, period: None });
                exams.len() - 1
            }
        };
        if !common.contains(&e) {
            common.push(e);
        }
    }
    for t in &mut takers {
        for &e in &common {
            if !t.exams.contains(&e) {
                t.exams.push(e);
            }
        }
    }
    let periods = o.periods.unwrap_or(3).clamp(1, MAX_PERIODS);
    let max_per_day = o.max_per_day.unwrap_or(periods).clamp(1, MAX_PERIODS);
    let easy_per_day = o.easy_per_day.unwrap_or(2).min(max_per_day);
    let most = takers.iter().map(|t| t.exams.len()).max().unwrap_or(0);
    let names: Vec<String> = if o.days.is_empty() {
        let n = if o.day_count > 0 {
            o.day_count
        } else {
            // Enough days for two exams a day each, and a period for each exam of the
            // largest set that pairwise share students.
            let mut pairs: BTreeMap<(usize, usize), u32> = BTreeMap::new();
            for t in &takers {
                for (i, &a) in t.exams.iter().enumerate() {
                    for &b in &t.exams[i + 1..] {
                        *pairs.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                    }
                }
            }
            let need = clique(exams.len(), &pairs).len();
            most.div_ceil(easy_per_day.max(1) as usize)
                .max(most.div_ceil(max_per_day as usize))
                .max(need.div_ceil(periods as usize))
                .max(2)
        };
        (1..=n.min(MAX_DAYS)).map(|d| format!("{d}일차")).collect()
    } else {
        o.days.iter().map(|d| d.trim().to_string()).collect()
    };
    let days: Vec<Day> = names.into_iter().map(|name| Day { name, periods }).collect();
    for x in &mut exams {
        x.day = x.day.filter(|&d| d < days.len());
        x.period = x.period.filter(|&p| p <= periods);
    }
    let em = ExamModel { title, days, exams, students: takers, max_per_day, easy_per_day };
    // Through JSON once, so a week made here is exactly what the reader accepts.
    ExamModel::from_value(&em.to_value())
}

/// The exam week of a grade whose students all sit the same exams (1학년's 공통과목): the
/// students of a roster ([`crate::import::roster`]), each sitting every exam of `o.common`.
/// Without `common` the week has the students and no exams yet.
pub fn roster_week(students: &[(String, String)], o: &ExamDraft) -> Result<ExamModel, String> {
    let takers =
        students.iter().map(|(id, name)| Taker { id: id.clone(), name: name.clone(), exams: Vec::new() }).collect();
    let title = o.title.clone().unwrap_or_else(|| match students_grade(students.iter().map(|s| s.0.as_str())) {
        Some(g) => format!("{g}학년 고사"),
        None => String::from("고사 시간표"),
    });
    build(title, Vec::new(), takers, o)
}

/// A week made again with the days, periods, limits and exams of `o`: `o.skip` taken out,
/// `o.common` added for everyone, the days counted or named afresh (fixed days and periods
/// kept where the new days have them), its title unless `o.title`. A grade's week drafted
/// once, then shaped to the school's week each time the settings change.
pub fn reshape(m: &ExamModel, o: &ExamDraft) -> Result<ExamModel, String> {
    let skip: Vec<&str> = o.skip.iter().map(|s| s.trim()).collect();
    let mut index = vec![usize::MAX; m.exams.len()];
    let mut exams = Vec::new();
    for (e, x) in m.exams.iter().enumerate() {
        if !skip.contains(&x.id.as_str()) {
            index[e] = exams.len();
            exams.push(x.clone());
        }
    }
    let takers = m
        .students
        .iter()
        .map(|t| Taker {
            id: t.id.clone(),
            name: t.name.clone(),
            exams: t.exams.iter().map(|&e| index[e]).filter(|&e| e != usize::MAX).collect(),
        })
        .collect();
    build(o.title.clone().unwrap_or_else(|| m.title.clone()), exams, takers, o)
}

// ---- a school's grades as one exam week ----------------------------------------------------

/// The grade of a week's students: the first digit of their five-digit 학번s (20305: 2),
/// when they all share it.
pub fn grade_of(m: &ExamModel) -> Option<u32> {
    students_grade(m.students.iter().map(|s| s.id.as_str()))
}

fn students_grade<'a>(ids: impl Iterator<Item = &'a str>) -> Option<u32> {
    let mut g = None;
    for id in ids {
        let b = id.as_bytes();
        if b.len() == 5 && b.iter().all(u8::is_ascii_digit) && b[0] != b'0' {
            let x = u32::from(b[0] - b'0');
            match g {
                None => g = Some(x),
                Some(y) if y != x => return None,
                _ => {}
            }
        }
    }
    g
}

/// Several exam weeks as one ([`merge`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merged {
    /// The week of them all.
    pub model: ExamModel,
    /// Exams named after their grade: `(week, name there, name now)`.
    pub renamed: Vec<(usize, String, String)>,
    /// What else was decided, for people.
    pub notes: Vec<String>,
}

/// Whose paper an exam is, when weeks are merged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Paper {
    /// One for every week (`shared`).
    Shared,
    /// One for a grade.
    Grade(u32),
    /// One for a week whose grade is not known.
    Week(usize),
}

/// The title of a week merged from `weeks` ([`merge`]): theirs when they share one, else
/// after their grades from the 학번s (`1·2·3학년 고사`: a school's week is no one grade's),
/// or `전교 고사` when a week's grade does not show (no five-digit 학번s, or two grades in
/// one week).
pub fn school_title(weeks: &[ExamModel]) -> String {
    if let Some(w) = weeks.first().filter(|f| weeks.iter().all(|w| w.title == f.title)) {
        return w.title.clone();
    }
    let mut grades = Vec::new();
    for w in weeks {
        match students_grade(w.students.iter().map(|s| s.id.as_str())) {
            Some(g) if !grades.contains(&g) => grades.push(g),
            Some(_) => {}
            None => return String::from("전교 고사"),
        }
    }
    grades.sort_unstable();
    format!("{}학년 고사", grades.iter().map(u32::to_string).collect::<Vec<_>>().join("·"))
}

/// One exam week of `weeks`, each a grade's (or any part of a school) drafted on its own:
/// they sit their exams in the same days and periods and share the rooms and the proctors.
/// Every student sits the exams they sit in any of the weeks (a 학번 in two weeks sits both
/// lists; under two names it is refused). An exam is a paper: the exams of one name in two
/// weeks are one exam when the weeks' students are of one grade (two files of a grade) or
/// the name is in `shared` (a course taught to two grades together), else one for each
/// grade, named after it, `확률과 통계(2학년)` (`(3번째)` for a week whose 학번s do not tell
/// its grade). The days are the longest week's, the others' must begin them (the same
/// names and periods, as weeks drafted with fewer days do); the daily limits are the first
/// week's, the title [`school_title`]'s. A fixed day or period stays, and one paper fixed
/// in two weeks must agree.
pub fn merge(weeks: &[ExamModel], shared: &[String]) -> Result<Merged, String> {
    let Some(first) = weeks.first() else {
        return Err(String::from("합칠 고사 주간이 없어요"));
    };
    let longest = (0..weeks.len()).max_by_key(|&k| (weeks[k].days.len(), core::cmp::Reverse(k))).unwrap_or(0);
    let days = weeks[longest].days.clone();
    for (k, w) in weeks.iter().enumerate() {
        if let Some(d) = w.days.iter().zip(&days).position(|(a, b)| a != b) {
            return Err(format!(
                "{}번째 고사 주간의 시험 날이 다른 주간과 달라요: {}({}교시까지)와 {}({}교시까지). 같은 날과 교시로 다시 만들어 주세요",
                k + 1,
                w.days[d].name,
                w.days[d].periods,
                days[d].name,
                days[d].periods
            ));
        }
    }
    let mut notes = Vec::new();
    if let Some(k) = (1..weeks.len())
        .find(|&k| (weeks[k].max_per_day, weeks[k].easy_per_day) != (first.max_per_day, first.easy_per_day))
    {
        notes.push(format!(
            "하루 최대 {}과목, 편한 수 {}과목은 첫 고사 주간 것이에요({}번째 주간은 {}과목, {}과목이었어요)",
            first.max_per_day,
            first.easy_per_day,
            k + 1,
            weeks[k].max_per_day,
            weeks[k].easy_per_day
        ));
    }
    let grades: Vec<Option<u32>> = weeks.iter().map(grade_of).collect();
    let shared: Vec<&str> = shared.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    // the papers, in the order the weeks list them
    let mut papers: Vec<(String, Paper)> = Vec::new();
    let mut paper_at: BTreeMap<(String, Paper), usize> = BTreeMap::new();
    let mut index: Vec<Vec<usize>> = Vec::with_capacity(weeks.len());
    for (k, w) in weeks.iter().enumerate() {
        let mut map = Vec::with_capacity(w.exams.len());
        for x in &w.exams {
            let whose = if shared.contains(&x.id.as_str()) {
                Paper::Shared
            } else {
                grades[k].map_or(Paper::Week(k), Paper::Grade)
            };
            let key = (x.id.clone(), whose);
            let e = *paper_at.entry(key.clone()).or_insert_with(|| {
                papers.push(key);
                papers.len() - 1
            });
            map.push(e);
        }
        index.push(map);
    }
    // names: a name two papers share gets each one's grade
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for (name, _) in &papers {
        *count.entry(name.as_str()).or_insert(0) += 1;
    }
    let names: Vec<String> = papers
        .iter()
        .map(|(name, whose)| match (count[name.as_str()] > 1, whose) {
            (true, Paper::Grade(g)) => format!("{name}({g}학년)"),
            (true, Paper::Week(k)) => format!("{name}({}번째)", k + 1),
            _ => name.clone(),
        })
        .collect();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for (e, n) in names.iter().enumerate() {
        if let Some(&o) = seen.get(n.as_str()) {
            return Err(format!(
                "과목 '{}'와(과) '{}'을(를) 학년으로 나누니 이름 '{n}'이(가) 겹쳐요",
                papers[o].0, papers[e].0
            ));
        }
        seen.insert(n, e);
    }
    let mut renamed = Vec::new();
    for (k, w) in weeks.iter().enumerate() {
        for (i, x) in w.exams.iter().enumerate() {
            let now = &names[index[k][i]];
            if *now != x.id {
                renamed.push((k, x.id.clone(), now.clone()));
            }
        }
    }
    // fixed days and periods
    let mut exams: Vec<Exam> = names.iter().map(|n| Exam { id: n.clone(), day: None, period: None }).collect();
    for (k, w) in weeks.iter().enumerate() {
        for (i, x) in w.exams.iter().enumerate() {
            let y = &mut exams[index[k][i]];
            match (y.day, x.day) {
                (Some(a), Some(b)) if a != b => {
                    return Err(format!(
                        "'{}'을(를) 두 고사 주간에서 다른 날({}, {})에 고정했어요",
                        y.id, days[a].name, days[b].name
                    ));
                }
                (None, Some(b)) => y.day = Some(b),
                _ => {}
            }
            match (y.period, x.period) {
                (Some(a), Some(b)) if a != b => {
                    return Err(format!("'{}'을(를) 두 고사 주간에서 다른 교시({a}교시, {b}교시)에 고정했어요", y.id));
                }
                (None, Some(b)) => y.period = Some(b),
                _ => {}
            }
        }
    }
    // students
    let mut students: Vec<Taker> = Vec::new();
    let mut student_at: BTreeMap<String, usize> = BTreeMap::new();
    let mut twice = 0usize;
    for (k, w) in weeks.iter().enumerate() {
        for st in &w.students {
            let mine: Vec<usize> = st.exams.iter().map(|&e| index[k][e]).collect();
            match student_at.get(&st.id) {
                Some(&s) => {
                    let t = &mut students[s];
                    if !st.name.is_empty() && !t.name.is_empty() && st.name != t.name {
                        return Err(format!(
                            "학번 {}이(가) '{}'와(과) '{}' 두 이름으로 나와요",
                            st.id, t.name, st.name
                        ));
                    }
                    if t.name.is_empty() {
                        t.name = st.name.clone();
                    }
                    for e in mine {
                        if !t.exams.contains(&e) {
                            t.exams.push(e);
                        }
                    }
                    twice += 1;
                }
                None => {
                    student_at.insert(st.id.clone(), students.len());
                    students.push(Taker { id: st.id.clone(), name: st.name.clone(), exams: mine });
                }
            }
        }
    }
    if twice > 0 {
        notes.push(format!("두 고사 주간에 모두 있는 학생 {twice}명은 두 주간의 시험을 모두 봐요"));
    }
    let em = ExamModel {
        title: school_title(weeks),
        days,
        exams,
        students,
        max_per_day: first.max_per_day,
        easy_per_day: first.easy_per_day,
    };
    // Through JSON once, so the week is exactly what the reader accepts (and its limits).
    let model = ExamModel::from_value(&em.to_value())?;
    Ok(Merged { model, renamed, notes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn school_days_from_a_date() {
        assert_eq!(weekdays_from("2027-07-06", 4).unwrap(), ["2027-07-06", "2027-07-07", "2027-07-08", "2027-07-09"]);
        // over a weekend, a month and a year
        assert_eq!(weekdays_from("2027-12-30", 3).unwrap(), ["2027-12-30", "2027-12-31", "2028-01-03"]);
        // a Saturday starts on the Monday; 2028 is a leap year
        assert_eq!(weekdays_from("2028-02-26", 3).unwrap(), ["2028-02-28", "2028-02-29", "2028-03-01"]);
        for bad in ["2027-02-29", "2027-13-01", "2027-7-6", "7/6", "", "2027-07-0x", "2027-07-06-1"] {
            assert!(weekdays_from(bad, 2).is_err(), "{bad}");
        }
        // every day of four centuries comes back from its count
        let mut z = days_from_civil(1900, 1, 1);
        assert_eq!((z + 4).rem_euclid(7), 1, "1900-01-01 was a Monday");
        while z <= days_from_civil(2300, 12, 31) {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
            z += 1;
        }
    }

    #[test]
    fn exp_neg_is_exp() {
        for i in 0..5000 {
            let x = f64::from(i) * 0.009;
            let (a, b) = (exp_neg(x), (-x).exp());
            assert!((a - b).abs() <= 1e-15 + 1e-12 * b, "{x}: {a} against {b}");
        }
        assert_eq!(exp_neg(0.0), 1.0);
        assert_eq!(exp_neg(41.0), 0.0);
    }

    /// Random moves at a high temperature, from a timetable the solver found: after each
    /// one the search's own cost is the checker's and every hard rule still holds.
    #[test]
    fn annealing_keeps_its_count_exact() {
        let mut tried = 0;
        for seed in 1..40u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            let exams: Vec<Exam> = (0..10).map(|e| Exam { id: format!("과목{e}"), day: None, period: None }).collect();
            let students = (0..30)
                .map(|s| {
                    let mut mine: Vec<usize> = Vec::new();
                    while mine.len() < 4 {
                        let e = rng.below(10);
                        if !mine.contains(&e) {
                            mine.push(e);
                        }
                    }
                    Taker { id: format!("{}", 20101 + s), name: String::new(), exams: mine }
                })
                .collect();
            let days = (1..=4).map(|d| Day { name: format!("{d}일"), periods: 3 }).collect();
            let m = ExamModel { title: String::new(), days, exams, students, max_per_day: 2, easy_per_day: 1 };
            let mut clock = 0.0;
            let mut now = || {
                clock += 1.0;
                clock
            };
            let o = ExamOptions { seconds: 1e9, polls: Some(300), start: None };
            let Some(t) = solve(&m, &o, &mut now, &mut |_, _| {}).timetable else { continue };
            let mut search = Anneal::new(&m, &t).expect("a feasible start");
            for _ in 0..3000 {
                let e = rng.below(m.exams.len());
                let s2 = rng.below(search.slots.len());
                if s2 != search.at[e] {
                    search.step(e, s2, 3.0, &mut rng);
                }
                let r = check(&m, &search.timetable(&search.at));
                assert!(r.feasible(), "{:?}", r.messages(&m));
                assert_eq!(search.cost, r.cost);
                assert_eq!(search.over, 0);
            }
            tried += 1;
        }
        assert!(tried >= 10, "only {tried} weeks had a timetable");
    }
}
