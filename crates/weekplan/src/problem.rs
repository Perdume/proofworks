//! The week to plan: the grid, classes, teachers, special rooms, hours already taken
//! (창체, meetings) and the lessons, each with the parts taught at the same time. Read from
//! and written to JSON, checked for consistency on the way in.

use blockmodel::json::{self, Value};

use crate::grid::{Day, Grid};

/// A special room (or a set of equal ones) that lessons share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    /// Name ("체육관", "컴퓨터실").
    pub name: String,
    /// How many there are.
    pub count: usize,
}

/// A teacher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Teacher {
    /// Name.
    pub name: String,
    /// Subject group (교과: "수학", "물리"); teachers of one group can stand in for each other.
    pub dept: String,
    /// Courses this teacher can also teach, beyond what the plan already gives them.
    pub courses: Vec<String>,
    /// Courses this teacher must not be given by a repair.
    pub not: Vec<String>,
    /// Slots the teacher cannot teach in (part-time days, childcare hours).
    pub off: Vec<usize>,
    /// Most hours a week a repair may leave them with; `None` = as many as the busiest
    /// teacher of the group has now.
    pub max_week: Option<usize>,
    /// Most lessons a day; `None` = the school's limit.
    pub max_day: Option<usize>,
    /// Most lessons in a row; `None` = the school's limit.
    pub max_run: Option<usize>,
}

/// Hours already taken: 창체, a chapel, a department's meeting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fixed {
    /// Name shown in the timetable.
    pub name: String,
    /// Classes that have it.
    pub classes: Vec<usize>,
    /// Teachers who are taken up by it.
    pub teachers: Vec<usize>,
    /// When.
    pub slots: Vec<usize>,
}

/// One teacher's share of a lesson: the whole lesson for a common course, one section
/// (분반) of an elective block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Course.
    pub course: String,
    /// Section or place ("1반", "생물실"), as the school writes it; may be empty.
    pub section: String,
    /// Who teaches it; `None` = nobody in particular.
    pub teacher: Option<usize>,
    /// Special room it needs.
    pub room: Option<usize>,
    /// A repair must not change the teacher.
    pub keep: bool,
}

/// Something that takes place `hours` times a week for all of `classes` at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lesson {
    /// Name ("공통국어", "2학년 A").
    pub name: String,
    /// An elective block (선택과목 블록).
    pub block: bool,
    /// The classes whose students are in it.
    pub classes: Vec<usize>,
    /// Periods a week.
    pub hours: usize,
    /// How many times two of its periods are taught back to back (연강).
    pub doubles: usize,
    /// Slots it must take.
    pub pins: Vec<usize>,
    /// Slots it must not take.
    pub off: Vec<usize>,
    /// Taught at the same time.
    pub parts: Vec<Part>,
}

/// The whole problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Title for files and sheets.
    pub title: String,
    /// Days and periods.
    pub grid: Grid,
    /// Most lessons a day for a teacher.
    pub max_day: usize,
    /// Most lessons in a row for a teacher (a lunch break ends a row).
    pub max_run: usize,
    /// Class names.
    pub classes: Vec<String>,
    /// Teachers.
    pub teachers: Vec<Teacher>,
    /// Special rooms.
    pub rooms: Vec<Room>,
    /// Hours already taken.
    pub fixed: Vec<Fixed>,
    /// Lessons to place.
    pub lessons: Vec<Lesson>,
}

/// Default for [`Problem::max_day`].
pub const MAX_DAY: usize = 5;
/// Default for [`Problem::max_run`].
pub const MAX_RUN: usize = 4;

const MAX_CLASSES: usize = 200;
const MAX_TEACHERS: usize = 1000;
const MAX_LESSONS: usize = 5000;
const MAX_PARTS: usize = 100;

impl Problem {
    /// Slots closed for a class by the hours already taken.
    pub fn class_off(&self, class: usize) -> Vec<bool> {
        let mut off = vec![false; self.grid.len()];
        for f in self.fixed.iter().filter(|f| f.classes.contains(&class)) {
            f.slots.iter().for_each(|&s| off[s] = true);
        }
        off
    }

