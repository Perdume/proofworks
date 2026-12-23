#![allow(dead_code)] // each test file uses a different part
#![allow(clippy::needless_range_loop, clippy::type_complexity)] // brute force indexes tables

//! Shared test helpers: a seeded random model generator, brute force over every plan, the
//! workspace MaxSAT solver (satkit, a dev-dependency only) and plans pinned into the
//! encoding.

use std::time::{Duration, Instant};

use blockmodel::json::{self, Value};
use blockmodel::{Decoder, Model, Plan, Section, Wcnf};
use satkit::maxsat::{self, Hooks, MaxSatResult, Options};

/// `make verify-full` sets BLOCKMODEL_FULL: more random cases, longer solver limits.
pub fn full() -> bool {
    std::env::var_os("BLOCKMODEL_FULL").is_some()
}

/// `n` cases, or ten times as many under `make verify-full`.
pub fn cases(n: u64) -> u64 {
    if full() { n * 10 } else { n }
}

/// xorshift64*: small, seeded, reproducible.
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
    /// `k` distinct values from `0..n`, increasing.
    pub fn subset(&mut self, n: usize, k: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..n).collect();
        for i in 0..k.min(n) {
            let j = i + self.below((n - i) as u64) as usize;
            all.swap(i, j);
        }
        let mut out = all[..k.min(n)].to_vec();
        out.sort_unstable();
        out
    }
}

/// Shape of the random models.
#[derive(Clone, Copy)]
pub struct Shape {
    pub blocks: (u64, u64),
    pub courses: (u64, u64),
    pub students: (u64, u64),
    pub choices: (u64, u64),
    pub teachers: (u64, u64),
    /// Largest number of per-student placements multiplied over students (brute force
    /// size); 0 = any.
    pub max_combos: u64,
}

pub const SMALL: Shape =
    Shape { blocks: (1, 3), courses: (1, 4), students: (1, 4), choices: (1, 3), teachers: (0, 3), max_combos: 40_000 };
pub const MEDIUM: Shape =
    Shape { blocks: (3, 6), courses: (4, 10), students: (8, 40), choices: (2, 5), teachers: (0, 8), max_combos: 0 };

/// (name, popularity in percent, track: 0 any, 1 science, 2 social)
const COURSES: &[(&str, u64, u8)] = &[
    ("물리학", 30, 1),
    ("화학", 40, 1),
    ("생명과학", 50, 1),
    ("지구과학", 35, 1),
    ("기하", 25, 1),
    ("인공지능 수학", 10, 1),
    ("경제", 25, 2),
    ("정치", 20, 2),
    ("법과 사회", 15, 2),
    ("사회와 문화", 50, 2),
    ("세계사", 20, 2),
    ("한국지리 탐구", 15, 2),
    ("윤리와 사상", 15, 2),
    ("경제 수학", 10, 0),
    ("문학과 영상", 15, 0),
    ("영미 문학 읽기", 15, 0),
    ("일본어", 25, 0),
    ("중국어", 25, 0),
    ("프로그래밍", 15, 0),
    ("미술 창작", 10, 0),
];

