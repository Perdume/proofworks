//! The model as weighted partial MaxSAT, and solver bits back to a [`Plan`].
//!
//! Variables (DIMACS numbering, from 1):
//! - `sec(c, b, k)`: course `c` has more than `k` sections in block `b` (`k < per_block`),
//!   a ladder: `sec(c, b, k + 1) → sec(c, b, k)`;
//! - `take(s, i, b)`: student `s` takes their `i`-th choice in block `b`;
//! - `drop(s, i)`: the `i`-th choice of `s` is left out (only when the model allows it);
//! - `teach(t, c, b)`: teacher `t` teaches a section of `c` in block `b`;
//! - counter variables (totalizers) for the sizes and counts below.
//!
//! Hard clauses: every choice is taken in exactly one allowed block or dropped (a dropped
//! choice is taken nowhere); one course per block per student; a taken course has a section
//! there; `k` sections of a course in a block hold between `min·k` and `max·k` students
//! (so the students split into sections of allowed size); section totals per course; rooms
//! per block; as many teachers as sections, a teacher in at most one section per block, only
//! in the blocks they can come to and within their load; `apart` rules; for a `rooms` rule, its courses' sections in each block
//! within its rooms.
//!
//! Soft clauses: `¬drop(s, i)`, weight 1 each, so the cost of a plan is the number of
//! choices it leaves out, the same number [`crate::check()`] reports.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::model::{Model, Rule};
use crate::plan::{Plan, Section};
use crate::wcnf::Wcnf;

/// Largest formula [`encode()`] builds (literals over all clauses).
pub const MAX_LITERALS: usize = 400_000_000;

/// The model is not valid ([`Model::validate`]) or the formula would be too large.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodeError {
    /// What is wrong, in Korean.
    pub msg: String,
}

impl core::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.msg)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for EncodeError {}

/// Solver bits that do not describe a plan (a hard clause is false).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    /// What is inconsistent.
    pub msg: String,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.msg)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for DecodeError {}

/// Where each decision lives in the formula.
#[derive(Clone, Debug)]
pub struct Decoder {
    num_vars: u32,
    /// `sec[c][p][k]`, `p` over the allowed blocks of course `c`.
    sec: Vec<Vec<Vec<i32>>>,
    /// `take[s][i][p]`, `p` over the allowed blocks of the student's `i`-th course (empty
    /// when the course cannot open).
    take: Vec<Vec<Vec<i32>>>,
    /// `drop[s][i]`, 0 when drops are not allowed.
    drop: Vec<Vec<i32>>,
    /// `teach[c][p]`: (teacher, variable) for every qualified teacher.
    teach: Vec<Vec<Vec<(usize, i32)>>>,
    course_blocks: Vec<Vec<usize>>,
    student_courses: Vec<Vec<usize>>,
}

impl Decoder {
    /// Variables in the formula.
    pub fn num_vars(&self) -> u32 {
        self.num_vars
    }

    fn pos(&self, c: usize, b: usize) -> Option<usize> {
        self.course_blocks.get(c)?.iter().position(|&x| x == b)
    }

    /// `sec(c, b, k)`: course `c` has more than `k` sections in block `b`.
    pub fn sec_var(&self, c: usize, b: usize, k: usize) -> Option<i32> {
        let p = self.pos(c, b)?;
        self.sec[c][p].get(k).copied()
    }

    /// `take(s, i, b)`: student `s` takes their `i`-th choice in block `b`.
    pub fn take_var(&self, s: usize, i: usize, b: usize) -> Option<i32> {
        let c = *self.student_courses.get(s)?.get(i)?;
        let p = self.pos(c, b)?;
        self.take[s][i].get(p).copied()
    }

    /// `drop(s, i)`: the `i`-th choice of `s` is left out.
    pub fn drop_var(&self, s: usize, i: usize) -> Option<i32> {
        let v = *self.drop.get(s)?.get(i)?;
        (v != 0).then_some(v)
    }

    /// `teach(t, c, b)`: teacher `t` teaches a section of `c` in block `b`.
    pub fn teach_var(&self, t: usize, c: usize, b: usize) -> Option<i32> {
        let p = self.pos(c, b)?;
        self.teach[c][p].iter().find(|&&(x, _)| x == t).map(|&(_, v)| v)
    }
}