    /// Slots a teacher cannot teach in: their own and the hours already taken.
    pub fn teacher_off(&self, t: usize) -> Vec<bool> {
        let mut off = vec![false; self.grid.len()];
        self.teachers[t].off.iter().for_each(|&s| off[s] = true);
        for f in self.fixed.iter().filter(|f| f.teachers.contains(&t)) {
            f.slots.iter().for_each(|&s| off[s] = true);
        }
        off
    }

    /// Slots lesson `l` may take as far as its classes and its own limits go (its teachers
    /// not counted).
    pub fn lesson_slots(&self, l: usize) -> Vec<bool> {
        let x = &self.lessons[l];
        let mut ok = vec![true; self.grid.len()];
        for &c in &x.classes {
            for (o, off) in ok.iter_mut().zip(self.class_off(c)) {
                *o &= !off;
            }
        }
        x.off.iter().for_each(|&s| ok[s] = false);
        ok
    }

    /// Most periods of lesson `l` on one day: one, or two when it has double periods or more
    /// hours than there are days.
    pub fn per_day(&self, l: usize) -> usize {
        let x = &self.lessons[l];
        let days = self.grid.days.iter().filter(|d| d.periods > 0).count().max(1);
        if x.doubles > 0 { 2 } else { x.hours.div_ceil(days).max(1) }
    }

    /// Different days lesson `l` needs.
    pub fn days_needed(&self, l: usize) -> usize {
        let x = &self.lessons[l];
        if x.doubles > 0 { x.hours - x.doubles } else { x.hours.div_ceil(self.per_day(l)) }
    }

    /// Hours a week teacher `t` has.
    pub fn load(&self, t: usize) -> usize {
        self.lessons.iter().map(|l| l.hours * l.parts.iter().filter(|p| p.teacher == Some(t)).count()).sum()
    }

    /// Most lessons a day for teacher `t`.
    pub fn day_limit(&self, t: usize) -> usize {
        self.teachers[t].max_day.unwrap_or(self.max_day)
    }

    /// Most lessons in a row for teacher `t`.
    pub fn run_limit(&self, t: usize) -> usize {
        self.teachers[t].max_run.unwrap_or(self.max_run)
    }

    /// Most hours a week a repair may leave each teacher with: their own `max_week`, or as
    /// many as the busiest teacher of their group has now (never less than they have).
    pub fn week_limits(&self) -> Vec<usize> {
        let load: Vec<usize> = (0..self.teachers.len()).map(|t| self.load(t)).collect();
        self.teachers
            .iter()
            .enumerate()
            .map(|(t, x)| match x.max_week {
                Some(m) => m.max(load[t]),
                None if x.dept.is_empty() => load[t],
                None => (0..self.teachers.len())
                    .filter(|&u| self.teachers[u].dept == x.dept)
                    .map(|u| load[u])
                    .max()
                    .unwrap_or(load[t]),
            })
            .collect()
    }

    /// Who could teach each course: those who teach it now, those who list it, and everyone
    /// in the subject group of someone who teaches it now; minus those it is ruled out for.
    pub fn able(&self) -> Vec<(String, Vec<usize>)> {
        let mut out: Vec<(String, Vec<usize>)> = Vec::new();
        for l in &self.lessons {
            for p in &l.parts {
                let k = match out.iter().position(|(c, _)| *c == p.course) {
                    Some(k) => k,
                    None => {
                        out.push((p.course.clone(), Vec::new()));
                        out.len() - 1
                    }
                };
                if let Some(t) = p.teacher {
                    if !out[k].1.contains(&t) {
                        out[k].1.push(t);
                    }
                }
            }
        }
        for (course, who) in &mut out {
            let depts: Vec<&str> =
                who.iter().map(|&t| self.teachers[t].dept.as_str()).filter(|d| !d.is_empty()).collect();
            let more: Vec<usize> = (0..self.teachers.len())
                .filter(|t| {
                    let x = &self.teachers[*t];
                    x.courses.contains(course) || depts.contains(&x.dept.as_str())
                })
                .collect();
            who.extend(more);
            who.sort_unstable();
            who.dedup();
            who.retain(|&t| !self.teachers[t].not.contains(course));
        }
        out
    }

