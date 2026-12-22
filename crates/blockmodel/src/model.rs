//! The planning problem: blocks, elective courses, teachers, students' choices and extra
//! rules, read from and written to JSON and checked for consistency on the way in.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::json::{self, Value};

/// A time block. The sections placed in one block meet at the same hours, so a student
/// takes at most one course per block and a teacher teaches at most one section per block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// Name as the school writes it ("A", "가", "3학점-1").
    pub id: String,
    /// Kind, for example the credit count ("3학점"): a course goes only into blocks of its
    /// own kind. Empty = the default kind.
    pub kind: String,
    /// Classrooms: the most sections that can meet in this block. `None` = no limit.
    pub rooms: Option<u32>,
}

/// An elective course and how it may be split into sections (분반).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Course {
    /// Name ("물리학", "경제").
    pub id: String,
    /// Kind; must match the kind of the blocks it goes into.
    pub kind: String,
    /// Blocks it may go into (indices, increasing): every block of its kind, or the subset
    /// the JSON lists.
    pub blocks: Vec<usize>,
    /// Smallest section (at least 1).
    pub min: u32,
    /// Largest section; `None` = no limit.
    pub max: Option<u32>,
    /// Fewest sections in all.
    pub min_sections: u32,
    /// Most sections in all. Default: as few as the students who chose it need
    /// (ceil(students / max)), or 1 without `max`; 0 for a course nobody chose.
    pub max_sections: u32,
    /// Most sections of this course in one block (at most `max_sections`). Default:
    /// `max_sections`.
    pub per_block: u32,
}

/// A teacher, the courses they can teach and the blocks they can teach in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Teacher {
    /// Name.
    pub id: String,
    /// Courses they can teach (indices, increasing).
    pub courses: Vec<usize>,
    /// Most sections in all; `None` = no limit.
    pub max: Option<u32>,
    /// Blocks they can teach in (indices, increasing, at least one). Every block unless the
    /// file names some: a part-time or visiting teacher (시간강사, 순회교사) who comes on
    /// some days only can take only the blocks that fall on those days.
    pub blocks: Vec<usize>,
}

/// A student and the courses they chose (수강신청 결과).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Student {
    /// Student number or name.
    pub id: String,
    /// Chosen courses (indices, in the order given, no repeats).
    pub courses: Vec<usize>,
}

/// An extra rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// No two of these courses in the same block (for example two courses that the same
    /// part-time teacher teaches).
    Apart(Vec<usize>),
    /// These courses share `rooms` special rooms (a lab, a computer room): in each block
    /// their sections together are at most `rooms`. `name` names the rooms (과학실).
    Rooms {
        /// What the rooms are called, for messages.
        name: String,
        /// The courses that need them (indices, increasing).
        courses: Vec<usize>,
        /// How many there are (at least 1).
        rooms: u32,
    },
}

/// The whole problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    /// Blocks.
    pub blocks: Vec<Block>,
    /// Courses.
    pub courses: Vec<Course>,
    /// Teachers. A course that no teacher lists needs no teacher.
    pub teachers: Vec<Teacher>,
    /// Students and their choices.
    pub students: Vec<Student>,
    /// Extra rules.
    pub rules: Vec<Rule>,
    /// May a choice be left out of the plan, at a cost of 1 each (the plan then lists the
    /// choices to talk over with the students)? `false` = every choice must fit, or there
    /// is no plan at all. Default `true`.
    pub allow_drop: bool,
}

/// Why a model was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError {
    /// Where in the JSON: `courses[3].max`, `students[0].courses[2]`, ...
    pub path: String,
    /// What is wrong, in Korean for the end user.
    pub msg: String,
}

impl core::fmt::Display for ModelError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.path.is_empty() { write!(f, "{}", self.msg) } else { write!(f, "{}: {}", self.path, self.msg) }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for ModelError {}

pub(crate) fn err(path: impl Into<String>, msg: impl Into<String>) -> ModelError {
    ModelError { path: path.into(), msg: msg.into() }
}

/// Largest model accepted (a browser tab must not be made to allocate without end).
pub const MAX_BLOCKS: usize = 256;
/// Largest number of courses.
pub const MAX_COURSES: usize = 4096;
/// Largest number of teachers.
pub const MAX_TEACHERS: usize = 4096;
/// Largest number of students.
pub const MAX_STUDENTS: usize = 50_000;
/// Most courses one student may choose.
pub const MAX_CHOICES: usize = 64;
/// Largest section size or count accepted.
pub const MAX_NUMBER: u32 = 100_000;

