//! Why each left-out choice is left out, worded for the talk with the student (선택 조정
//! 상담), and what could change: a seat the plan already has, a move of another course
//! that makes room, or courses with seats in the student's free blocks. A free block where
//! the course could open a section but the special rooms it needs are all in use, none of
//! its teachers comes (a part-time teacher's other days) or they all teach another section
//! then says so.

use blockmodel::{Model, Plan, Rule};

/// Moving one of the student's other courses to make room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    /// The course to move.
    pub course: usize,
    /// From this block (where the left-out course has a seat)...
    pub from: usize,
    /// ...to this block (free for the student, with a seat in `course`).
    pub to: usize,
}

/// One left-out choice explained.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why {
    /// Student index.
    pub student: usize,
    /// Course index.
    pub course: usize,
    /// One line on why it does not fit.
    pub reason: String,
    /// A block where the plan has a seat and the student is free: the choice fits as is.
    pub fits: Option<usize>,
    /// Moves of another course that make room (at most 3).
    pub moves: Vec<Move>,
    /// Blocks where the student has no class.
    pub free_blocks: Vec<usize>,
    /// Courses the student did not choose with a seat in a free block: (course, block,
    /// seats left, `None` when the section has no size limit); most seats first, at most 8.
    pub instead: Vec<(usize, usize, Option<u32>)>,
}

/// Students and sections of each course in each block, as the plan has them.
pub struct Load {
    /// `n[c][b]`: students of course `c` in block `b`.
    pub n: Vec<Vec<u32>>,
    /// `k[c][b]`: sections of course `c` in block `b`.
    pub k: Vec<Vec<u32>>,
    /// `at[s][b]`: the course student `s` takes in block `b` (the first, if several).
    pub at: Vec<Vec<Option<usize>>>,
}

impl Load {
    /// Count the plan.
    pub fn new(m: &Model, plan: &Plan) -> Load {
        let (nc, nb) = (m.courses.len(), m.blocks.len());
        let mut n = vec![vec![0u32; nb]; nc];
        let mut k = vec![vec![0u32; nb]; nc];
        let mut at = vec![vec![None; nb]; m.students.len()];
        for sec in &plan.sections {
            if sec.course >= nc || sec.block >= nb {
                continue;
            }
            k[sec.course][sec.block] += 1;
            for &s in &sec.students {
                if s < m.students.len() {
                    n[sec.course][sec.block] += 1;
                    at[s][sec.block].get_or_insert(sec.course);
                }
            }
        }
        Load { n, k, at }
    }

    /// Seats left in course `c`'s sections in block `b` (`None`: no size limit).
    pub fn seats(&self, m: &Model, c: usize, b: usize) -> Option<u32> {
        m.courses[c].max.map(|mx| (self.k[c][b] * mx).saturating_sub(self.n[c][b]))
    }

    fn has_seat(&self, m: &Model, c: usize, b: usize) -> bool {
        self.k[c][b] > 0 && self.seats(m, c, b).is_none_or(|x| x > 0)
    }

    /// Whether one student can leave course `c` in block `b` without a section falling
    /// under its smallest size.
    fn can_leave(&self, m: &Model, c: usize, b: usize) -> bool {
        self.n[c][b] > self.k[c][b] * m.courses[c].min
    }
}