struct Enc {
    w: Wcnf,
}

impl Enc {
    fn var(&mut self) -> i32 {
        self.w.num_vars += 1;
        self.w.num_vars as i32
    }

    fn hard(&mut self, c: &[i32]) {
        self.w.hard.push(c);
    }

    /// A clause that cannot hold (the model has no plan).
    fn falsum(&mut self) {
        let x = self.var();
        self.hard(&[x]);
        self.hard(&[-x]);
    }

    /// At most one of `lits`: pairwise up to 6 literals, else the sequential (ladder)
    /// encoding.
    fn amo(&mut self, lits: &[i32]) {
        if lits.len() <= 6 {
            for i in 0..lits.len() {
                for j in i + 1..lits.len() {
                    self.hard(&[-lits[i], -lits[j]]);
                }
            }
            return;
        }
        let n = lits.len();
        let s: Vec<i32> = (0..n - 1).map(|_| self.var()).collect();
        for i in 0..n - 1 {
            self.hard(&[-lits[i], s[i]]);
        }
        for i in 1..n - 1 {
            self.hard(&[-s[i - 1], s[i]]);
        }
        for i in 1..n {
            self.hard(&[-lits[i], -s[i - 1]]);
        }
    }

    /// Totalizer over `lits`, outputs capped at `cap` (>= 1): `out[j - 1]` stands for "at
    /// least `j` of `lits`". With `up`, at least `j` true forces `out[j - 1]` (and more than
    /// `cap` true forces `out[cap - 1]`); with `down`, `out[j - 1]` forces at least `j`.
    fn totalizer(&mut self, lits: &[i32], cap: usize, up: bool, down: bool) -> Vec<i32> {
        debug_assert!(cap >= 1 && !lits.is_empty());
        if lits.len() == 1 {
            return vec![lits[0]];
        }
        let mid = lits.len() / 2;
        let a = self.totalizer(&lits[..mid], cap, up, down);
        let b = self.totalizer(&lits[mid..], cap, up, down);
        let n = (a.len() + b.len()).min(cap);
        let r: Vec<i32> = (0..n).map(|_| self.var()).collect();
        let mut c = Vec::with_capacity(3);
        if up {
            for i in 0..=a.len() {
                for j in 0..=b.len() {
                    if i + j == 0 {
                        continue;
                    }
                    c.clear();
                    if i > 0 {
                        c.push(-a[i - 1]);
                    }
                    if j > 0 {
                        c.push(-b[j - 1]);
                    }
                    c.push(r[(i + j).min(n) - 1]);
                    self.w.hard.push(&c);
                }
            }
        }
        if down {
            for i in 0..=a.len() {
                for j in 0..=b.len() {
                    let k = i + j + 1;
                    if k > n {
                        continue;
                    }
                    c.clear();
                    c.push(-r[k - 1]);
                    if i < a.len() {
                        c.push(a[i]);
                    }
                    if j < b.len() {
                        c.push(b[j]);
                    }
                    self.w.hard.push(&c);
                }
            }
        }
        r
    }

    /// At most `k` of `lits`.
    fn at_most(&mut self, lits: &[i32], k: usize) {
        if lits.len() <= k {
            return;
        }
        if k == 0 {
            for &l in lits {
                self.hard(&[-l]);
            }
            return;
        }
        if k == 1 {
            self.amo(lits);
            return;
        }
        let o = self.totalizer(lits, k + 1, true, false);
        self.hard(&[-o[k]]);
    }

    /// At least `k` of `lits`.
    fn at_least(&mut self, lits: &[i32], k: usize) {
        if k == 0 {
            return;
        }
        if lits.len() < k {
            self.falsum();
            return;
        }
        if k == 1 {
            self.hard(lits);
            return;
        }
        let o = self.totalizer(lits, k, false, true);
        self.hard(&[o[k - 1]]);
    }

    fn too_big(&self) -> Result<(), EncodeError> {
        if self.w.hard.num_lits() > MAX_LITERALS {
            return Err(EncodeError {
                msg: format!("식이 너무 큽니다 (리터럴 {MAX_LITERALS}개 초과): 학생이나 블록을 나눠서 푸세요"),
            });
        }
        Ok(())
    }
}