/// A made-up school year: `students` students (classes of 30, half leaning to science,
/// half to social studies) each choosing `choices` of 20 electives by popularity, `blocks`
/// blocks of 10 rooms, sections of 5 to 28, two teachers (at most 4 sections each) for the
/// ten most popular courses and one for the rest, some of whom teach two courses.
pub fn school(seed: u64, students: usize, blocks: usize, choices: usize) -> Model {
    let mut rng = Rng::new(seed);
    let block_ids: Vec<Value> = (0..blocks)
        .map(|b| json::obj([("id", json::s(&((b'A' + b as u8) as char).to_string())), ("rooms", json::int(10))]))
        .collect();
    let mut list = Vec::new();
    for s in 0..students {
        let track = if s % 8 < 4 { 1 } else { 2 }; // half science, half social
        let mut picked: Vec<usize> = Vec::new();
        while picked.len() < choices {
            let w: Vec<u64> = COURSES
                .iter()
                .enumerate()
                .map(|(c, &(_, p, t))| {
                    if picked.contains(&c) {
                        0
                    } else if t == 0 || t == track {
                        p * 2
                    } else {
                        p / 2
                    }
                })
                .collect();
            let total: u64 = w.iter().sum();
            let mut r = rng.below(total);
            let mut c = 0;
            while r >= w[c] {
                r -= w[c];
                c += 1;
            }
            picked.push(c);
        }
        list.push(json::obj([
            ("id", json::s(&format!("2{:02}{:02}", s / 30 + 1, s % 30 + 1))),
            ("courses", Value::Arr(picked.iter().map(|&c| json::s(COURSES[c].0)).collect())),
        ]));
    }
    let courses: Vec<Value> = COURSES
        .iter()
        .map(|&(n, _, _)| json::obj([("id", json::s(n)), ("min", json::int(5)), ("max", json::int(28))]))
        .collect();
    // Two teachers for each of the ten most popular courses, one for the rest; some teach two.
    let mut teachers = Vec::new();
    let mut order: Vec<usize> = (0..COURSES.len()).collect();
    order.sort_by_key(|&c| std::cmp::Reverse(COURSES[c].1));
    for (rank, &c) in order.iter().enumerate() {
        let n = if rank < 10 { 2 } else { 1 };
        for k in 0..n {
            let mut cs = vec![json::s(COURSES[c].0)];
            if rank >= 10 && rank % 2 == 0 {
                cs.push(json::s(COURSES[order[rank + 1]].0));
            }
            teachers.push(json::obj([
                ("id", json::s(&format!("{}{}", COURSES[c].0, k + 1))),
                ("courses", Value::Arr(cs)),
                ("max", json::int(4)),
            ]));
        }
    }
    let v = json::obj([
        ("blocks", Value::Arr(block_ids)),
        ("courses", Value::Arr(courses)),
        ("teachers", Value::Arr(teachers)),
        ("students", Value::Arr(list)),
    ]);
    Model::from_value(&v).unwrap()
}

fn s(x: &str) -> Value {
    json::s(x)
}

fn int(n: u64) -> Value {
    json::int(n)
}