impl Model {
    /// Read a model from JSON text and validate it.
    pub fn from_json(text: &str) -> Result<Model, ModelError> {
        let v = json::parse(text).map_err(|e| err("", format!("JSON 오류 ({}번째 바이트): {}", e.pos, e.msg)))?;
        Model::from_value(&v)
    }

    /// Read a model from a parsed JSON value and validate it.
    pub fn from_value(v: &Value) -> Result<Model, ModelError> {
        let Value::Obj(_) = v else { return Err(err("", "모델은 JSON 객체여야 합니다")) };

        let mut blocks = Vec::new();
        for (i, b) in arr(v, "blocks", "blocks")?.iter().enumerate() {
            let p = format!("blocks[{i}]");
            let block = match b {
                Value::Str(id) => Block { id: id.clone(), kind: String::new(), rooms: None },
                Value::Obj(_) => Block {
                    id: req_str(b, "id", &format!("{p}.id"))?,
                    kind: opt_str(b, "kind", &format!("{p}.kind"))?.unwrap_or_default(),
                    rooms: opt_u32(b, "rooms", &format!("{p}.rooms"))?,
                },
                _ => return Err(err(p, "블록 이름(문자열)이나 객체여야 합니다")),
            };
            check_id(&block.id, &p)?;
            blocks.push(block);
        }
        if blocks.is_empty() {
            return Err(err("blocks", "블록이 하나 이상 있어야 합니다"));
        }
        if blocks.len() > MAX_BLOCKS {
            return Err(err("blocks", format!("블록은 {MAX_BLOCKS}개까지입니다")));
        }

        // Courses: ids first, so students and teachers can name them.
        let course_vals = arr(v, "courses", "courses")?;
        if course_vals.len() > MAX_COURSES {
            return Err(err("courses", format!("과목은 {MAX_COURSES}개까지입니다")));
        }
        let mut course_ids: Vec<String> = Vec::with_capacity(course_vals.len());
        for (i, c) in course_vals.iter().enumerate() {
            let p = format!("courses[{i}]");
            let id = match c {
                Value::Str(id) => id.clone(),
                Value::Obj(_) => req_str(c, "id", &format!("{p}.id"))?,
                _ => return Err(err(p, "과목 이름(문자열)이나 객체여야 합니다")),
            };
            check_id(&id, &p)?;
            course_ids.push(id);
        }
        // Sorted (name, index) pairs: students may name courses tens of thousands of times.
        let mut by_name: Vec<(&str, usize)> = course_ids.iter().enumerate().map(|(i, x)| (x.as_str(), i)).collect();
        by_name.sort_unstable();
        let course_index = |name: &str| by_name.binary_search_by(|x| x.0.cmp(name)).ok().map(|k| by_name[k].1);

        // Students.
        let student_vals = arr(v, "students", "students")?;
        if student_vals.len() > MAX_STUDENTS {
            return Err(err("students", format!("학생은 {MAX_STUDENTS}명까지입니다")));
        }
        let mut students: Vec<Student> = Vec::with_capacity(student_vals.len());
        for (i, s) in student_vals.iter().enumerate() {
            let p = format!("students[{i}]");
            let Value::Obj(_) = s else {
                return Err(err(p, "학생은 객체여야 합니다 ({\"id\": ..., \"courses\": [...]})"));
            };
            let id = req_str(s, "id", &format!("{p}.id"))?;
            check_id(&id, &p)?;
            let names = arr(s, "courses", &format!("{p}.courses"))?;
            if names.len() > MAX_CHOICES {
                return Err(err(format!("{p}.courses"), format!("한 학생의 선택은 {MAX_CHOICES}개까지입니다")));
            }
            let mut courses = Vec::with_capacity(names.len());
            for (j, n) in names.iter().enumerate() {
                let q = format!("{p}.courses[{j}]");
                let Value::Str(name) = n else { return Err(err(q, "과목 이름(문자열)이어야 합니다")) };
                let Some(c) = course_index(name) else { return Err(err(q, format!("없는 과목 '{name}'"))) };
                if courses.contains(&c) {
                    return Err(err(q, format!("'{name}'{} 두 번 골랐습니다", josa(name, "을", "를"))));
                }
                courses.push(c);
            }
            students.push(Student { id, courses });
        }
        let mut chosen = vec![0u32; course_ids.len()];
        for s in &students {
            for &c in &s.courses {
                chosen[c] += 1;
            }
        }

        // Course details.
        let mut courses = Vec::with_capacity(course_vals.len());
        for (i, c) in course_vals.iter().enumerate() {
            let p = format!("courses[{i}]");
            let id = course_ids[i].clone();
            let (kind, listed, min, max, sections, per_block) = match c {
                Value::Obj(_) => (
                    opt_str(c, "kind", &format!("{p}.kind"))?.unwrap_or_default(),
                    match c.get("blocks") {
                        None | Some(Value::Null) => None,
                        Some(x) => Some(name_list(
                            x,
                            &format!("{p}.blocks"),
                            |n| blocks.iter().position(|b| b.id == n),
                            "블록",
                        )?),
                    },
                    opt_u32(c, "min", &format!("{p}.min"))?,
                    opt_u32(c, "max", &format!("{p}.max"))?,
                    match c.get("sections") {
                        None | Some(Value::Null) => None,
                        Some(Value::Obj(_)) => {
                            let x = c.get("sections").unwrap_or(&Value::Null);
                            Some((
                                opt_u32(x, "min", &format!("{p}.sections.min"))?,
                                opt_u32(x, "max", &format!("{p}.sections.max"))?,
                            ))
                        }
                        Some(x) => {
                            let n = as_u32(x, &format!("{p}.sections"))?;
                            Some((Some(n), Some(n)))
                        }
                    },
                    opt_u32(c, "per_block", &format!("{p}.per_block"))?,
                ),
                _ => (String::new(), None, None, None, None, None),
            };
            let min = min.unwrap_or(1);
            if min == 0 {
                return Err(err(format!("{p}.min"), "반의 최소 인원은 1명 이상이어야 합니다"));
            }
            for (key, x) in [("min", Some(min)), ("max", max), ("per_block", per_block)] {
                if x.is_some_and(|x| x > MAX_NUMBER) {
                    return Err(err(format!("{p}.{key}"), format!("{MAX_NUMBER} 이하여야 합니다")));
                }
            }
            if let Some(mx) = max {
                if mx < min {
                    return Err(err(format!("{p}.max"), format!("최대 인원 {mx}명이 최소 인원 {min}명보다 적습니다")));
                }
            }
            let same_kind: Vec<usize> = (0..blocks.len()).filter(|&b| blocks[b].kind == kind).collect();
            let allowed = match listed {
                None => same_kind,
                Some(list) => {
                    for &b in &list {
                        if blocks[b].kind != kind {
                            return Err(err(
                                format!("{p}.blocks"),
                                format!(
                                    "블록 {}의 종류('{}')가 과목의 종류('{}')와 다릅니다",
                                    blocks[b].id, blocks[b].kind, kind
                                ),
                            ));
                        }
                    }
                    let mut l = list;
                    l.sort_unstable();
                    l
                }
            };
            if allowed.is_empty() {
                return Err(err(
                    &p,
                    format!("과목 '{id}'{} 넣을 블록이 없습니다 (종류 '{kind}')", josa(&id, "을", "를")),
                ));
            }
            let n = chosen[i];
            let default_max_sections = match max {
                _ if n == 0 => 0,
                Some(mx) => n.div_ceil(mx),
                None => 1,
            };
            let (min_sections, max_sections) = match sections {
                None => (0, default_max_sections),
                Some((lo, hi)) => {
                    let lo = lo.unwrap_or(0);
                    let hi = hi.unwrap_or(default_max_sections.max(lo));
                    if lo > MAX_NUMBER || hi > MAX_NUMBER {
                        return Err(err(format!("{p}.sections"), format!("{MAX_NUMBER} 이하여야 합니다")));
                    }
                    if hi < lo {
                        return Err(err(
                            format!("{p}.sections"),
                            format!("최대 {hi}개 반이 최소 {lo}개 반보다 적습니다"),
                        ));
                    }
                    (lo, hi)
                }
            };
            let per_block = match per_block {
                None => max_sections,
                Some(0) if max_sections > 0 => {
                    return Err(err(format!("{p}.per_block"), "1 이상이어야 합니다"));
                }
                Some(k) => k.min(max_sections),
            };
            courses.push(Course { id, kind, blocks: allowed, min, max, min_sections, max_sections, per_block });
        }

        // Teachers.
        let mut teachers: Vec<Teacher> = Vec::new();
        match v.get("teachers") {
            None | Some(Value::Null) => {}
            Some(Value::Arr(a)) => {
                if a.len() > MAX_TEACHERS {
                    return Err(err("teachers", format!("교사는 {MAX_TEACHERS}명까지입니다")));
                }
                for (i, t) in a.iter().enumerate() {
                    let p = format!("teachers[{i}]");
                    let Value::Obj(_) = t else {
                        return Err(err(p, "교사는 객체여야 합니다 ({\"id\": ..., \"courses\": [...]})"));
                    };
                    let id = req_str(t, "id", &format!("{p}.id"))?;
                    check_id(&id, &p)?;
                    let list = arr(t, "courses", &format!("{p}.courses"))?;
                    let mut cs = name_list(&Value::Arr(list.to_vec()), &format!("{p}.courses"), course_index, "과목")?;
                    cs.sort_unstable();
                    let max = opt_u32(t, "max", &format!("{p}.max"))?;
                    if max.is_some_and(|x| x > MAX_NUMBER) {
                        return Err(err(format!("{p}.max"), format!("{MAX_NUMBER} 이하여야 합니다")));
                    }
                    let tb = match t.get("blocks") {
                        None | Some(Value::Null) => (0..blocks.len()).collect(),
                        Some(x) => {
                            let q = format!("{p}.blocks");
                            let mut l = name_list(x, &q, |n| blocks.iter().position(|b| b.id == n), "블록")?;
                            if l.is_empty() {
                                return Err(err(q, "교사가 올 수 있는 블록이 하나는 있어야 합니다"));
                            }
                            l.sort_unstable();
                            l
                        }
                    };
                    teachers.push(Teacher { id, courses: cs, max, blocks: tb });
                }
            }
            Some(_) => return Err(err("teachers", "배열이어야 합니다")),
        }

        // Rules.
        let mut rules = Vec::new();
        match v.get("rules") {
            None | Some(Value::Null) => {}
            Some(Value::Arr(a)) => {
                for (i, r) in a.iter().enumerate() {
                    let p = format!("rules[{i}]");
                    let ty = req_str(r, "type", &format!("{p}.type"))?;
                    match ty.as_str() {
                        "apart" => {
                            let list = arr(r, "courses", &format!("{p}.courses"))?;
                            let mut cs =
                                name_list(&Value::Arr(list.to_vec()), &format!("{p}.courses"), course_index, "과목")?;
                            cs.sort_unstable();
                            if cs.len() < 2 {
                                return Err(err(format!("{p}.courses"), "과목이 둘 이상 있어야 합니다"));
                            }
                            rules.push(Rule::Apart(cs));
                        }
                        "rooms" => {
                            let list = arr(r, "courses", &format!("{p}.courses"))?;
                            let mut cs =
                                name_list(&Value::Arr(list.to_vec()), &format!("{p}.courses"), course_index, "과목")?;
                            cs.sort_unstable();
                            if cs.is_empty() {
                                return Err(err(format!("{p}.courses"), "과목이 하나 이상 있어야 합니다"));
                            }
                            let rooms = match r.get("rooms") {
                                Some(x) => as_u32(x, &format!("{p}.rooms"))?,
                                None => return Err(err(format!("{p}.rooms"), "꼭 있어야 합니다")),
                            };
                            if rooms == 0 || rooms > MAX_NUMBER {
                                return Err(err(format!("{p}.rooms"), format!("1 이상 {MAX_NUMBER} 이하여야 합니다")));
                            }
                            let name = opt_str(r, "name", &format!("{p}.name"))?
                                .filter(|n| !n.trim().is_empty())
                                .unwrap_or_else(|| String::from("특별실"));
                            rules.push(Rule::Rooms { name, courses: cs, rooms });
                        }
                        other => {
                            return Err(err(
                                format!("{p}.type"),
                                format!("모르는 규칙 '{other}' (apart, rooms만 됩니다)"),
                            ));
                        }
                    }
                }
            }
            Some(_) => return Err(err("rules", "배열이어야 합니다")),
        }

        let allow_drop = match v.get("allow_drop") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(err("allow_drop", "true 또는 false여야 합니다")),
        };