    /// Teachers who may take part `k` of lesson `l`, by [`Problem::able`]; always its own
    /// teacher, and nobody else when the part keeps its teacher or has none.
    pub fn candidates(&self, l: usize, k: usize, able: &[(String, Vec<usize>)]) -> Vec<usize> {
        let p = &self.lessons[l].parts[k];
        let Some(t) = p.teacher else { return Vec::new() };
        if p.keep {
            return vec![t];
        }
        let mut c: Vec<usize> = able.iter().find(|(x, _)| *x == p.course).map(|(_, w)| w.clone()).unwrap_or_default();
        if !c.contains(&t) {
            c.push(t);
            c.sort_unstable();
        }
        c
    }

    /// A part in words: "2학년 A 블록 물리학 2반", "1-3 공통국어".
    pub fn part_label(&self, l: usize, k: usize) -> String {
        let x = &self.lessons[l];
        let p = &x.parts[k];
        let mut s = self.lesson_label(l);
        if x.block || p.course != x.name {
            s.push(' ');
            s.push_str(&p.course);
        }
        if !p.section.is_empty() {
            s.push(' ');
            s.push_str(&p.section);
        }
        s
    }

    /// A lesson in words: "2학년 A 블록", "1-3 공통국어".
    pub fn lesson_label(&self, l: usize) -> String {
        let x = &self.lessons[l];
        if x.block {
            return if x.name.ends_with("블록") { x.name.clone() } else { format!("{} 블록", x.name) };
        }
        let c: Vec<&str> = x.classes.iter().map(|&c| self.classes[c].as_str()).collect();
        if c.is_empty() { x.name.clone() } else { format!("{} {}", c.join("·"), x.name) }
    }

    /// Read a problem from JSON text.
    pub fn parse(text: &str) -> Result<Problem, String> {
        let v = json::parse(text)
            .map_err(|e| format!("시간표 파일이 JSON이 아니에요 ({}번째 바이트: {})", e.pos, e.msg))?;
        Problem::from_value(&v)
    }