/// A random valid model of the given shape, built as JSON (so every syntax and default
/// of the reader is exercised): kinds, rooms, explicit block lists, section sizes and
/// counts, teachers with loads, apart rules, drops allowed or not.
pub fn random_model(rng: &mut Rng, shape: Shape) -> Model {
    loop {
        let nb = rng.range(shape.blocks.0, shape.blocks.1) as usize;
        let nc = rng.range(shape.courses.0, shape.courses.1) as usize;
        let ns = rng.range(shape.students.0, shape.students.1) as usize;
        let nt = rng.range(shape.teachers.0, shape.teachers.1) as usize;
        let kinds: Vec<&str> = if nb >= 2 && rng.chance(1, 4) { vec!["2", "3"] } else { vec![""] };
        let mut block_kind = Vec::with_capacity(nb);
        let mut blocks = Vec::with_capacity(nb);
        for b in 0..nb {
            let kind = if b < kinds.len() { kinds[b] } else { kinds[rng.below(kinds.len() as u64) as usize] };
            block_kind.push(kind);
            let id = format!("{}", (b'A' + b as u8) as char);
            let rooms = rng.chance(1, 3).then(|| rng.range(1, 3));
            if kind.is_empty() && rooms.is_none() && rng.chance(1, 2) {
                blocks.push(s(&id));
            } else {
                let mut o = vec![(String::from("id"), s(&id))];
                if !kind.is_empty() {
                    o.push((String::from("kind"), s(kind)));
                }
                if let Some(r) = rooms {
                    o.push((String::from("rooms"), int(r)));
                }
                blocks.push(Value::Obj(o));
            }
        }
        let mut courses = Vec::with_capacity(nc);
        for c in 0..nc {
            let id = format!("과목{c}");
            let kind = kinds[rng.below(kinds.len() as u64) as usize];
            let same: Vec<usize> = (0..nb).filter(|&b| block_kind[b] == kind).collect();
            let mut o = vec![(String::from("id"), s(&id))];
            if !kind.is_empty() {
                o.push((String::from("kind"), s(kind)));
            }
            if !same.is_empty() && rng.chance(1, 3) {
                let k = rng.range(1, same.len() as u64) as usize;
                let pick = rng.subset(same.len(), k);
                o.push((
                    String::from("blocks"),
                    Value::Arr(pick.iter().map(|&i| s(&format!("{}", (b'A' + same[i] as u8) as char))).collect()),
                ));
            }
            let min = if rng.chance(1, 4) { 2 } else { 1 };
            if min != 1 || rng.chance(1, 3) {
                o.push((String::from("min"), int(min)));
            }
            if rng.chance(1, 2) {
                o.push((String::from("max"), int(rng.range(min, 3))));
            }
            match rng.below(5) {
                0 => o.push((String::from("sections"), int(rng.range(0, 2)))),
                1 => {
                    let lo = rng.range(0, 1);
                    o.push((String::from("sections"), json::obj([("min", int(lo)), ("max", int(rng.range(lo, 3)))])));
                }
                _ => {}
            }
            if rng.chance(1, 4) {
                o.push((String::from("per_block"), int(rng.range(1, 2))));
            }
            if o.len() == 1 && rng.chance(1, 2) {
                courses.push(s(&id));
            } else {
                courses.push(Value::Obj(o));
            }
        }
        let mut teachers = Vec::with_capacity(nt);
        for t in 0..nt {
            let k = rng.range(1, 2.min(nc as u64)) as usize;
            let cs = rng.subset(nc, k);
            let mut o = vec![
                (String::from("id"), s(&format!("교사{t}"))),
                (String::from("courses"), Value::Arr(cs.iter().map(|&c| s(&format!("과목{c}"))).collect())),
            ];
            if rng.chance(1, 3) {
                o.push((String::from("max"), int(rng.range(1, 3))));
            }
            // a part-time teacher who comes on some blocks' days only
            if nb >= 2 && rng.chance(1, 3) {
                let k = rng.range(1, nb as u64 - 1) as usize;
                let pick = rng.subset(nb, k);
                o.push((
                    String::from("blocks"),
                    Value::Arr(pick.iter().map(|&b| s(&format!("{}", (b'A' + b as u8) as char))).collect()),
                ));
            }
            teachers.push(Value::Obj(o));
        }
        let mut students = Vec::with_capacity(ns);
        for i in 0..ns {
            let k = (rng.range(shape.choices.0, shape.choices.1) as usize).min(nc);
            let mut cs = rng.subset(nc, k);
            // Not always in course order.
            if rng.chance(1, 2) {
                cs.reverse();
            }
            students.push(json::obj([
                ("id", s(&format!("{}", 10101 + i))),
                ("courses", Value::Arr(cs.iter().map(|&c| s(&format!("과목{c}"))).collect())),
            ]));
        }
        let mut doc = vec![
            (String::from("blocks"), Value::Arr(blocks)),
            (String::from("courses"), Value::Arr(courses)),
            (String::from("students"), Value::Arr(students)),
        ];
        if nt > 0 || rng.chance(1, 2) {
            doc.push((String::from("teachers"), Value::Arr(teachers)));
        }
        let mut rules = Vec::new();
        if nc >= 2 && rng.chance(1, 4) {
            let pair = rng.subset(nc, 2);
            rules.push(json::obj([
                ("type", s("apart")),
                ("courses", Value::Arr(pair.iter().map(|&c| s(&format!("과목{c}"))).collect())),
            ]));
        }
        // special rooms a few courses share (a lab), sometimes without a name
        if rng.chance(1, 4) {
            let k = rng.range(1, 3.min(nc as u64)) as usize;
            let cs = rng.subset(nc, k);
            let mut o = vec![
                (String::from("type"), s("rooms")),
                (String::from("rooms"), int(rng.range(1, 2))),
                (String::from("courses"), Value::Arr(cs.iter().map(|&c| s(&format!("과목{c}"))).collect())),
            ];
            if rng.chance(1, 2) {
                o.push((String::from("name"), s("과학실")));
            }
            rules.push(Value::Obj(o));
        }
        if !rules.is_empty() {
            doc.push((String::from("rules"), Value::Arr(rules)));
        }
        match rng.below(5) {
            0 => doc.push((String::from("allow_drop"), Value::Bool(false))),
            1 => doc.push((String::from("allow_drop"), Value::Bool(true))),
            _ => {}
        }
        let text = json::to_string(&Value::Obj(doc));
        let Ok(m) = Model::from_json(&text) else { continue };
        if shape.max_combos > 0 {
            let mut combos = 1u64;
            for st in &m.students {
                for &c in &st.courses {
                    let d = m.courses[c].blocks.len() as u64 + 1;
                    combos = combos.saturating_mul(d);
                }
            }
            if combos > shape.max_combos {
                continue;
            }
        }
        return m;
    }
}

