//! The page's project file: a `blockmodel` model (blocks, courses, teachers, students,
//! rules) with two additions the engine ignores: a `title`, and each student's `name`.
//! [`draft`] makes a first project from a registration table so the page can show it for
//! editing.

use blockmodel::json::{self, Value};
use blockmodel::model::Model;

use crate::import::Registration;

/// A project as the page and the CLI keep it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    /// The model the engine reads.
    pub model: Model,
    /// Each student's name (empty when unknown), in model order.
    pub names: Vec<String>,
    /// Title for files and sheets ("2027학년도 2학년 선택과목").
    pub title: String,
}

/// Read a project (a model JSON with optional `title` and student `name` fields).
pub fn parse(text: &str) -> Result<Project, String> {
    let v = json::parse(text).map_err(|e| format!("설정 파일이 JSON이 아니에요 ({}번째 바이트: {})", e.pos, e.msg))?;
    let model = Model::from_value(&v).map_err(|e| e.to_string())?;
    let names = match v.get("students") {
        Some(Value::Arr(a)) => a
            .iter()
            .map(|s| match s.get("name") {
                Some(Value::Str(n)) => n.clone(),
                _ => String::new(),
            })
            .collect(),
        _ => vec![String::new(); model.students.len()],
    };
    let title = match v.get("title") {
        Some(Value::Str(t)) => t.clone(),
        _ => String::new(),
    };
    Ok(Project { model, names, title })
}

/// The project as JSON: the model's own JSON with `title` first and each student's name.
/// A course's `blocks`, `sections` and `per_block` are left out when they are what the
/// engine would work out anyway (every block of its kind; 0 to as many sections as its
/// takers need; no limit per block), so they follow later edits of `max` or of the
/// choices instead of keeping a number worked out from the old ones.
pub fn to_value(p: &Project) -> Value {
    let Value::Obj(mut fields) = p.model.to_value() else { unreachable!("a model is an object") };
    let m = &p.model;
    let chosen = m.chosen_counts();
    for (k, v) in fields.iter_mut() {
        if k == "courses" {
            if let Value::Arr(list) = v {
                for ((c, course), x) in m.courses.iter().enumerate().zip(list.iter_mut()) {
                    let Value::Obj(f) = x else { continue };
                    let every = (0..m.blocks.len()).filter(|&b| m.blocks[b].kind == course.kind).count();
                    let need = match course.max {
                        _ if chosen[c] == 0 => 0,
                        Some(mx) => chosen[c].div_ceil(mx),
                        None => 1,
                    };
                    let auto_sections = course.min_sections == 0 && course.max_sections == need;
                    f.retain(|(key, _)| match key.as_str() {
                        "blocks" => course.blocks.len() != every,
                        "sections" => !auto_sections,
                        "per_block" => course.per_block != course.max_sections,
                        _ => true,
                    });
                }
            }
        }
        if k == "students" {
            if let Value::Arr(list) = v {
                for (s, name) in list.iter_mut().zip(&p.names) {
                    if let Value::Obj(f) = s {
                        if !name.is_empty() {
                            f.insert(1, (String::from("name"), json::s(name)));
                        }
                    }
                }
            }
        }
    }
    if !p.title.is_empty() {
        fields.insert(0, (String::from("title"), json::s(&p.title)));
    }
    Value::Obj(fields)
}

/// Choices for a first project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftOptions {
    /// Blocks (default: as many as the most courses one student chose).
    pub blocks: Option<usize>,
    /// Classrooms per block (default: no limit).
    pub rooms: Option<u32>,
    /// Largest section (default 30).
    pub max: Option<u32>,
    /// Smallest section (default 1).
    pub min: u32,
    /// Title.
    pub title: String,
}

impl Default for DraftOptions {
    fn default() -> Self {
        DraftOptions { blocks: None, rooms: None, max: Some(30), min: 1, title: String::new() }
    }
}

/// Block names: A, B, ..., Z, AA, AB, ...
pub fn block_name(i: usize) -> String {
    crate::table::col_letter(i)
}

/// A first project from a registration: every course may go in every block, sections of
/// `min` to `max` students, as many as the takers need.
pub fn draft(reg: &Registration, o: &DraftOptions) -> Result<Project, String> {
    let most = reg.students.iter().map(|s| s.courses.len()).max().unwrap_or(1);
    let nb = o.blocks.unwrap_or(most).clamp(1, blockmodel::model::MAX_BLOCKS);
    let blocks: Vec<Value> = (0..nb)
        .map(|b| match o.rooms {
            Some(r) => json::obj([("id", json::s(&block_name(b))), ("rooms", json::int(r))]),
            None => json::s(&block_name(b)),
        })
        .collect();
    let courses: Vec<Value> = reg
        .courses
        .iter()
        .map(|c| {
            let mut f = vec![(String::from("id"), json::s(&c.name)), (String::from("min"), json::int(o.min.max(1)))];
            if let Some(mx) = o.max {
                f.push((String::from("max"), json::int(mx.max(o.min.max(1)))));
            }
            Value::Obj(f)
        })
        .collect();
    // Students named by 학번 must be distinct; a name used as the id may repeat.
    let mut ids: Vec<String> = Vec::with_capacity(reg.students.len());
    let mut seen = std::collections::HashMap::new();
    for s in &reg.students {
        let n = seen.entry(s.id.clone()).or_insert(0usize);
        *n += 1;
        ids.push(if *n == 1 { s.id.clone() } else { format!("{} ({})", s.id, n) });
    }
    let students: Vec<Value> = reg
        .students
        .iter()
        .zip(&ids)
        .map(|(s, id)| {
            json::obj([("id", json::s(id)), ("courses", Value::Arr(s.courses.iter().map(|c| json::s(c)).collect()))])
        })
        .collect();
    let v = json::obj([
        ("blocks", Value::Arr(blocks)),
        ("courses", Value::Arr(courses)),
        ("students", Value::Arr(students)),
    ]);
    let model = Model::from_value(&v).map_err(|e| e.to_string())?;
    let names = reg.students.iter().map(|s| if s.name == s.id { String::new() } else { s.name.clone() }).collect();
    Ok(Project { model, names, title: o.title.clone() })
}