/// Encode the model. Any MaxSAT solver can solve the result; [`decode()`] turns its bits into
/// a [`Plan`].
#[allow(clippy::needless_range_loop)] // thresholds index the ladder by section count
pub fn encode(m: &Model) -> Result<(Wcnf, Decoder), EncodeError> {
    m.validate().map_err(|x| EncodeError { msg: format!("{x}") })?;
    let mut e = Enc { w: Wcnf::default() };
    let nc = m.courses.len();
    let qualified = m.qualified();

    // Sections: a ladder per course and allowed block.
    let mut sec: Vec<Vec<Vec<i32>>> = Vec::with_capacity(nc);
    for c in &m.courses {
        let mut per = Vec::with_capacity(c.blocks.len());
        for _ in &c.blocks {
            let l: Vec<i32> = (0..c.per_block).map(|_| e.var()).collect();
            for k in 1..l.len() {
                e.hard(&[-l[k], l[k - 1]]);
            }
            per.push(l);
        }
        sec.push(per);
    }

    // Students: take and drop variables.
    let mut take: Vec<Vec<Vec<i32>>> = Vec::with_capacity(m.students.len());
    let mut drop: Vec<Vec<i32>> = Vec::with_capacity(m.students.len());
    // takers[c][p]: take variables of every student choosing c, at block position p.
    let mut takers: Vec<Vec<Vec<i32>>> = m.courses.iter().map(|c| vec![Vec::new(); c.blocks.len()]).collect();
    let mut by_block: Vec<Vec<i32>> = vec![Vec::new(); m.blocks.len()];
    for s in &m.students {
        let mut ts = Vec::with_capacity(s.courses.len());
        let mut ds = Vec::with_capacity(s.courses.len());
        for l in by_block.iter_mut() {
            l.clear();
        }
        for &c in &s.courses {
            let course = &m.courses[c];
            let open = course.per_block > 0;
            let t: Vec<i32> = if open { course.blocks.iter().map(|_| e.var()).collect() } else { Vec::new() };
            let d = if m.allow_drop { e.var() } else { 0 };
            // Taken in exactly one allowed block, or dropped (and then taken nowhere).
            let mut alo = t.clone();
            if d != 0 {
                alo.push(d);
            }
            if alo.is_empty() {
                e.falsum();
            } else {
                e.hard(&alo);
            }
            e.amo(&t);
            for (p, &x) in t.iter().enumerate() {
                if d != 0 {
                    e.hard(&[-d, -x]);
                }
                // A taken course has a section in that block.
                e.hard(&[-x, sec[c][p][0]]);
                takers[c][p].push(x);
                by_block[course.blocks[p]].push(x);
            }
            ts.push(t);
            ds.push(d);
        }
        // One course per block.
        for l in &by_block {
            e.amo(l);
        }
        take.push(ts);
        drop.push(ds);
        e.too_big()?;
    }

    // Section sizes: k sections of c in block b hold between min·k and max·k students.
    for (c, course) in m.courses.iter().enumerate() {
        let pb = course.per_block as usize;
        for p in 0..course.blocks.len() {
            let x = &takers[c][p];
            let n = x.len();
            let ladder = sec[c][p].clone();
            // Thresholds needed from the counter.
            let mut cap = 0usize;
            let mut up = false;
            let mut down = false;
            if let Some(mx) = course.max {
                for k in 1..=pb {
                    let thr = mx as usize * k + 1;
                    if thr <= n {
                        cap = cap.max(thr);
                        up = true;
                    }
                }
            }
            for k in 0..pb {
                let thr = course.min as usize * (k + 1);
                if thr <= n && !(thr == 1 && k == 0) {
                    cap = cap.max(thr);
                    down = true;
                }
            }
            let o = if cap > 0 { e.totalizer(x, cap, up, down) } else { Vec::new() };
            if let Some(mx) = course.max {
                for k in 1..=pb {
                    let thr = mx as usize * k + 1;
                    if thr > n {
                        break;
                    }
                    if k < pb {
                        e.hard(&[-o[thr - 1], ladder[k]]);
                    } else {
                        e.hard(&[-o[thr - 1]]);
                    }
                }
            }
            for (k, &l) in ladder.iter().enumerate() {
                let thr = course.min as usize * (k + 1);
                if thr > n {
                    e.hard(&[-l]);
                } else if thr == 1 {
                    // At least one taker: the section is not empty.
                    let mut cl = Vec::with_capacity(n + 1);
                    cl.push(-l);
                    cl.extend_from_slice(x);
                    e.hard(&cl);
                } else {
                    e.hard(&[-l, o[thr - 1]]);
                }
            }
            e.too_big()?;
        }
    }

    // Section totals per course.
    for (c, course) in m.courses.iter().enumerate() {
        let all: Vec<i32> = sec[c].iter().flatten().copied().collect();
        e.at_most(&all, course.max_sections as usize);
        e.at_least(&all, course.min_sections as usize);
    }

    // Rooms.
    for (b, block) in m.blocks.iter().enumerate() {
        if let Some(r) = block.rooms {
            let mut all = Vec::new();
            for (c, course) in m.courses.iter().enumerate() {
                if let Some(p) = course.blocks.iter().position(|&x| x == b) {
                    all.extend_from_slice(&sec[c][p]);
                }
            }
            e.at_most(&all, r as usize);
        }
    }

    // Teachers: as many as sections, at most one section per block each, within their load.
    let mut teach: Vec<Vec<Vec<(usize, i32)>>> = m.courses.iter().map(|c| vec![Vec::new(); c.blocks.len()]).collect();
    let mut by_teacher_block: Vec<Vec<Vec<i32>>> = vec![vec![Vec::new(); m.blocks.len()]; m.teachers.len()];
    let mut by_teacher: Vec<Vec<i32>> = vec![Vec::new(); m.teachers.len()];
    for (c, course) in m.courses.iter().enumerate() {
        if qualified[c].is_empty() || course.per_block == 0 {
            continue;
        }
        let pb = course.per_block as usize;
        for p in 0..course.blocks.len() {
            // the qualified teachers who can come to this block (none: no section here)
            let b = course.blocks[p];
            let w: Vec<(usize, i32)> =
                qualified[c].iter().filter(|&&t| m.teachers[t].blocks.contains(&b)).map(|&t| (t, e.var())).collect();
            if w.is_empty() {
                for &l in &sec[c][p] {
                    e.hard(&[-l]);
                }
                continue;
            }
            let lits: Vec<i32> = w.iter().map(|&(_, v)| v).collect();
            let ladder = sec[c][p].clone();
            let cap = lits.len().min(pb + 1);
            let o = e.totalizer(&lits, cap, true, true);
            for (k, &l) in ladder.iter().enumerate() {
                if k < o.len() {
                    e.hard(&[-l, o[k]]);
                    e.hard(&[-o[k], l]);
                } else {
                    e.hard(&[-l]);
                }
            }
            if o.len() > pb {
                e.hard(&[-o[pb]]);
            }
            for &(t, v) in &w {
                by_teacher_block[t][course.blocks[p]].push(v);
                by_teacher[t].push(v);
            }
            teach[c][p] = w;
        }
        e.too_big()?;
    }
    for (t, teacher) in m.teachers.iter().enumerate() {
        for l in &by_teacher_block[t] {
            e.amo(l);
        }
        if let Some(mx) = teacher.max {
            e.at_most(&by_teacher[t], mx as usize);
        }
    }

    // Extra rules.
    for r in &m.rules {
        match r {
            Rule::Apart(cs) => {
                for b in 0..m.blocks.len() {
                    let mut l = Vec::new();
                    for &c in cs {
                        if let Some(p) = m.courses[c].blocks.iter().position(|&x| x == b) {
                            if let Some(&v) = sec[c][p].first() {
                                l.push(v);
                            }
                        }
                    }
                    e.amo(&l);
                }
            }
            Rule::Rooms { courses, rooms, .. } => {
                // the sections of these courses in each block, at most the rooms
                for b in 0..m.blocks.len() {
                    let mut all = Vec::new();
                    for &c in courses {
                        if let Some(p) = m.courses[c].blocks.iter().position(|&x| x == b) {
                            all.extend_from_slice(&sec[c][p]);
                        }
                    }
                    e.at_most(&all, *rooms as usize);
                }
            }
        }
    }
    e.too_big()?;

    // Each dropped choice costs 1.
    for ds in &drop {
        for &d in ds {
            if d != 0 {
                e.w.soft.push(&[-d]);
                e.w.weights.push(1);
            }
        }
    }

    let dec = Decoder {
        num_vars: e.w.num_vars,
        sec,
        take,
        drop,
        teach,
        course_blocks: m.courses.iter().map(|c| c.blocks.clone()).collect(),
        student_courses: m.students.iter().map(|s| s.courses.clone()).collect(),
    };
    Ok((e.w, dec))
}