/// Every placement of one student's choices: a block per choice (`None` = left out), no
/// two in one block. Fewest left out first.
fn student_options(m: &Model, st: &blockmodel::Student) -> Vec<(Vec<Option<usize>>, u64)> {
    let mut out = Vec::new();
    let mut cur = Vec::with_capacity(st.courses.len());
    fn rec(
        m: &Model,
        st: &blockmodel::Student,
        i: usize,
        cur: &mut Vec<Option<usize>>,
        out: &mut Vec<(Vec<Option<usize>>, u64)>,
    ) {
        if i == st.courses.len() {
            let drops = cur.iter().filter(|x| x.is_none()).count() as u64;
            out.push((cur.clone(), drops));
            return;
        }
        let course = &m.courses[st.courses[i]];
        if course.per_block > 0 {
            for &b in &course.blocks {
                if cur.contains(&Some(b)) {
                    continue;
                }
                cur.push(Some(b));
                rec(m, st, i + 1, cur, out);
                cur.pop();
            }
        }
        if m.allow_drop {
            cur.push(None);
            rec(m, st, i + 1, cur, out);
            cur.pop();
        }
    }
    rec(m, st, 0, &mut cur, &mut out);
    out.sort_by_key(|x| x.1);
    out
}

/// Can sections be opened for these taker counts (`n[c][b]`)? Tries every section count
/// per course and block, then every teacher assignment.
pub fn sections_ok(m: &Model, n: &[Vec<u32>]) -> bool {
    let nb = m.blocks.len();
    // (course, block, lo, hi) for every pair that may hold sections.
    let mut cells = Vec::new();
    for (c, course) in m.courses.iter().enumerate() {
        for b in 0..nb {
            let k = n[c][b];
            if k == 0 {
                continue;
            }
            if !course.blocks.contains(&b) {
                return false;
            }
            let lo = match course.max {
                Some(mx) => k.div_ceil(mx),
                None => 1,
            };
            let hi = course.per_block.min(k / course.min);
            if lo > hi {
                return false;
            }
            cells.push((c, b, lo, hi));
        }
    }
    let mut ks = vec![vec![0u32; nb]; m.courses.len()];
    choose_counts(m, &cells, 0, &mut ks)
}

fn choose_counts(m: &Model, cells: &[(usize, usize, u32, u32)], i: usize, ks: &mut Vec<Vec<u32>>) -> bool {
    if i == cells.len() {
        return counts_ok(m, ks);
    }
    let (c, b, lo, hi) = cells[i];
    for k in lo..=hi {
        ks[c][b] = k;
        if choose_counts(m, cells, i + 1, ks) {
            return true;
        }
    }
    ks[c][b] = 0;
    false
}