        let m = Model { blocks, courses, teachers, students, rules, allow_drop };
        m.validate()?;
        Ok(m)
    }

    /// Check what [`Model::from_json`] guarantees, for a model built or changed in code:
    /// names present and distinct, indices in range and in order, sizes within the limits.
    /// [`crate::encode()`], [`crate::check()`] and [`crate::bound()`] call it first.
    pub fn validate(&self) -> Result<(), ModelError> {
        let (nb, nc) = (self.blocks.len(), self.courses.len());
        if nb == 0 {
            return Err(err("blocks", "블록이 하나 이상 있어야 합니다"));
        }
        if nb > MAX_BLOCKS {
            return Err(err("blocks", format!("블록은 {MAX_BLOCKS}개까지입니다")));
        }
        if nc > MAX_COURSES {
            return Err(err("courses", format!("과목은 {MAX_COURSES}개까지입니다")));
        }
        if self.teachers.len() > MAX_TEACHERS {
            return Err(err("teachers", format!("교사는 {MAX_TEACHERS}명까지입니다")));
        }
        if self.students.len() > MAX_STUDENTS {
            return Err(err("students", format!("학생은 {MAX_STUDENTS}명까지입니다")));
        }
        for (i, b) in self.blocks.iter().enumerate() {
            check_id(&b.id, &format!("blocks[{i}]"))?;
        }
        if let Some(i) = repeated(self.blocks.iter().map(|b| b.id.as_str())) {
            let id = &self.blocks[i].id;
            return Err(err(
                format!("blocks[{i}]"),
                format!("블록 이름 '{id}'{} 두 번 나옵니다", josa(id, "이", "가")),
            ));
        }
        let increasing = |l: &[usize], n: usize| l.iter().all(|&x| x < n) && l.windows(2).all(|w| w[0] < w[1]);
        for (i, c) in self.courses.iter().enumerate() {
            let p = format!("courses[{i}]");
            check_id(&c.id, &p)?;
            if c.blocks.is_empty()
                || !increasing(&c.blocks, nb)
                || c.blocks.iter().any(|&b| self.blocks[b].kind != c.kind)
            {
                return Err(err(
                    format!("{p}.blocks"),
                    "블록 목록이 비었거나, 없는 블록이나 종류가 다른 블록이 있습니다",
                ));
            }
            if c.min == 0 || c.min > MAX_NUMBER || c.max.is_some_and(|x| x < c.min || x > MAX_NUMBER) {
                return Err(err(&p, format!("반 인원은 1명 이상 {MAX_NUMBER}명 이하, 최대가 최소 이상이어야 합니다")));
            }
            if c.min_sections > c.max_sections || c.max_sections > MAX_NUMBER {
                return Err(err(
                    format!("{p}.sections"),
                    format!("반 수는 최소가 최대 이하, 최대가 {MAX_NUMBER} 이하여야 합니다"),
                ));
            }
            if c.per_block > c.max_sections || (c.per_block == 0 && c.max_sections > 0) {
                return Err(err(format!("{p}.per_block"), "한 블록의 반 수는 1 이상, 전체 최대 반 수 이하여야 합니다"));
            }
        }
        if let Some(i) = repeated(self.courses.iter().map(|c| c.id.as_str())) {
            let id = &self.courses[i].id;
            return Err(err(
                format!("courses[{i}]"),
                format!("과목 이름 '{id}'{} 두 번 나옵니다", josa(id, "이", "가")),
            ));
        }
        for (i, t) in self.teachers.iter().enumerate() {
            let p = format!("teachers[{i}]");
            check_id(&t.id, &p)?;
            if !increasing(&t.courses, nc) {
                return Err(err(format!("{p}.courses"), "없는 과목이 있거나 과목 번호가 차례대로가 아닙니다"));
            }
            if t.max.is_some_and(|x| x > MAX_NUMBER) {
                return Err(err(format!("{p}.max"), format!("{MAX_NUMBER} 이하여야 합니다")));
            }
            if t.blocks.is_empty() || !increasing(&t.blocks, nb) {
                return Err(err(
                    format!("{p}.blocks"),
                    "블록 목록이 비었거나, 없는 블록이 있거나 블록 번호가 차례대로가 아닙니다",
                ));
            }
        }
        if let Some(i) = repeated(self.teachers.iter().map(|t| t.id.as_str())) {
            let id = &self.teachers[i].id;
            return Err(err(format!("teachers[{i}]"), format!("교사 '{id}'{} 두 번 나옵니다", josa(id, "이", "가"))));
        }
        for (i, s) in self.students.iter().enumerate() {
            let p = format!("students[{i}]");
            check_id(&s.id, &p)?;
            if s.courses.len() > MAX_CHOICES {
                return Err(err(format!("{p}.courses"), format!("한 학생의 선택은 {MAX_CHOICES}개까지입니다")));
            }
            for (j, &c) in s.courses.iter().enumerate() {
                if c >= nc || s.courses[..j].contains(&c) {
                    return Err(err(format!("{p}.courses[{j}]"), "없는 과목이거나 같은 과목을 두 번 골랐습니다"));
                }
            }
        }
        if let Some(i) = repeated(self.students.iter().map(|s| s.id.as_str())) {
            let id = &self.students[i].id;
            return Err(err(format!("students[{i}]"), format!("학생 '{id}'{} 두 번 나옵니다", josa(id, "이", "가"))));
        }
        for (i, r) in self.rules.iter().enumerate() {
            match r {
                Rule::Apart(cs) => {
                    if cs.len() < 2 || !increasing(cs, nc) {
                        return Err(err(
                            format!("rules[{i}].courses"),
                            "과목이 둘 이상, 없는 과목 없이 차례대로 있어야 합니다",
                        ));
                    }
                }
                Rule::Rooms { name, courses, rooms } => {
                    check_id(name, &format!("rules[{i}].name"))?;
                    if courses.is_empty() || !increasing(courses, nc) {
                        return Err(err(
                            format!("rules[{i}].courses"),
                            "과목이 하나 이상, 없는 과목 없이 차례대로 있어야 합니다",
                        ));
                    }
                    if *rooms == 0 || *rooms > MAX_NUMBER {
                        return Err(err(format!("rules[{i}].rooms"), format!("1 이상 {MAX_NUMBER} 이하여야 합니다")));
                    }
                }
            }
        }
        Ok(())
    }

    /// The model as a JSON value. Every default is written out, so reading the result
    /// gives back an equal model.
    pub fn to_value(&self) -> Value {
        let blocks = self
            .blocks
            .iter()
            .map(|b| {
                let mut m = vec![(String::from("id"), json::s(&b.id))];
                if !b.kind.is_empty() {
                    m.push((String::from("kind"), json::s(&b.kind)));
                }
                if let Some(r) = b.rooms {
                    m.push((String::from("rooms"), json::int(r)));
                }
                Value::Obj(m)
            })
            .collect();
        let courses = self
            .courses
            .iter()
            .map(|c| {
                let mut m = vec![(String::from("id"), json::s(&c.id))];
                if !c.kind.is_empty() {
                    m.push((String::from("kind"), json::s(&c.kind)));
                }
                m.push((
                    String::from("blocks"),
                    Value::Arr(c.blocks.iter().map(|&b| json::s(&self.blocks[b].id)).collect()),
                ));
                m.push((String::from("min"), json::int(c.min)));
                if let Some(x) = c.max {
                    m.push((String::from("max"), json::int(x)));
                }
                m.push((
                    String::from("sections"),
                    json::obj([("min", json::int(c.min_sections)), ("max", json::int(c.max_sections))]),
                ));
                m.push((String::from("per_block"), json::int(c.per_block)));
                Value::Obj(m)
            })
            .collect();
        let teachers = self
            .teachers
            .iter()
            .map(|t| {
                let mut m = vec![
                    (String::from("id"), json::s(&t.id)),
                    (
                        String::from("courses"),
                        Value::Arr(t.courses.iter().map(|&c| json::s(&self.courses[c].id)).collect()),
                    ),
                ];
                if let Some(x) = t.max {
                    m.push((String::from("max"), json::int(x)));
                }
                if t.blocks.len() < self.blocks.len() {
                    m.push((
                        String::from("blocks"),
                        Value::Arr(t.blocks.iter().map(|&b| json::s(&self.blocks[b].id)).collect()),
                    ));
                }
                Value::Obj(m)
            })
            .collect();
        let students = self
            .students
            .iter()
            .map(|s| {
                json::obj([
                    ("id", json::s(&s.id)),
                    ("courses", Value::Arr(s.courses.iter().map(|&c| json::s(&self.courses[c].id)).collect())),
                ])
            })
            .collect();
        let rules = self
            .rules
            .iter()
            .map(|r| match r {
                Rule::Apart(cs) => json::obj([
                    ("type", json::s("apart")),
                    ("courses", Value::Arr(cs.iter().map(|&c| json::s(&self.courses[c].id)).collect())),
                ]),
                Rule::Rooms { name, courses, rooms } => json::obj([
                    ("type", json::s("rooms")),
                    ("name", json::s(name)),
                    ("rooms", json::int(*rooms as u64)),
                    ("courses", Value::Arr(courses.iter().map(|&c| json::s(&self.courses[c].id)).collect())),
                ]),
            })
            .collect();
        json::obj([
            ("blocks", Value::Arr(blocks)),
            ("courses", Value::Arr(courses)),
            ("teachers", Value::Arr(teachers)),
            ("students", Value::Arr(students)),
            ("rules", Value::Arr(rules)),
            ("allow_drop", Value::Bool(self.allow_drop)),
        ])
    }

    /// The model as compact JSON text.
    pub fn to_json(&self) -> String {
        json::to_string(&self.to_value())
    }

    /// Index of the block named `id`.
    pub fn block_index(&self, id: &str) -> Option<usize> {
        self.blocks.iter().position(|b| b.id == id)
    }

    /// Index of the course named `id`.
    pub fn course_index(&self, id: &str) -> Option<usize> {
        self.courses.iter().position(|c| c.id == id)
    }

    /// Index of the teacher named `id`.
    pub fn teacher_index(&self, id: &str) -> Option<usize> {
        self.teachers.iter().position(|t| t.id == id)
    }

    /// Index of the student named `id`.
    pub fn student_index(&self, id: &str) -> Option<usize> {
        self.students.iter().position(|s| s.id == id)
    }

    /// How many students chose each course.
    pub fn chosen_counts(&self) -> Vec<u32> {
        let mut n = vec![0u32; self.courses.len()];
        for s in &self.students {
            for &c in &s.courses {
                n[c] += 1;
            }
        }
        n
    }

    /// Teachers who can teach each course (indices, increasing).
    pub fn qualified(&self) -> Vec<Vec<usize>> {
        let mut q = vec![Vec::new(); self.courses.len()];
        for (t, teacher) in self.teachers.iter().enumerate() {
            for &c in &teacher.courses {
                q[c].push(t);
            }
        }
        q
    }

    /// The blocks where each course can open a section: its own blocks, and for a course
    /// with teachers only those where one of them can teach.
    pub fn staffed_blocks(&self) -> Vec<Vec<usize>> {
        let q = self.qualified();
        self.courses
            .iter()
            .enumerate()
            .map(|(c, course)| {
                if q[c].is_empty() {
                    return course.blocks.clone();
                }
                course
                    .blocks
                    .iter()
                    .copied()
                    .filter(|b| q[c].iter().any(|&t| self.teachers[t].blocks.contains(b)))
                    .collect()
            })
            .collect()
    }

    /// Block names joined with ", " (for messages).
    pub(crate) fn block_names(&self, list: &[usize]) -> String {
        join(list.iter().map(|&b| self.blocks[b].id.as_str()))
    }

    /// Course names joined with ", " (for messages).
    pub(crate) fn course_names(&self, list: &[usize]) -> String {
        join(list.iter().map(|&c| self.courses[c].id.as_str()))
    }
}