    /// Read a problem from a JSON value.
    pub fn from_value(v: &Value) -> Result<Problem, String> {
        let Value::Obj(_) = v else { return Err("시간표 파일은 JSON 객체여야 해요".into()) };
        let mut days = Vec::new();
        for (i, d) in list(v, "days")?.iter().enumerate() {
            let at = format!("days[{i}]");
            days.push(Day { name: text(d, "name", &at)?, periods: need(d, "periods", &at)? });
        }
        if days.is_empty() || days.len() > 7 {
            return Err("days: 요일은 1~7개여야 해요".into());
        }
        for (i, d) in days.iter().enumerate() {
            if d.name.is_empty() || d.name.chars().any(|c| c.is_ascii_digit() || c.is_whitespace()) {
                return Err(format!("days[{i}].name: 요일 이름은 숫자나 빈칸 없이 적어 주세요"));
            }
            if days[..i].iter().any(|x| x.name == d.name) {
                return Err(format!("days[{i}].name: '{}'이(가) 두 번 나와요", d.name));
            }
            if d.periods > 15 {
                return Err(format!("days[{i}].periods: 하루는 15교시까지예요"));
            }
        }
        let lunch = count(v, "lunch", "lunch")?.unwrap_or(4);
        let grid = Grid::new(days, lunch);
        if grid.is_empty() {
            return Err("days: 교시가 하나도 없어요".into());
        }

        let mut classes: Vec<String> = Vec::new();
        for (i, c) in list(v, "classes")?.iter().enumerate() {
            let Value::Str(c) = c else { return Err(format!("classes[{i}]: 반 이름(글자)이어야 해요")) };
            if c.trim().is_empty() || classes.contains(c) {
                return Err(format!("classes[{i}]: 반 이름이 비었거나 두 번 나와요 ('{c}')"));
            }
            classes.push(c.clone());
        }
        if classes.is_empty() || classes.len() > MAX_CLASSES {
            return Err(format!("classes: 반은 1~{MAX_CLASSES}개여야 해요"));
        }

        let mut rooms: Vec<Room> = Vec::new();
        for (i, r) in optional(v, "rooms")?.iter().enumerate() {
            let at = format!("rooms[{i}]");
            let name = text(r, "name", &at)?;
            if name.is_empty() || rooms.iter().any(|x| x.name == name) {
                return Err(format!("{at}.name: 특별실 이름이 비었거나 두 번 나와요 ('{name}')"));
            }
            rooms.push(Room { name, count: count(r, "count", &format!("{at}.count"))?.unwrap_or(1) });
        }

        let mut teachers: Vec<Teacher> = Vec::new();
        for (i, t) in optional(v, "teachers")?.iter().enumerate() {
            let at = format!("teachers[{i}]");
            let name = text(t, "name", &at)?;
            if name.is_empty() || teachers.iter().any(|x| x.name == name) {
                return Err(format!(
                    "{at}.name: 선생님 이름이 비었거나 두 번 나와요 ('{name}'). 이름이 같은 분은 김지은A, 김지은B처럼 구별해 주세요"
                ));
            }
            teachers.push(Teacher {
                name,
                dept: text_or(t, "dept", &at)?,
                courses: texts(t, "courses", &at)?,
                not: texts(t, "not", &at)?,
                off: slots(t, "off", &at, &grid)?,
                max_week: count(t, "maxWeek", &format!("{at}.maxWeek"))?,
                max_day: count(t, "maxDay", &format!("{at}.maxDay"))?,
                max_run: count(t, "maxRun", &format!("{at}.maxRun"))?,
            });
        }
        if teachers.len() > MAX_TEACHERS {
            return Err(format!("teachers: 선생님은 {MAX_TEACHERS}명까지예요"));
        }
        let class_list = |x: &Value, at: &str| -> Result<Vec<usize>, String> {
            let mut out = Vec::new();
            for (i, c) in optional(x, "classes")?.iter().enumerate() {
                let Value::Str(c) = c else {
                    return Err(format!("{at}.classes[{i}]: 반 이름(글자)이어야 해요"));
                };
                let k = classes
                    .iter()
                    .position(|x| x == c)
                    .ok_or_else(|| format!("{at}.classes[{i}]: '{c}' 반이 반 목록에 없어요"))?;
                if !out.contains(&k) {
                    out.push(k);
                }
            }
            out.sort_unstable();
            Ok(out)
        };
        let who = |name: &str, at: &str| -> Result<usize, String> {
            teachers.iter().position(|t| t.name == name).ok_or_else(|| format!("{at}: '{name}' 선생님이 명단에 없어요"))
        };

        let mut fixed = Vec::new();
        for (i, f) in optional(v, "fixed")?.iter().enumerate() {
            let at = format!("fixed[{i}]");
            let mut ts = Vec::new();
            for (k, n) in texts(f, "teachers", &at)?.iter().enumerate() {
                let t = who(n, &format!("{at}.teachers[{k}]"))?;
                if !ts.contains(&t) {
                    ts.push(t);
                }
            }
            ts.sort_unstable();
            fixed.push(Fixed {
                name: text(f, "name", &at)?,
                classes: class_list(f, &at)?,
                teachers: ts,
                slots: slots(f, "slots", &at, &grid)?,
            });
        }

        let mut lessons = Vec::new();
        let all = list(v, "lessons")?;
        if all.len() > MAX_LESSONS {
            return Err(format!("lessons: 수업은 {MAX_LESSONS}개까지예요"));
        }
        for (i, x) in all.iter().enumerate() {
            let at = format!("lessons[{i}]");
            let mut parts = Vec::new();
            let name = text(x, "name", &at)?;
            for (k, p) in optional(x, "parts")?.iter().enumerate() {
                let pa = format!("{at}.parts[{k}]");
                let teacher = match text_or(p, "teacher", &pa)? {
                    t if t.is_empty() => None,
                    t => Some(who(&t, &format!("{pa}.teacher"))?),
                };
                let room = match text_or(p, "room", &pa)? {
                    r if r.is_empty() => None,
                    r => Some(
                        rooms
                            .iter()
                            .position(|x| x.name == r)
                            .ok_or_else(|| format!("{pa}.room: '{r}'이(가) 특별실 목록에 없어요"))?,
                    ),
                };
                let course = text_or(p, "course", &pa)?;
                parts.push(Part {
                    course: if course.is_empty() { name.clone() } else { course },
                    section: text_or(p, "section", &pa)?,
                    teacher,
                    room,
                    keep: flag(p, "keep", &pa)?,
                });
            }
            if parts.len() > MAX_PARTS {
                return Err(format!("{at}.parts: 같은 시간 수업은 {MAX_PARTS}개까지예요"));
            }
            let hours = need(x, "hours", &at)?;
            let doubles = count(x, "doubles", &format!("{at}.doubles"))?.unwrap_or(0);
            if hours > grid.len() {
                return Err(format!("{at}.hours: '{name}' {hours}시간은 한 주 {}시간보다 많아요", grid.len()));
            }
            if doubles * 2 > hours {
                return Err(format!("{at}.doubles: '{name}'은(는) {hours}시간이라 연강을 {doubles}번 할 수 없어요"));
            }
            lessons.push(Lesson {
                name,
                block: flag(x, "block", &at)?,
                classes: class_list(x, &at)?,
                hours,
                doubles,
                pins: slots(x, "pins", &at, &grid)?,
                off: slots(x, "off", &at, &grid)?,
                parts,
            });
        }
        Ok(Problem {
            title: text_or(v, "title", "title")?,
            grid,
            max_day: count(v, "maxDay", "maxDay")?.unwrap_or(MAX_DAY),
            max_run: count(v, "maxRun", "maxRun")?.unwrap_or(MAX_RUN),
            classes,
            teachers,
            rooms,
            fixed,
            lessons,
        })
    }

