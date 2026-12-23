//! The page's project file: a `blockmodel` model (blocks, courses, teachers, students,
//! rules) with two additions the engine ignores: a `title`, and each student's `name`.
//! [`draft`] makes a first project from a registration table so the page can show it for
//! editing; [`group_blocks`] sets its blocks after the registration's 선택군.

use blockmodel::json::{self, Value};
use blockmodel::model::{Block, Model};

use crate::import::{Group, Registration};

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

/// The blocks [`group_blocks`] gave a 선택군.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupBlocks {
    /// The 선택군's label; empty for the blocks added for courses in no 선택군.
    pub name: String,
    /// Names of its blocks.
    pub blocks: Vec<String>,
    /// Its courses (for the added blocks: the courses in no 선택군 that somebody chose).
    pub courses: Vec<String>,
}

/// Blocks after the 선택군, as a school runs them when it sets its blocks before 수강신청
/// (선택군 = 블록): each 선택군 gets as many blocks as a student picks of it (what its label
/// says, `택2`, `1~2과목`; the most any student picked when it says nothing; never more than
/// its courses), named after it (`1군`; `2군-1`, `2군-2`; A, B, ... when the labels give no
/// short distinct names), and its courses go only into those. A course in no 선택군 may go
/// into any block of its kind, and blocks are added for them (A, B, ...): as many as the
/// most of them one student chose. A 선택군 holds courses of one kind (its blocks are of
/// it). New blocks keep the classroom count all the old ones shared, if they did; a teacher
/// who comes on some blocks' days keeps those of them whose names stay (every block when
/// none does); the rest of the project (sections, teachers, rules) stays.
pub fn group_blocks(p: &Project, groups: &[Group]) -> Result<(Project, Vec<GroupBlocks>), String> {
    let m = &p.model;
    let index = |name: &str| m.courses.iter().position(|c| c.id == name);
    // each 선택군's courses in the project, and how many blocks it takes
    let mut parts: Vec<(&Group, Vec<usize>, usize)> = Vec::new();
    for g in groups {
        let mut members: Vec<usize> = g.courses.iter().filter_map(|c| index(c)).collect();
        members.dedup();
        let most = m.students.iter().map(|s| s.courses.iter().filter(|c| members.contains(c)).count()).max();
        let n = g.pick.map_or(most.unwrap_or(0), |(_, hi)| hi as usize).min(members.len());
        if n == 0 {
            continue;
        }
        let kind = &m.courses[members[0]].kind;
        if members.iter().any(|&c| m.courses[c].kind != *kind) {
            let list: Vec<String> = members
                .iter()
                .map(|&c| {
                    let k = &m.courses[c].kind;
                    format!("{} ({})", m.courses[c].id, if k.is_empty() { "기본" } else { k })
                })
                .collect();
            return Err(format!(
                "선택군 '{}'에 블록 종류가 다른 과목이 있어 한 블록에 둘 수 없어요: {}",
                g.name,
                list.join(", ")
            ));
        }
        parts.push((g, members, n));
    }
    if parts.is_empty() {
        return Err(String::from(
            "선택군이 없어요. 수강신청 파일에 '1군(택1)'처럼 선택군을 적은 줄(또는 설문 질문)이 있어야 해요",
        ));
    }
    // blocks for the courses in no 선택군, per kind
    let grouped = |c: usize| parts.iter().any(|(_, members, _)| members.contains(&c));
    let mut kinds: Vec<&str> = Vec::new();
    for (c, course) in m.courses.iter().enumerate() {
        if !grouped(c) && !kinds.contains(&course.kind.as_str()) {
            kinds.push(course.kind.as_str());
        }
    }
    let extra: Vec<(&str, usize)> = kinds
        .iter()
        .map(|&k| {
            let most =
                m.students.iter().map(|s| s.courses.iter().filter(|&&c| !grouped(c) && m.courses[c].kind == k).count());
            (k, most.max().unwrap_or(0))
        })
        .filter(|&(_, n)| n > 0)
        .collect();
    // names: each 선택군's short name when every one has a distinct one, else letters
    let shorts: Vec<Option<String>> = parts.iter().map(|(g, _, _)| short_name(&g.name)).collect();
    let named = shorts.iter().enumerate().all(|(i, a)| a.is_some() && !shorts[..i].contains(a));
    let mut names: Vec<String> = Vec::new();
    let mut letters = 0usize;
    let mut letter = |names: &[String]| loop {
        let n = block_name(letters);
        letters += 1;
        if !names.contains(&n) {
            break n;
        }
    };
    let mut blocks: Vec<Block> = Vec::new();
    let rooms = {
        let mut r: Vec<Option<u32>> = m.blocks.iter().map(|b| b.rooms).collect();
        r.dedup();
        if r.len() == 1 { r[0] } else { None }
    };
    let mut out: Vec<GroupBlocks> = Vec::new();
    let mut allowed: Vec<Vec<usize>> = vec![Vec::new(); m.courses.len()];
    for ((g, members, n), short) in parts.iter().zip(&shorts) {
        let kind = m.courses[members[0]].kind.clone();
        let mut ids = Vec::new();
        for k in 0..*n {
            let id = match short {
                Some(s) if named && *n == 1 => s.clone(),
                Some(s) if named => format!("{s}-{}", k + 1),
                _ => letter(&names),
            };
            for &c in members {
                allowed[c].push(blocks.len());
            }
            names.push(id.clone());
            ids.push(id.clone());
            blocks.push(Block { id, kind: kind.clone(), rooms });
        }
        out.push(GroupBlocks {
            name: g.name.clone(),
            blocks: ids,
            courses: members.iter().map(|&c| m.courses[c].id.clone()).collect(),
        });
    }
    let chosen = m.chosen_counts();
    for (kind, n) in extra {
        let mut ids = Vec::new();
        for _ in 0..n {
            let id = letter(&names);
            names.push(id.clone());
            ids.push(id.clone());
            blocks.push(Block { id, kind: kind.to_string(), rooms });
        }
        let courses = (0..m.courses.len())
            .filter(|&c| !grouped(c) && m.courses[c].kind == kind && chosen[c] > 0)
            .map(|c| m.courses[c].id.clone())
            .collect();
        out.push(GroupBlocks { name: String::new(), blocks: ids, courses });
    }
    let mut model = m.clone();
    for (c, course) in model.courses.iter_mut().enumerate() {
        // in block order: each 선택군's blocks follow the one before
        course.blocks = if grouped(c) {
            std::mem::take(&mut allowed[c])
        } else {
            (0..blocks.len()).filter(|&b| blocks[b].kind == course.kind).collect()
        };
    }
    for t in &mut model.teachers {
        let mut kept: Vec<usize> =
            t.blocks.iter().filter_map(|&b| blocks.iter().position(|x| x.id == m.blocks[b].id)).collect();
        kept.sort_unstable();
        t.blocks = if kept.is_empty() || t.blocks.len() == m.blocks.len() { (0..blocks.len()).collect() } else { kept };
    }
    model.blocks = blocks;
    // a course in no 선택군 whose kind has no block (nobody chose it): any block, its kind or not
    for course in &mut model.courses {
        if course.blocks.is_empty() {
            course.kind = model.blocks[0].kind.clone();
            course.blocks = (0..model.blocks.len()).filter(|&b| model.blocks[b].kind == course.kind).collect();
        }
    }
    model.validate().map_err(|e| e.to_string())?;
    Ok((Project { model, ..p.clone() }, out))
}