/// The particle after `word`: `a` after a final consonant (받침), `b` after a vowel, and
/// "a(b)" when the text does not tell (Latin letters, symbols). A closing parenthesis is
/// skipped with what it holds ("물리학(심화)" reads as 물리학); digits and Roman numerals are
/// read the Korean way (1 일, 2 이, 10 십, Ⅱ 이).
pub(crate) fn josa(word: &str, a: &str, b: &str) -> String {
    let mut w = word.trim_end();
    while let Some(rest) = w.strip_suffix(')') {
        match rest.rfind('(') {
            Some(i) => w = rest[..i].trim_end(),
            None => break,
        }
    }
    let final_consonant = match w.chars().last() {
        Some(ch @ '\u{AC00}'..='\u{D7A3}') => Some((ch as u32 - 0xAC00) % 28 != 0),
        Some(d @ '0'..='9') => Some(matches!(d, '0' | '1' | '3' | '6' | '7' | '8')),
        Some(r @ ('\u{2160}'..='\u{216B}' | '\u{2170}'..='\u{217B}')) => {
            Some(matches!((r as u32 - 0x2160) % 16, 0 | 2 | 5 | 6 | 7 | 9 | 10))
        }
        _ => None,
    };
    match final_consonant {
        Some(true) => String::from(a),
        Some(false) => String::from(b),
        None => format!("{a}({b})"),
    }
}