    /// The problem as JSON; [`Problem::parse`] reads it back the same.
    pub fn to_value(&self) -> Value {
        let g = &self.grid;
        let strs = |v: &[String]| Value::Arr(v.iter().map(|x| json::s(x)).collect());
        let class_names = |v: &[usize]| Value::Arr(v.iter().map(|&c| json::s(&self.classes[c])).collect());
        let times = |v: &[usize]| Value::Arr(v.iter().map(|&s| json::s(&g.name(s))).collect());
        let mut f: Vec<(String, Value)> = Vec::new();
        let mut put = |k: &str, v: Value| f.push((k.into(), v));
        if !self.title.is_empty() {
            put("title", json::s(&self.title));
        }
        put(
            "days",
            Value::Arr(
                g.days
                    .iter()
                    .map(|d| json::obj([("name", json::s(&d.name)), ("periods", json::int(d.periods))]))
                    .collect(),
            ),
        );
        put("lunch", json::int(g.lunch));
        put("maxDay", json::int(self.max_day));
        put("maxRun", json::int(self.max_run));
        put("classes", strs(&self.classes));
        put(
            "rooms",
            Value::Arr(
                self.rooms
                    .iter()
                    .map(|r| json::obj([("name", json::s(&r.name)), ("count", json::int(r.count))]))
                    .collect(),
            ),
        );
        let teachers = self.teachers.iter().map(|t| {
            let mut o: Vec<(String, Value)> = vec![("name".into(), json::s(&t.name))];
            if !t.dept.is_empty() {
                o.push(("dept".into(), json::s(&t.dept)));
            }
            if !t.courses.is_empty() {
                o.push(("courses".into(), strs(&t.courses)));
            }
            if !t.not.is_empty() {
                o.push(("not".into(), strs(&t.not)));
            }
            if !t.off.is_empty() {
                o.push(("off".into(), times(&t.off)));
            }
            for (k, n) in [("maxWeek", t.max_week), ("maxDay", t.max_day), ("maxRun", t.max_run)] {
                if let Some(n) = n {
                    o.push((k.into(), json::int(n)));
                }
            }
            Value::Obj(o)
        });
        put("teachers", Value::Arr(teachers.collect()));
        let fixed = self.fixed.iter().map(|x| {
            let mut o: Vec<(String, Value)> = vec![("name".into(), json::s(&x.name))];
            if !x.classes.is_empty() {
                o.push(("classes".into(), class_names(&x.classes)));
            }
            if !x.teachers.is_empty() {
                let names = x.teachers.iter().map(|&t| json::s(&self.teachers[t].name)).collect();
                o.push(("teachers".into(), Value::Arr(names)));
            }
            o.push(("slots".into(), times(&x.slots)));
            Value::Obj(o)
        });
        put("fixed", Value::Arr(fixed.collect()));
        let lessons = self.lessons.iter().map(|x| {
            let mut o: Vec<(String, Value)> = vec![("name".into(), json::s(&x.name))];
            if x.block {
                o.push(("block".into(), Value::Bool(true)));
            }
            o.push(("classes".into(), class_names(&x.classes)));
            o.push(("hours".into(), json::int(x.hours)));
            if x.doubles > 0 {
                o.push(("doubles".into(), json::int(x.doubles)));
            }
            if !x.pins.is_empty() {
                o.push(("pins".into(), times(&x.pins)));
            }
            if !x.off.is_empty() {
                o.push(("off".into(), times(&x.off)));
            }
            let parts = x.parts.iter().map(|p| {
                let mut o: Vec<(String, Value)> = Vec::new();
                if p.course != x.name {
                    o.push(("course".into(), json::s(&p.course)));
                }
                if !p.section.is_empty() {
                    o.push(("section".into(), json::s(&p.section)));
                }
                if let Some(t) = p.teacher {
                    o.push(("teacher".into(), json::s(&self.teachers[t].name)));
                }
                if let Some(r) = p.room {
                    o.push(("room".into(), json::s(&self.rooms[r].name)));
                }
                if p.keep {
                    o.push(("keep".into(), Value::Bool(true)));
                }
                Value::Obj(o)
            });
            o.push(("parts".into(), Value::Arr(parts.collect())));
            Value::Obj(o)
        });
        put("lessons", Value::Arr(lessons.collect()));
        Value::Obj(f)
    }