/// A short block name from a 선택군 label: its `N군` word (`1군`, `A군`, `가군`), or else
/// the label without what says how many to pick (`과학 (택1~2)` → `과학`); none when
/// nothing is left or it runs long.
fn short_name(label: &str) -> Option<String> {
    let words = label.split(|c: char| c.is_whitespace() || "()[]{}<>【】（）［］〈〉「」『』:：,.·/|".contains(c));
    for w in words.filter(|w| !w.is_empty()) {
        let Some(head) = w.strip_suffix('군') else { continue };
        let ascii = (1..=2).contains(&head.len()) && head.chars().all(|c| c.is_ascii_alphanumeric());
        let syllable = head.chars().count() == 1 && "가나다라마바사아자차카타파하".contains(head);
        if ascii || syllable {
            return Some(w.to_string());
        }
    }
    let c: Vec<char> = label.chars().collect();
    let range_end = |mut j: usize| {
        let digits = |j: &mut usize| {
            let s = *j;
            while *j < c.len() && c[*j].is_ascii_digit() {
                *j += 1;
            }
            *j > s
        };
        if !digits(&mut j) {
            return None;
        }
        let mut e = j;
        while e < c.len() && c[e] == ' ' {
            e += 1;
        }
        if e < c.len() && matches!(c[e], '~' | '-' | '–' | '∼' | '〜') {
            let mut k = e + 1;
            while k < c.len() && c[k] == ' ' {
                k += 1;
            }
            if digits(&mut k) {
                return Some(k);
            }
        }
        Some(j)
    };
    let skip_spaces = |mut j: usize| {
        while j < c.len() && c[j] == ' ' {
            j += 1;
        }
        j
    };
    let mut kept = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '택' && (i == 0 || c[i - 1] != '선') {
            let j = skip_spaces(i + 1);
            if c.get(j) == Some(&'일') {
                i = j + 1;
                continue;
            }
            if let Some(e) = range_end(j) {
                i = e;
                continue;
            }
        }
        if c[i].is_ascii_digit() && (i == 0 || !c[i - 1].is_ascii_digit()) {
            if let Some(e) = range_end(i) {
                let j = skip_spaces(e);
                if c.get(j) == Some(&'과') && c.get(j + 1) == Some(&'목') {
                    i = j + 2;
                    continue;
                }
            }
        }
        kept.push(c[i]);
        i += 1;
    }
    // brackets left empty, and spaces and marks at the ends
    for (open, close) in [('(', ')'), ('[', ']'), ('（', '）'), ('［', '］'), ('【', '】'), ('<', '>'), ('〈', '〉')]
    {
        let mut from = 0;
        while let Some(a) = kept[from..].find(open).map(|a| from + a) {
            let inner = a + open.len_utf8();
            let Some(b) = kept[inner..].find(close).map(|b| inner + b) else { break };
            if kept[inner..b].trim().is_empty() {
                kept.replace_range(a..b + close.len_utf8(), " ");
                from = a;
            } else {
                from = inner;
            }
        }
    }
    let s = crate::table::norm(&kept);
    let s = s.trim_matches(|c: char| c.is_whitespace() || ":：,.·/|-".contains(c)).to_string();
    (!s.is_empty() && s.chars().count() <= 10).then_some(s)
}