fn counts_ok(m: &Model, ks: &[Vec<u32>]) -> bool {
    let nb = m.blocks.len();
    for (c, course) in m.courses.iter().enumerate() {
        let total: u32 = ks[c].iter().sum();
        if total < course.min_sections || total > course.max_sections {
            return false;
        }
    }
    for (b, block) in m.blocks.iter().enumerate() {
        if let Some(r) = block.rooms {
            let total: u32 = (0..m.courses.len()).map(|c| ks[c][b]).sum();
            if total > r {
                return false;
            }
        }
    }
    for r in &m.rules {
        match r {
            blockmodel::Rule::Apart(cs) => {
                for b in 0..nb {
                    if cs.iter().filter(|&&c| ks[c][b] > 0).count() > 1 {
                        return false;
                    }
                }
            }
            blockmodel::Rule::Rooms { courses, rooms, .. } => {
                for b in 0..nb {
                    if courses.iter().map(|&c| ks[c][b]).sum::<u32>() > *rooms {
                        return false;
                    }
                }
            }
        }
    }
    // Teacher slots: (course, block) once per section, for courses with teachers.
    let q = m.qualified();
    let mut slots = Vec::new();
    for c in 0..m.courses.len() {
        if q[c].is_empty() {
            continue;
        }
        for b in 0..nb {
            for _ in 0..ks[c][b] {
                slots.push((c, b));
            }
        }
    }
    let mut busy = vec![vec![false; nb]; m.teachers.len()];
    let mut load = vec![0u32; m.teachers.len()];
    assign_teachers(m, &q, &slots, 0, usize::MAX, &mut busy, &mut load)
}

fn assign_teachers(
    m: &Model,
    q: &[Vec<usize>],
    slots: &[(usize, usize)],
    i: usize,
    prev: usize,
    busy: &mut Vec<Vec<bool>>,
    load: &mut Vec<u32>,
) -> bool {
    if i == slots.len() {
        return true;
    }
    let (c, b) = slots[i];
    // Sections of one course and block are interchangeable: teachers in increasing order.
    let same = i > 0 && slots[i - 1] == (c, b);
    for &t in &q[c] {
        if same && t <= prev {
            continue;
        }
        if busy[t][b] || !m.teachers[t].blocks.contains(&b) || m.teachers[t].max.is_some_and(|mx| load[t] >= mx) {
            continue;
        }
        busy[t][b] = true;
        load[t] += 1;
        let ok = assign_teachers(m, q, slots, i + 1, t, busy, load);
        busy[t][b] = false;
        load[t] -= 1;
        if ok {
            return true;
        }
    }
    false
}

/// The fewest choices any plan leaves out, or `None` when there is no plan: every
/// placement of every student, then [`sections_ok`].
pub fn brute(m: &Model) -> Option<u64> {
    let opts: Vec<Vec<(Vec<Option<usize>>, u64)>> = m.students.iter().map(|st| student_options(m, st)).collect();
    if opts.iter().any(|o| o.is_empty()) {
        return None;
    }
    let mut n = vec![vec![0u32; m.blocks.len()]; m.courses.len()];
    let mut best: Option<u64> = None;
    fn dfs(
        m: &Model,
        opts: &[Vec<(Vec<Option<usize>>, u64)>],
        s: usize,
        drops: u64,
        n: &mut Vec<Vec<u32>>,
        best: &mut Option<u64>,
    ) {
        if best.is_some_and(|b| drops >= b) {
            return;
        }
        if s == opts.len() {
            if sections_ok(m, n) {
                *best = Some(drops);
            }
            return;
        }
        for (place, d) in &opts[s] {
            for (i, &b) in place.iter().enumerate() {
                if let Some(b) = b {
                    n[m.students[s].courses[i]][b] += 1;
                }
            }
            dfs(m, opts, s + 1, drops + d, n, best);
            for (i, &b) in place.iter().enumerate() {
                if let Some(b) = b {
                    n[m.students[s].courses[i]][b] -= 1;
                }
            }
        }
    }
    dfs(m, &opts, 0, 0, &mut n, &mut best);
    best
}

