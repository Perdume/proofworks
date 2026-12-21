//! A block plan: sections (course, block, teacher, students) and the choices left out.
//!
//! A plan comes from [`crate::decode()`] or from a person editing one by hand; either way
//! [`crate::check()`] judges it against the model.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::json::{self, Value};
use crate::model::{Model, ModelError, err};

/// One section (반): a course meeting in one block with its teacher and students.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// Course index.
    pub course: usize,
    /// Block index.
    pub block: usize,
    /// Teacher index, if the section has one.
    pub teacher: Option<usize>,
    /// Student indices, in the model's order.
    pub students: Vec<usize>,
}

/// A whole plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Sections, by block, then course.
    pub sections: Vec<Section>,
    /// Choices left out: (student, course).
    pub dropped: Vec<(usize, usize)>,
}

impl Plan {
    /// The block each student takes each chosen course in: `at[s][i]` for the student's
    /// `i`-th choice, `None` when it is in no section. A choice in several sections reports
    /// the first one.
    pub fn placements(&self, m: &Model) -> Vec<Vec<Option<usize>>> {
        let mut at: Vec<Vec<Option<usize>>> = m.students.iter().map(|s| alloc::vec![None; s.courses.len()]).collect();
        for sec in &self.sections {
            for &s in &sec.students {
                if let Some(student) = m.students.get(s) {
                    if let Some(i) = student.courses.iter().position(|&c| c == sec.course) {
                        if at[s][i].is_none() {
                            at[s][i] = Some(sec.block);
                        }
                    }
                }
            }
        }
        at
    }

    /// The plan as a JSON value, every course, block, teacher and student by name.
    pub fn to_value(&self, m: &Model) -> Value {
        let sections = self
            .sections
            .iter()
            .map(|s| {
                let mut o = alloc::vec![
                    (String::from("course"), json::s(&m.courses[s.course].id)),
                    (String::from("block"), json::s(&m.blocks[s.block].id)),
                ];
                if let Some(t) = s.teacher {
                    o.push((String::from("teacher"), json::s(&m.teachers[t].id)));
                }
                o.push((String::from("size"), json::int(s.students.len())));
                o.push((
                    String::from("students"),
                    Value::Arr(s.students.iter().map(|&x| json::s(&m.students[x].id)).collect()),
                ));
                Value::Obj(o)
            })
            .collect();
        let dropped = self
            .dropped
            .iter()
            .map(|&(s, c)| json::obj([("student", json::s(&m.students[s].id)), ("course", json::s(&m.courses[c].id))]))
            .collect();
        json::obj([("sections", Value::Arr(sections)), ("dropped", Value::Arr(dropped))])
    }

    /// The plan as compact JSON text.
    pub fn to_json(&self, m: &Model) -> String {
        json::to_string(&self.to_value(m))
    }

    /// Read a plan written by [`Plan::to_json`] or by hand. Names must exist in the model;
    /// whether the plan keeps the rules is for [`crate::check()`] to say. `size` is ignored.
    pub fn from_json(m: &Model, text: &str) -> Result<Plan, ModelError> {
        let v = json::parse(text).map_err(|e| err("", format!("JSON 오류 ({}번째 바이트): {}", e.pos, e.msg)))?;
        let Value::Obj(_) = v else { return Err(err("", "편성표는 JSON 객체여야 합니다")) };
        let mut plan = Plan::default();
        match v.get("sections") {
            Some(Value::Arr(a)) => {
                for (i, s) in a.iter().enumerate() {
                    let p = format!("sections[{i}]");
                    let Value::Obj(_) = s else { return Err(err(p, "객체여야 합니다")) };
                    let course = name(s, "course", &p, |n| m.course_index(n), "과목")?;
                    let block = name(s, "block", &p, |n| m.block_index(n), "블록")?;
                    let teacher = match s.get("teacher") {
                        None | Some(Value::Null) => None,
                        Some(_) => Some(name(s, "teacher", &p, |n| m.teacher_index(n), "교사")?),
                    };
                    let mut students = Vec::new();
                    match s.get("students") {
                        None | Some(Value::Null) => {}
                        Some(Value::Arr(l)) => {
                            for (j, x) in l.iter().enumerate() {
                                let q = format!("{p}.students[{j}]");
                                let Value::Str(id) = x else {
                                    return Err(err(q, "학생 이름(문자열)이어야 합니다"));
                                };
                                let Some(st) = m.student_index(id) else {
                                    return Err(err(q, format!("없는 학생 '{id}'")));
                                };
                                students.push(st);
                            }
                        }
                        Some(_) => return Err(err(format!("{p}.students"), "배열이어야 합니다")),
                    }
                    plan.sections.push(Section { course, block, teacher, students });
                }
            }
            Some(_) => return Err(err("sections", "배열이어야 합니다")),
            None => return Err(err("sections", "꼭 있어야 합니다")),
        }
        match v.get("dropped") {
            None | Some(Value::Null) => {}
            Some(Value::Arr(a)) => {
                for (i, d) in a.iter().enumerate() {
                    let p = format!("dropped[{i}]");
                    let Value::Obj(_) = d else { return Err(err(p, "객체여야 합니다")) };
                    let s = name(d, "student", &p, |n| m.student_index(n), "학생")?;
                    let c = name(d, "course", &p, |n| m.course_index(n), "과목")?;
                    plan.dropped.push((s, c));
                }
            }
            Some(_) => return Err(err("dropped", "배열이어야 합니다")),
        }
        Ok(plan)
    }
}

fn name(
    v: &Value,
    key: &str,
    path: &str,
    find: impl Fn(&str) -> Option<usize>,
    what: &str,
) -> Result<usize, ModelError> {
    match v.get(key) {
        Some(Value::Str(n)) => find(n).ok_or_else(|| err(format!("{path}.{key}"), format!("없는 {what} '{n}'"))),
        Some(_) => Err(err(format!("{path}.{key}"), "문자열이어야 합니다")),
        None => Err(err(format!("{path}.{key}"), "꼭 있어야 합니다")),
    }
}