pub(crate) fn join<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for (i, p) in parts.enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(p);
    }
    out
}

/// The first position whose name repeats an earlier one, found by sorting (50,000
/// students take no time).
fn repeated<'a>(ids: impl Iterator<Item = &'a str>) -> Option<usize> {
    let mut v: Vec<(&str, usize)> = ids.enumerate().map(|(i, s)| (s, i)).collect();
    v.sort_unstable();
    v.windows(2).filter(|w| w[0].0 == w[1].0).map(|w| w[1].1).min()
}

fn check_id(id: &str, path: &str) -> Result<(), ModelError> {
    if id.trim().is_empty() {
        return Err(err(path, "이름이 비어 있습니다"));
    }
    Ok(())
}

fn name_list(
    x: &Value,
    path: &str,
    find: impl Fn(&str) -> Option<usize>,
    what: &str,
) -> Result<Vec<usize>, ModelError> {
    let Value::Arr(a) = x else { return Err(err(path, format!("{what} 이름 배열이어야 합니다"))) };
    let mut out = Vec::with_capacity(a.len());
    for (j, n) in a.iter().enumerate() {
        let q = format!("{path}[{j}]");
        let Value::Str(name) = n else { return Err(err(q, format!("{what} 이름(문자열)이어야 합니다"))) };
        let Some(i) = find(name) else { return Err(err(q, format!("없는 {what} '{name}'"))) };
        if out.contains(&i) {
            return Err(err(q, format!("'{name}'{} 두 번 나옵니다", josa(name, "이", "가"))));
        }
        out.push(i);
    }
    Ok(out)
}