pub fn to_satkit(w: &Wcnf, extra: &[Vec<i32>]) -> satkit::Wcnf {
    let mut s = satkit::Wcnf::new();
    for c in w.hard.iter() {
        s.add_hard(&satkit::lits(c));
    }
    for c in extra {
        s.add_hard(&satkit::lits(c));
    }
    for (wt, c) in w.soft_iter() {
        s.add_soft(&satkit::lits(c), wt);
    }
    s
}

/// Solve with satkit's MaxSAT; `limit` stops the search (anytime result).
pub fn solve(w: &Wcnf, extra: &[Vec<i32>], limit: Option<Duration>) -> MaxSatResult {
    let s = to_satkit(w, extra);
    let start = Instant::now();
    let mut stop = move || limit.is_some_and(|l| start.elapsed() > l);
    let mut hooks = Hooks { terminate: Some(&mut stop), improved: None };
    maxsat::solve(&s, &Options::default(), &mut hooks)
}

/// A random plan, valid or not, built the way [`blockmodel::decode`] builds one (students of
/// a course in a block split evenly over its sections, teachers in order), with the unit
/// clauses that pin the encoding to it. Each choice goes to a random allowed block, is
/// dropped, is left nowhere or (rarely) sits in two blocks; section counts and teacher sets
/// are random around what the takers need.
pub fn random_plan(rng: &mut Rng, m: &Model, dec: &Decoder) -> (Plan, Vec<Vec<i32>>) {
    let nb = m.blocks.len();
    let nc = m.courses.len();
    let q = m.qualified();
    let mut pins = Vec::new();
    // First pick where each choice goes: one block, two blocks, nowhere, or dropped.
    let mut wanted: Vec<Vec<(Vec<usize>, bool)>> = Vec::new();
    let mut takers = vec![vec![Vec::new(); nb]; nc];
    for (si, st) in m.students.iter().enumerate() {
        let mut row = Vec::new();
        for &c in &st.courses {
            let course = &m.courses[c];
            let open = course.per_block > 0 && !course.blocks.is_empty();
            let mut at: Vec<usize> = Vec::new();
            let mut drop = false;
            match rng.below(12) {
                0 if m.allow_drop => drop = true,
                1 => {}
                2 if open && course.blocks.len() >= 2 => {
                    let two = rng.subset(course.blocks.len(), 2);
                    at = two.iter().map(|&p| course.blocks[p]).collect();
                }
                _ if open => at.push(course.blocks[rng.below(course.blocks.len() as u64) as usize]),
                _ if m.allow_drop => drop = true,
                _ => {}
            }
            for &b in &at {
                takers[c][b].push(si);
            }
            row.push((at, drop));
        }
        wanted.push(row);
    }
    // Then the number of sections in every block. A block left without a
    // section loses its takers, so the takes are pinned only after this.
    let mut count = vec![vec![0u32; nb]; nc];
    let mut sections = Vec::new();
    for b in 0..nb {
        for c in 0..nc {
            let course = &m.courses[c];
            if !course.blocks.contains(&b) {
                continue;
            }
            let who = &takers[c][b];
            let need = match course.max {
                Some(mx) => (who.len() as u32).div_ceil(mx),
                None => u32::from(!who.is_empty()),
            };
            let k = match rng.below(6) {
                0 => rng.range(0, course.per_block as u64) as u32,
                1 => need.saturating_sub(1),
                _ => need,
            }
            .min(course.per_block);
            count[c][b] = k;
            for j in 0..course.per_block {
                if let Some(v) = dec.sec_var(c, b, j as usize) {
                    pins.push(vec![if j < k { v } else { -v }]);
                }
            }
            let mut teachers: Vec<usize> = Vec::new();
            if !q[c].is_empty() && k > 0 {
                let want = if rng.chance(1, 8) { (k as usize).saturating_sub(1) } else { k as usize };
                teachers = rng.subset(q[c].len(), want).iter().map(|&i| q[c][i]).collect();
            }
            for &t in &q[c] {
                if let Some(v) = dec.teach_var(t, c, b) {
                    pins.push(vec![if teachers.contains(&t) { v } else { -v }]);
                }
            }
            if k == 0 {
                continue;
            }
            let (per, extra) = (who.len() / k as usize, who.len() % k as usize);
            let mut start = 0;
            for j in 0..k as usize {
                let size = per + usize::from(j < extra);
                sections.push(Section {
                    course: c,
                    block: b,
                    teacher: teachers.get(j).copied(),
                    students: who[start..start + size].to_vec(),
                });
                start += size;
            }
        }
    }
    let mut dropped = Vec::new();
    for (si, st) in m.students.iter().enumerate() {
        for (i, &c) in st.courses.iter().enumerate() {
            let (at, drop) = &wanted[si][i];
            for &b in &m.courses[c].blocks {
                if let Some(v) = dec.take_var(si, i, b) {
                    let placed = at.contains(&b) && count[c][b] > 0;
                    pins.push(vec![if placed { v } else { -v }]);
                }
            }
            if let Some(v) = dec.drop_var(si, i) {
                pins.push(vec![if *drop { v } else { -v }]);
            }
            if *drop {
                dropped.push((si, c));
            }
        }
    }
    (Plan { sections, dropped }, pins)
}

