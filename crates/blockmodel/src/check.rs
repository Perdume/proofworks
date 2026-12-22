//! Every rule checked straight from a plan, without the encoding: a second, independent
//! reading of the model, with messages in plain Korean.
//!
//! A plan is usable when it breaks no hard rule. Its cost is the number of choices it
//! leaves out (when the model allows that), the same number the encoding's soft clauses
//! count.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::json::{self, Value};
use crate::model::{Model, ModelError, Rule, join, josa};
use crate::plan::Plan;

/// What a violation is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ViolationKind {
    /// A section in a block the course may not use.
    WrongBlock,
    /// A section with no students.
    EmptySection,
    /// A section smaller than the course's minimum.
    TooSmall,
    /// A section larger than the course's maximum.
    TooLarge,
    /// More sections of a course in one block than allowed.
    PerBlock,
    /// Too few or too many sections of a course in all.
    SectionCount,
    /// More sections in a block than rooms.
    Rooms,
    /// A section without a teacher, though the course has teachers.
    NoTeacher,
    /// A teacher who does not teach this course.
    NotQualified,
    /// A teacher in a block they cannot come to.
    TeacherAway,
    /// A teacher in two sections of the same block.
    TeacherClash,
    /// A teacher over their load.
    TeacherLoad,
    /// A choice in no section and not listed as dropped.
    Missing,
    /// A choice in more than one section, or both placed and dropped.
    Twice,
    /// Two of a student's courses in the same block.
    StudentClash,
    /// A student in a section of a course they did not choose (or a dropped entry for one).
    NotChosen,
    /// A dropped choice when the model allows none.
    DropNotAllowed,
    /// Courses of an `apart` rule in the same block.
    Apart,
    /// More sections of a `rooms` rule's courses in a block than its rooms.
    SpecialRooms,
    /// A choice left out (soft, cost 1).
    Dropped,
}

impl ViolationKind {
    /// Stable short name (JSON reports, rule ids).
    pub fn as_str(self) -> &'static str {
        match self {
            ViolationKind::WrongBlock => "wrong_block",
            ViolationKind::EmptySection => "empty_section",
            ViolationKind::TooSmall => "too_small",
            ViolationKind::TooLarge => "too_large",
            ViolationKind::PerBlock => "per_block",
            ViolationKind::SectionCount => "section_count",
            ViolationKind::Rooms => "rooms",
            ViolationKind::NoTeacher => "no_teacher",
            ViolationKind::NotQualified => "not_qualified",
            ViolationKind::TeacherAway => "teacher_away",
            ViolationKind::TeacherClash => "teacher_clash",
            ViolationKind::TeacherLoad => "teacher_load",
            ViolationKind::Missing => "missing",
            ViolationKind::Twice => "twice",
            ViolationKind::StudentClash => "student_clash",
            ViolationKind::NotChosen => "not_chosen",
            ViolationKind::DropNotAllowed => "drop_not_allowed",
            ViolationKind::Apart => "apart",
            ViolationKind::SpecialRooms => "special_rooms",
            ViolationKind::Dropped => "dropped",
        }
    }
}

/// One broken rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// What it is about.
    pub kind: ViolationKind,
    /// A hard rule (the plan cannot be used as it is).
    pub hard: bool,
    /// Cost (soft violations only).
    pub cost: u64,
    /// Plain Korean, for example "물리학 A 블록 1반: 31명, 최대 28명보다 많음".
    pub message: String,
}

/// Everything wrong with a plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Violations, hard ones first.
    pub violations: Vec<Violation>,
    /// Number of hard violations.
    pub hard: usize,
    /// Summed cost of the soft ones (choices left out).
    pub cost: u64,
}

impl Report {
    /// No hard rule is broken.
    pub fn feasible(&self) -> bool {
        self.hard == 0
    }