fn arr<'a>(v: &'a Value, key: &str, path: &str) -> Result<&'a [Value], ModelError> {
    match v.get(key) {
        Some(Value::Arr(a)) => Ok(a),
        Some(_) => Err(err(path, "배열이어야 합니다")),
        None => Err(err(path, "꼭 있어야 합니다")),
    }
}

fn req_str(v: &Value, key: &str, path: &str) -> Result<String, ModelError> {
    match v.get(key) {
        Some(Value::Str(s)) => Ok(s.clone()),
        Some(_) => Err(err(path, "문자열이어야 합니다")),
        None => Err(err(path, "꼭 있어야 합니다")),
    }
}

fn opt_str(v: &Value, key: &str, path: &str) -> Result<Option<String>, ModelError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Str(s)) => Ok(Some(s.clone())),
        Some(_) => Err(err(path, "문자열이어야 합니다")),
    }
}

fn as_u32(x: &Value, path: &str) -> Result<u32, ModelError> {
    match x {
        Value::Int(n) if *n >= 0 && *n <= u32::MAX as i64 => Ok(*n as u32),
        _ => Err(err(path, "0 이상의 정수여야 합니다")),
    }
}

fn opt_u32(v: &Value, key: &str, path: &str) -> Result<Option<u32>, ModelError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => as_u32(x, path).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::josa;

    #[test]
    fn particles() {
        let cases = [
            ("물리학", "을"),
            ("지리", "를"),
            ("물리학(심화)", "을"),
            ("지리 (심화)", "를"),
            ("화학Ⅱ", "를"),
            ("물리학Ⅰ", "을"),
            ("20101", "을"),
            ("12", "를"),
            ("10", "을"),
            ("AI", "을(를)"),
            ("C++", "을(를)"),
            ("", "을(를)"),
            ("수학)", "을(를)"),
        ];
        for (word, want) in cases {
            assert_eq!(josa(word, "을", "를"), want, "{word}");
        }
        assert_eq!(josa("박지영", "은", "는"), "은");
        assert_eq!(josa("김민수", "이", "가"), "가");
    }
}