    /// The problem as JSON text.
    pub fn to_json(&self) -> String {
        json::to_string(&self.to_value())
    }
}

fn optional<'a>(v: &'a Value, key: &str) -> Result<&'a [Value], String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Arr(a)) => Ok(a),
        Some(_) => Err(format!("{key}: 목록이어야 해요")),
    }
}

fn list<'a>(v: &'a Value, key: &str) -> Result<&'a [Value], String> {
    if v.get(key).is_none() {
        return Err(format!("{key}이(가) 없어요"));
    }
    optional(v, key)
}

fn text_or(v: &Value, key: &str, at: &str) -> Result<String, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::Str(s)) => Ok(s.trim().to_string()),
        Some(_) => Err(format!("{at}.{key}: 글자여야 해요")),
    }
}

fn text(v: &Value, key: &str, at: &str) -> Result<String, String> {
    match text_or(v, key, at)? {
        s if s.is_empty() => Err(format!("{at}.{key}이(가) 없어요")),
        s => Ok(s),
    }
}

fn texts(v: &Value, key: &str, at: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for (i, x) in optional(v, key).map_err(|e| format!("{at}.{e}"))?.iter().enumerate() {
        let Value::Str(s) = x else { return Err(format!("{at}.{key}[{i}]: 글자여야 해요")) };
        let s = s.trim().to_string();
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    }
    Ok(out)
}

fn count(v: &Value, key: &str, at: &str) -> Result<Option<usize>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Int(n)) if (0..=100_000).contains(n) => Ok(Some(*n as usize)),
        Some(_) => Err(format!("{at}: 0 이상의 수여야 해요")),
    }
}

fn need(v: &Value, key: &str, at: &str) -> Result<usize, String> {
    count(v, key, &format!("{at}.{key}"))?.ok_or_else(|| format!("{at}.{key}이(가) 없어요"))
}

fn flag(v: &Value, key: &str, at: &str) -> Result<bool, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{at}.{key}: true나 false여야 해요")),
    }
}

/// Times as a list of texts or one text, each as [`Grid::parse`] reads it.
fn slots(v: &Value, key: &str, at: &str, g: &Grid) -> Result<Vec<usize>, String> {
    let read = |s: &str, at: &str| g.parse(s).map_err(|e| format!("{at}: {e}"));
    let mut out = match v.get(key) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Str(s)) => read(s, &format!("{at}.{key}"))?,
        Some(Value::Arr(a)) => {
            let mut out = Vec::new();
            for (i, x) in a.iter().enumerate() {
                let Value::Str(s) = x else { return Err(format!("{at}.{key}[{i}]: 시간(글자)이어야 해요")) };
                out.extend(read(s, &format!("{at}.{key}[{i}]"))?);
            }
            out
        }
        Some(_) => return Err(format!("{at}.{key}: 시간 목록이어야 해요")),
    };
    out.sort_unstable();
    out.dedup();
    Ok(out)
}