    /// The report as a JSON value.
    pub fn to_value(&self) -> Value {
        let v = self
            .violations
            .iter()
            .map(|x| {
                json::obj([
                    ("kind", json::s(x.kind.as_str())),
                    ("hard", Value::Bool(x.hard)),
                    ("cost", json::int(x.cost)),
                    ("message", json::s(&x.message)),
                ])
            })
            .collect();
        json::obj([
            ("feasible", Value::Bool(self.feasible())),
            ("hard", json::int(self.hard)),
            ("cost", json::int(self.cost)),
            ("violations", Value::Arr(v)),
        ])
    }
}

struct Out {
    v: Vec<Violation>,
}

impl Out {
    fn hard(&mut self, kind: ViolationKind, message: String) {
        self.v.push(Violation { kind, hard: true, cost: 0, message });
    }
}

/// Check `plan` against every rule of `m`. Indices out of range in the plan are reported
/// as violations, not panics; an invalid model ([`Model::validate`]) is an error.
#[allow(clippy::needless_range_loop)] // tables indexed by course, block and teacher together
pub fn check(m: &Model, plan: &Plan) -> Result<Report, ModelError> {
    m.validate()?;
    let mut out = Out { v: Vec::new() };
    let nb = m.blocks.len();
    let nc = m.courses.len();
    let nt = m.teachers.len();
    let ns = m.students.len();
    let qualified = m.qualified();

    // Sections that name things that do not exist are dropped from the rest of the check.
    let mut secs = Vec::with_capacity(plan.sections.len());
    for (i, s) in plan.sections.iter().enumerate() {
        if s.course >= nc || s.block >= nb || s.teacher.is_some_and(|t| t >= nt) || s.students.iter().any(|&x| x >= ns)
        {
            out.hard(ViolationKind::WrongBlock, format!("{}번째 반: 없는 과목·블록·교사·학생 번호", i + 1));
            continue;
        }
        secs.push(s);
    }

    // Number each section within its (course, block) for messages: "물리학 A 블록 2반".
    let mut nth = vec![0usize; secs.len()];
    let mut seen: Vec<(usize, usize, usize)> = Vec::new();
    for (i, s) in secs.iter().enumerate() {
        match seen.iter_mut().find(|x| x.0 == s.course && x.1 == s.block) {
            Some(x) => {
                x.2 += 1;
                nth[i] = x.2;
            }
            None => {
                seen.push((s.course, s.block, 1));
                nth[i] = 1;
            }
        }
    }
    let label = |i: usize| -> String {
        let s = secs[i];
        format!("{} {} 블록 {}반", m.courses[s.course].id, m.blocks[s.block].id, nth[i])
    };

    // Sections: block, size, teacher.
    for (i, s) in secs.iter().enumerate() {
        let course = &m.courses[s.course];
        if !course.blocks.contains(&s.block) {
            out.hard(
                ViolationKind::WrongBlock,
                format!("{}: 이 과목을 열 수 없는 블록 (열 수 있는 블록: {})", label(i), m.block_names(&course.blocks)),
            );
        }
        let n = s.students.len() as u64;
        if n == 0 {
            out.hard(ViolationKind::EmptySection, format!("{}: 학생이 없는 반", label(i)));
        } else if n < course.min as u64 {
            out.hard(ViolationKind::TooSmall, format!("{}: {n}명, 최소 {}명보다 적음", label(i), course.min));
        }
        if let Some(mx) = course.max {
            if n > mx as u64 {
                out.hard(ViolationKind::TooLarge, format!("{}: {n}명, 최대 {mx}명보다 많음", label(i)));
            }
        }
        match s.teacher {
            None if !qualified[s.course].is_empty() => {
                out.hard(ViolationKind::NoTeacher, format!("{}: 교사가 없음", label(i)));
            }
            Some(t) if !m.teachers[t].courses.contains(&s.course) => {
                out.hard(
                    ViolationKind::NotQualified,
                    format!(
                        "{}: {}{} 이 과목을 가르치는 교사로 등록되지 않음",
                        label(i),
                        m.teachers[t].id,
                        josa(&m.teachers[t].id, "은", "는")
                    ),
                );
            }
            Some(t) if !m.teachers[t].blocks.contains(&s.block) => {
                let tc = &m.teachers[t];
                out.hard(
                    ViolationKind::TeacherAway,
                    format!(
                        "{}: {}{} {} 블록에 올 수 없음 (올 수 있는 블록: {})",
                        label(i),
                        tc.id,
                        josa(&tc.id, "은", "는"),
                        m.blocks[s.block].id,
                        m.block_names(&tc.blocks)
                    ),
                );
            }
            _ => {}
        }
    }

    // Sections per course and block, per course, per block.
    let mut per_cb = vec![vec![0u64; nb]; nc];
    for s in &secs {
        per_cb[s.course][s.block] += 1;
    }
    for (c, course) in m.courses.iter().enumerate() {
        for b in 0..nb {
            if per_cb[c][b] > course.per_block as u64 && course.blocks.contains(&b) {
                out.hard(
                    ViolationKind::PerBlock,
                    format!(
                        "{}: {} 블록에 {}개 반, 한 블록에 최대 {}개 반",
                        course.id, m.blocks[b].id, per_cb[c][b], course.per_block
                    ),
                );
            }
        }
        let total: u64 = per_cb[c].iter().sum();
        if total > course.max_sections as u64 {
            out.hard(
                ViolationKind::SectionCount,
                format!("{}: 모두 {total}개 반, 최대 {}개 반", course.id, course.max_sections),
            );
        } else if total < course.min_sections as u64 {
            out.hard(
                ViolationKind::SectionCount,
                format!("{}: 모두 {total}개 반, 최소 {}개 반", course.id, course.min_sections),
            );
        }
    }
    for (b, block) in m.blocks.iter().enumerate() {
        let total: u64 = (0..nc).map(|c| per_cb[c][b]).sum();
        if let Some(r) = block.rooms {
            if total > r as u64 {
                out.hard(ViolationKind::Rooms, format!("{} 블록: {total}개 반, 교실 {r}개보다 많음", block.id));
            }
        }
    }

    // Teachers.
    let mut t_block: Vec<Vec<Vec<usize>>> = vec![vec![Vec::new(); nb]; nt];
    let mut t_load = vec![0u64; nt];
    for s in &secs {
        if let Some(t) = s.teacher {
            t_block[t][s.block].push(s.course);
            t_load[t] += 1;
        }
    }
    for (t, teacher) in m.teachers.iter().enumerate() {
        for b in 0..nb {
            if t_block[t][b].len() > 1 {
                out.hard(
                    ViolationKind::TeacherClash,
                    format!(
                        "{}: {} 블록에 {}개 반 ({})",
                        teacher.id,
                        m.blocks[b].id,
                        t_block[t][b].len(),
                        m.course_names(&t_block[t][b])
                    ),
                );
            }
        }
        if let Some(mx) = teacher.max {
            if t_load[t] > mx as u64 {
                out.hard(
                    ViolationKind::TeacherLoad,
                    format!("{}: 모두 {}개 반, 최대 {mx}개 반", teacher.id, t_load[t]),
                );
            }
        }
    }

    // Students.
    // where_[s][i]: blocks of the sections holding the student's i-th choice.
    let mut where_: Vec<Vec<Vec<usize>>> = m.students.iter().map(|s| vec![Vec::new(); s.courses.len()]).collect();
    for s in &secs {
        for &st in &s.students {
            match m.students[st].courses.iter().position(|&c| c == s.course) {
                Some(i) => where_[st][i].push(s.block),
                None => out.hard(
                    ViolationKind::NotChosen,
                    format!(
                        "{}: 고르지 않은 {} 반({} 블록)에 들어 있음",
                        m.students[st].id, m.courses[s.course].id, m.blocks[s.block].id
                    ),
                ),
            }
        }
    }
    let mut drops: Vec<Vec<u32>> = m.students.iter().map(|s| vec![0; s.courses.len()]).collect();
    for &(st, c) in &plan.dropped {
        if st >= ns || c >= nc {
            out.hard(ViolationKind::NotChosen, String::from("빠진 선택 목록: 없는 학생·과목 번호"));
            continue;
        }
        match m.students[st].courses.iter().position(|&x| x == c) {
            Some(i) => drops[st][i] += 1,
            None => out.hard(
                ViolationKind::NotChosen,
                format!(
                    "{}: 고르지 않은 {}{} 빠진 선택 목록에 있음",
                    m.students[st].id,
                    m.courses[c].id,
                    josa(&m.courses[c].id, "이", "가")
                ),
            ),
        }
    }
    let mut soft = Vec::new();
    for (st, student) in m.students.iter().enumerate() {
        let mut taken: Vec<(usize, usize)> = Vec::new(); // (block, course)
        for (i, &c) in student.courses.iter().enumerate() {
            let placed = where_[st][i].len();
            let dropped = drops[st][i] as usize;
            let name = &m.courses[c].id;
            if placed + dropped == 0 {
                out.hard(
                    ViolationKind::Missing,
                    format!("{}: {name}{} 어느 반에도 없음", student.id, josa(name, "이", "가")),
                );
            } else if placed + dropped > 1 {
                out.hard(
                    ViolationKind::Twice,
                    format!(
                        "{}: {name}{} {}번 들어감 (반 {placed}, 빠진 선택 {dropped})",
                        student.id,
                        josa(name, "이", "가"),
                        placed + dropped
                    ),
                );
            }
            if dropped > 0 {
                if m.allow_drop {
                    soft.push(Violation {
                        kind: ViolationKind::Dropped,
                        hard: false,
                        cost: 1,
                        message: format!("{}: {name}{} 넣지 못함 (선택 조정 필요)", student.id, josa(name, "을", "를")),
                    });
                } else {
                    out.hard(
                        ViolationKind::DropNotAllowed,
                        format!(
                            "{}: {name}{} 넣지 못함 (모든 선택을 넣어야 하는 설정)",
                            student.id,
                            josa(name, "을", "를")
                        ),
                    );
                }
            }
            for &b in &where_[st][i] {
                taken.push((b, c));
            }
        }
        taken.sort_unstable();
        let mut j = 0;
        while j < taken.len() {
            let mut k = j + 1;
            while k < taken.len() && taken[k].0 == taken[j].0 {
                k += 1;
            }
            let mut cs: Vec<usize> = taken[j..k].iter().map(|x| x.1).collect();
            cs.dedup();
            if cs.len() > 1 {
                out.hard(ViolationKind::StudentClash, {
                    let names = m.course_names(&cs);
                    let p = josa(&names, "이", "가");
                    format!("{}: {} 블록에 {names}{p} 겹침", student.id, m.blocks[taken[j].0].id)
                });
            }
            j = k;
        }
    }

    // Extra rules.
    for r in &m.rules {
        match r {
            Rule::Apart(cs) => {
                for (b, block) in m.blocks.iter().enumerate() {
                    let here: Vec<usize> = cs.iter().copied().filter(|&c| per_cb[c][b] > 0).collect();
                    if here.len() > 1 {
                        out.hard(
                            ViolationKind::Apart,
                            format!(
                                "{}: 같은 블록({})에 열면 안 되는 과목",
                                join(here.iter().map(|&c| m.courses[c].id.as_str())),
                                block.id
                            ),
                        );
                    }
                }
            }
            Rule::Rooms { name, courses, rooms } => {
                for (b, block) in m.blocks.iter().enumerate() {
                    let total: u64 = courses.iter().map(|&c| per_cb[c][b]).sum();
                    if total > *rooms as u64 {
                        out.hard(
                            ViolationKind::SpecialRooms,
                            format!(
                                "{} 블록: {name}{} 쓰는 반 {total}개, {name} {rooms}개보다 많음",
                                block.id,
                                josa(name, "을", "를")
                            ),
                        );
                    }
                }
            }
        }
    }

    let hard = out.v.len();
    let cost = soft.iter().map(|v| v.cost).sum();
    let mut violations = out.v;
    violations.extend(soft);
    Ok(Report { violations, hard, cost })
}