fn bit(bits: &[bool], v: i32) -> bool {
    bits.get(v as usize - 1).copied().unwrap_or(false)
}

/// Turn solver bits (`bits[v - 1]` = value of variable `v`) into a plan. Students of a
/// course in one block are split into its sections in the model's order, sizes as even as
/// possible; the qualified teachers chosen for that block take the sections in teacher order.
pub fn decode(dec: &Decoder, bits: &[bool]) -> Result<Plan, DecodeError> {
    let fail = |msg: String| Err(DecodeError { msg });
    // Section counts.
    let mut count: Vec<Vec<usize>> = Vec::with_capacity(dec.sec.len());
    for (c, per) in dec.sec.iter().enumerate() {
        let mut row = Vec::with_capacity(per.len());
        for (p, ladder) in per.iter().enumerate() {
            let k = ladder.iter().take_while(|&&v| bit(bits, v)).count();
            if ladder[k..].iter().any(|&v| bit(bits, v)) {
                return fail(format!("과목 {c} 블록 {}: 반 수 사다리가 끊김", dec.course_blocks[c][p]));
            }
            row.push(k);
        }
        count.push(row);
    }
    // Students.
    let mut members: Vec<Vec<Vec<usize>>> = dec.sec.iter().map(|per| vec![Vec::new(); per.len()]).collect();
    let mut dropped = Vec::new();
    for (s, choices) in dec.take.iter().enumerate() {
        for (i, t) in choices.iter().enumerate() {
            let c = dec.student_courses[s][i];
            let on: Vec<usize> = (0..t.len()).filter(|&p| bit(bits, t[p])).collect();
            let d = dec.drop[s][i] != 0 && bit(bits, dec.drop[s][i]);
            match (on.len(), d) {
                (0, true) => dropped.push((s, c)),
                (1, false) => members[c][on[0]].push(s),
                (0, false) => return fail(format!("학생 {s}의 {i}번째 선택이 어디에도 없음")),
                _ => return fail(format!("학생 {s}의 {i}번째 선택이 두 곳 이상")),
            }
        }
    }
    // Sections, by block then course.
    let nblocks = dec.course_blocks.iter().flatten().copied().max().map_or(0, |b| b + 1);
    let mut sections = Vec::new();
    for b in 0..nblocks {
        for c in 0..dec.sec.len() {
            let Some(p) = dec.course_blocks[c].iter().position(|&x| x == b) else { continue };
            let k = count[c][p];
            let who = &members[c][p];
            if k == 0 {
                if !who.is_empty() {
                    return fail(format!("과목 {c} 블록 {b}: 반이 없는데 학생이 있음"));
                }
                continue;
            }
            let teachers: Vec<usize> =
                dec.teach[c][p].iter().filter(|&&(_, v)| bit(bits, v)).map(|&(t, _)| t).collect();
            if !dec.teach[c][p].is_empty() && teachers.len() != k {
                return fail(format!("과목 {c} 블록 {b}: 반 {k}개에 교사 {}명", teachers.len()));
            }
            let (q, r) = (who.len() / k, who.len() % k);
            let mut at = 0;
            for j in 0..k {
                let size = q + usize::from(j < r);
                sections.push(Section {
                    course: c,
                    block: b,
                    teacher: teachers.get(j).copied(),
                    students: who[at..at + size].to_vec(),
                });
                at += size;
            }
        }
    }
    Ok(Plan { sections, dropped })
}