/// Every left-out choice of `plan`, explained.
pub fn explain(m: &Model, plan: &Plan) -> Vec<Why> {
    let load = Load::new(m, plan);
    let chosen = m.chosen_counts();
    let nb = m.blocks.len();
    let qualified = m.qualified();
    // the blocks each teacher teaches a section in
    let mut busy = vec![vec![false; nb]; m.teachers.len()];
    for sec in &plan.sections {
        if let Some(t) = sec.teacher.filter(|&t| t < m.teachers.len() && sec.block < nb) {
            busy[t][sec.block] = true;
        }
    }
    let block = |b: usize| m.blocks[b].id.as_str();
    let course = |c: usize| m.courses[c].id.as_str();
    let mut out = Vec::with_capacity(plan.dropped.len());
    for &(s, c) in &plan.dropped {
        if s >= m.students.len() || c >= m.courses.len() {
            continue;
        }
        let at = &load.at[s];
        let free_blocks: Vec<usize> = (0..nb).filter(|&b| at[b].is_none()).collect();
        let open: Vec<usize> = (0..nb).filter(|&b| load.k[c][b] > 0).collect();
        // free blocks without a section of the course whose special rooms are all in use
        let mut labs = Vec::new();
        for r in &m.rules {
            let Rule::Rooms { name, courses, rooms } = r else { continue };
            if !courses.contains(&c) {
                continue;
            }
            let full: Vec<&str> = free_blocks
                .iter()
                .copied()
                .filter(|&b| m.courses[c].blocks.contains(&b) && load.k[c][b] == 0)
                .filter(|&b| courses.iter().map(|&x| load.k[x][b]).sum::<u32>() >= *rooms)
                .map(block)
                .collect();
            if !full.is_empty() {
                labs.push(format!("{} 블록은 {name} {rooms}개 모두 사용 중", full.join(", ")));
            }
        }
        // free blocks without a section of the course that none of its teachers comes to,
        // and those where all who come teach another section
        let q = &qualified[c];
        if !q.is_empty() {
            let shut: Vec<usize> = free_blocks
                .iter()
                .copied()
                .filter(|&b| m.courses[c].blocks.contains(&b) && load.k[c][b] == 0)
                .collect();
            let comes = |b: usize| q.iter().copied().filter(move |&t| m.teachers[t].blocks.contains(&b));
            let away: Vec<&str> = shut.iter().copied().filter(|&b| comes(b).next().is_none()).map(block).collect();
            if !away.is_empty() {
                labs.push(format!("{} 블록엔 이 과목 교사가 오지 않음", away.join(", ")));
            }
            let taken: Vec<&str> = shut
                .iter()
                .copied()
                .filter(|&b| comes(b).next().is_some() && comes(b).all(|t| busy[t][b]))
                .map(block)
                .collect();
            if !taken.is_empty() {
                labs.push(format!("{} 블록은 이 과목 교사가 모두 다른 반 수업 중", taken.join(", ")));
            }
        }
        let mut fits = None;
        let mut moves = Vec::new();
        let reason = if open.is_empty() {
            let cm = &m.courses[c];
            if cm.max_sections == 0 {
                String::from("반을 열지 않게 되어 있어요 (반 수 0)")
            } else if chosen[c] < cm.min {
                format!("반이 열리지 않았어요: 고른 학생이 {}명뿐이라 반의 최소 인원 {}명이 안 돼요", chosen[c], cm.min)
            } else if labs.is_empty() {
                format!(
                    "반이 열리지 않았어요: 고른 학생 {}명의 반을 여는 것보다 열지 않는 편성이 조정이 적었어요",
                    chosen[c]
                )
            } else {
                format!(
                    "반이 열리지 않았어요: 고른 학생 {}명의 반을 여는 것보다 열지 않는 편성이 조정이 적었어요 ({})",
                    chosen[c],
                    labs.join(", ")
                )
            }
        } else {
            let mut parts = Vec::new();
            for &b in &open {
                match at[b] {
                    Some(other) => {
                        parts.push(format!("{} 블록은 {} 수업", block(b), course(other)));
                        if load.has_seat(m, c, b) && load.can_leave(m, other, b) && moves.len() < 3 {
                            if let Some(to) = free_blocks.iter().copied().find(|&t| load.has_seat(m, other, t)) {
                                moves.push(Move { course: other, from: b, to });
                            }
                        }
                    }
                    None if load.has_seat(m, c, b) => {
                        parts.push(format!("{} 블록에 자리가 있음", block(b)));
                        fits.get_or_insert(b);
                    }
                    None => {
                        let cap = load.k[c][b] * m.courses[c].max.unwrap_or(0);
                        parts.push(format!("{} 블록 반은 다 참 ({}/{}명)", block(b), load.n[c][b], cap));
                    }
                }
            }
            parts.extend(labs);
            parts.join(", ")
        };
        let mut instead: Vec<(usize, usize, Option<u32>)> = Vec::new();
        let mine = &m.students[s].courses;
        for &b in &free_blocks {
            for c2 in 0..m.courses.len() {
                if c2 != c && !mine.contains(&c2) && load.has_seat(m, c2, b) {
                    instead.push((c2, b, load.seats(m, c2, b)));
                }
            }
        }
        instead.sort_by(|x, y| {
            let key = |v: &Option<u32>| v.map_or(u64::MAX, u64::from);
            key(&y.2).cmp(&key(&x.2)).then(x.0.cmp(&y.0)).then(x.1.cmp(&y.1))
        });
        instead.truncate(8);
        out.push(Why { student: s, course: c, reason, fits, moves, free_blocks, instead });
    }
    out
}

/// What to do about it, in one line ("화학을 D 블록으로 옮기면 A 블록에 넣을 수 있어요").
pub fn advice(m: &Model, w: &Why) -> String {
    let block = |b: usize| m.blocks[b].id.as_str();
    let course = |c: usize| m.courses[c].id.as_str();
    if let Some(b) = w.fits {
        return format!("{} 블록에 바로 넣을 수 있어요", block(b));
    }
    if let Some(mv) = w.moves.first() {
        return format!(
            "{}{} {} 블록으로 옮기면 {} 블록에 넣을 수 있어요",
            course(mv.course),
            crate::josa(course(mv.course), "을", "를"),
            block(mv.to),
            block(mv.from)
        );
    }
    if w.instead.is_empty() {
        return String::from("빈 블록에 자리가 있는 다른 과목이 없어요");
    }
    let list: Vec<String> = w
        .instead
        .iter()
        .take(4)
        .map(|&(c, b, seats)| match seats {
            Some(x) => format!("{}({} 블록, {}자리)", course(c), block(b), x),
            None => format!("{}({} 블록)", course(c), block(b)),
        })
        .collect();
    format!("대신 들을 수 있는 과목: {}", list.join(", "))
}