/// The plan's own values for the encoding's main variables (sections per course and
/// block, the block of every choice, drops, teachers per course and block), as unit
/// clauses. Which section a student sits in and which teacher takes which section are not
/// in the encoding, so a plan the checker rejects only for those may still pin to a
/// satisfiable formula.
pub fn pins_of(m: &Model, dec: &Decoder, plan: &Plan) -> Vec<Vec<i32>> {
    let nb = m.blocks.len();
    let nc = m.courses.len();
    let mut count = vec![vec![0usize; nb]; nc];
    let mut teach = vec![vec![vec![false; nb]; nc]; m.teachers.len()];
    let mut take: Vec<Vec<Vec<bool>>> = m.students.iter().map(|s| vec![vec![false; nb]; s.courses.len()]).collect();
    for sec in &plan.sections {
        if sec.course >= nc || sec.block >= nb {
            continue;
        }
        count[sec.course][sec.block] += 1;
        if let Some(t) = sec.teacher.filter(|&t| t < m.teachers.len()) {
            teach[t][sec.course][sec.block] = true;
        }
        for &s in &sec.students {
            if let Some(i) = m.students.get(s).and_then(|st| st.courses.iter().position(|&c| c == sec.course)) {
                take[s][i][sec.block] = true;
            }
        }
    }
    let mut pins = Vec::new();
    for (c, course) in m.courses.iter().enumerate() {
        for &b in &course.blocks {
            for k in 0..course.per_block as usize {
                if let Some(v) = dec.sec_var(c, b, k) {
                    pins.push(vec![if k < count[c][b] { v } else { -v }]);
                }
            }
            for t in 0..m.teachers.len() {
                if let Some(v) = dec.teach_var(t, c, b) {
                    pins.push(vec![if teach[t][c][b] { v } else { -v }]);
                }
            }
        }
    }
    for (s, st) in m.students.iter().enumerate() {
        for (i, &c) in st.courses.iter().enumerate() {
            for &b in &m.courses[c].blocks {
                if let Some(v) = dec.take_var(s, i, b) {
                    pins.push(vec![if take[s][i][b] { v } else { -v }]);
                }
            }
            if let Some(v) = dec.drop_var(s, i) {
                pins.push(vec![if plan.dropped.contains(&(s, c)) { v } else { -v }]);
            }
        }
    }
    pins
}
