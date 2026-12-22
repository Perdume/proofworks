//! Reasons a plan must leave choices out, found before any solving, each one a person can
//! check by hand.
//!
//! - A student whose choices cannot all sit in different allowed blocks (a matching
//!   between their courses and the blocks falls short).
//! - A course chosen by more students than its sections can seat, or one that cannot open
//!   at all (fewer takers than its smallest section, no section allowed). Its choices are
//!   left out whatever happens, so they count in both sums below.
//! - Rooms: when every block of a kind has a room count, the sections of that kind's
//!   courses cannot outnumber the rooms in all. If seating the takers needs more sections,
//!   the sections whose loss leaves out the fewest students still leave some out. These
//!   add to the course sum (they are students the course reasons count as seated). The
//!   same holds for the courses kept to some blocks (a 선택군's blocks) and those blocks'
//!   rooms; such sets of blocks that share no block add up, and count when they say more
//!   than the kind's blocks in all.
//! - Single-section courses that are pairwise chosen together (a witness student for every
//!   pair) and outnumber the blocks they can use: some choice must give, or the plan has
//!   no answer when choices may not be left out. Looked for only when the others find
//!   nothing, since it never raises the bound above 1.
//!
//! [`bound()`] never claims more than the true minimum (the tests compare it with brute
//! force); it may claim less.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::json::{self, Value};
use crate::model::{Model, ModelError, josa};

/// One reason, with what a person needs to check it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Student `student` chose `chosen` courses that can open, but at most `fit` of them can
    /// sit in different allowed blocks.
    Student { student: usize, chosen: usize, fit: usize },
    /// Course `course` was chosen by `chosen` students but can seat at most `seats`.
    Course { course: usize, chosen: u64, seats: u64 },
    /// `courses` (each opens at most one section) are pairwise chosen together, but can
    /// only use `blocks`. `witnesses` holds one student per pair: (course, course, student).
    Clique { courses: Vec<usize>, blocks: Vec<usize>, witnesses: Vec<(usize, usize, usize)> },
    /// `blocks` (one kind) have `rooms` rooms in all, but seating the takers of their
    /// courses needs `need` sections. `cuts` are the sections given up with the fewest
    /// students left out: (course, sections before, sections after, students left out).
    /// `kept`: when `blocks` are some of their kind's, the courses that may go only into
    /// them (the ones counted); empty when they are all the kind's blocks.
    Rooms { blocks: Vec<usize>, rooms: u64, need: u64, cuts: Vec<(usize, u64, u64, u64)>, kept: Vec<usize> },
}

/// The bound and its reasons.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bound {
    /// Proven lower bound on the number of choices any plan leaves out (with drops not
    /// allowed: more than 0 means there is no plan).
    pub drops: u64,
    /// Reasons, the student and course ones first.
    pub reasons: Vec<Reason>,
}

impl Bound {
    /// One plain Korean line per reason.
    pub fn messages(&self, m: &Model) -> Vec<String> {
        self.reasons
            .iter()
            .map(|r| match r {
                Reason::Student { student, chosen, fit } => {
                    let st = &m.students[*student];
                    let which = if *chosen == st.courses.len() {
                        format!("고른 과목 {chosen}개 중")
                    } else {
                        format!("고른 과목 중 열 수 있는 {chosen}개 가운데")
                    };
                    format!("{}: {which} 서로 다른 블록에 넣을 수 있는 것은 {fit}개뿐 ({}개는 조정 필요)", st.id, chosen - fit)
                }
                Reason::Course { course, chosen, seats } => {
                    let c = &m.courses[*course];
                    if *seats == 0 && *chosen < c.min as u64 {
                        format!("{}: {chosen}명만 골라 반의 최소 인원 {}명이 안 되므로 반을 열 수 없음 ({chosen}명은 조정 필요)", c.id, c.min)
                    } else if *seats == 0 {
                        format!("{}: {chosen}명이 골랐지만 열 수 있는 반이 없음 ({chosen}명은 조정 필요)", c.id)
                    } else {
                        format!(
                            "{}: {chosen}명이 골랐지만 열 수 있는 반의 자리는 {seats}명뿐 ({}명은 조정 필요)",
                            c.id,
                            chosen - seats
                        )
                    }
                }
                Reason::Clique { courses, blocks, witnesses } => {
                    let mut w = String::new();
                    for (i, &(a, b, s)) in witnesses.iter().enumerate() {
                        if i > 0 {
                            w.push_str(", ");
                        }
                        w.push_str(&format!("{}·{}={}", m.courses[a].id, m.courses[b].id, m.students[s].id));
                    }
                    format!(
                        "과목 {}개({})는 반이 하나씩인데 둘씩 모두 함께 고른 학생이 있어 서로 다른 블록이 {}개 필요하지만, 쓸 수 있는 블록은 {}개({})뿐 (함께 고른 학생: {w})",
                        courses.len(),
                        m.course_names(courses),
                        courses.len(),
                        blocks.len(),
                        m.block_names(blocks)
                    )
                }
                Reason::Rooms { blocks, rooms, need, cuts, kept } => {
                    let lost: u64 = cuts.iter().map(|x| x.3).sum();
                    let mut w = String::new();
                    for (i, &(c, from, to, n)) in cuts.iter().enumerate() {
                        if i > 0 {
                            w.push_str(", ");
                        }
                        w.push_str(&format!("{} 반 {from}→{to}개 {n}명", m.courses[c].id));
                    }
                    let cut = format!(
                        "신청 인원대로 열려면 반이 {need}개 필요해요. 반 {}개를 줄이면 가장 적게 빠지는 경우에도 {lost}명이 빠져요 ({w})",
                        need - rooms
                    );
                    match kept.last() {
                        None => format!(
                            "블록 {}의 교실이 모두 {rooms}개라 반은 {rooms}개까지인데, {cut}",
                            m.block_names(blocks)
                        ),
                        Some(&last) => format!(
                            "{}{} 블록 {}에만 둘 수 있는데 교실이 모두 {rooms}개라 반은 {rooms}개까지예요. {cut}",
                            m.course_names(kept),
                            josa(&m.courses[last].id, "은", "는"),
                            m.block_names(blocks)
                        ),
                    }
                }
            })
            .collect()
    }

    /// The bound as a JSON value (messages included).
    pub fn to_value(&self, m: &Model) -> Value {
        let msgs = self.messages(m);
        let reasons = self
            .reasons
            .iter()
            .zip(msgs)
            .map(|(r, msg)| {
                let kind = match r {
                    Reason::Student { .. } => "student",
                    Reason::Course { .. } => "course",
                    Reason::Clique { .. } => "clique",
                    Reason::Rooms { .. } => "rooms",
                };
                json::obj([("kind", json::s(kind)), ("message", json::s(&msg))])
            })
            .collect();
        json::obj([("drops", json::int(self.drops)), ("reasons", Value::Arr(reasons))])
    }
}

/// Largest bipartite matching between a student's courses and blocks (Kuhn's algorithm).
fn matching(adj: &[Vec<usize>], nblocks: usize) -> usize {
    fn augment(u: usize, adj: &[Vec<usize>], seen: &mut [bool], owner: &mut [usize]) -> bool {
        for &b in &adj[u] {
            if seen[b] {
                continue;
            }
            seen[b] = true;
            if owner[b] == usize::MAX || augment(owner[b], adj, seen, owner) {
                owner[b] = u;
                return true;
            }
        }
        false
    }
    let mut owner = vec![usize::MAX; nblocks];
    let mut size = 0;
    for u in 0..adj.len() {
        let mut seen = vec![false; nblocks];
        if augment(u, adj, &mut seen, &mut owner) {
            size += 1;
        }
    }
    size
}

/// Lower bound on the choices any plan leaves out, with reasons. An invalid model
/// ([`Model::validate`]) is an error.
pub fn bound(m: &Model) -> Result<Bound, ModelError> {
    m.validate()?;
    let nb = m.blocks.len();
    let chosen = m.chosen_counts();
    let mut reasons = Vec::new();

    // Per course: seats = max size × usable sections (a block gives a course at most
    // per_block sections, and no more than its rooms); a course whose sections cannot reach
    // the minimum size seats nobody (it is closed).
    let mut by_course = 0u64;
    let mut closed = vec![false; m.courses.len()];
    let mut usable = vec![0u64; m.courses.len()];
    let mut course_reasons = Vec::new();
    for (c, course) in m.courses.iter().enumerate() {
        let n = chosen[c] as u64;
        let per = course.per_block as u64;
        let room: u64 = course.blocks.iter().map(|&b| m.blocks[b].rooms.map_or(per, |r| per.min(r as u64))).sum();
        usable[c] = (course.max_sections as u64).min(room);
        let usable = usable[c];
        closed[c] = n < course.min as u64 || usable == 0;
        if n == 0 {
            continue;
        }
        let seats = if closed[c] {
            0
        } else {
            match course.max {
                Some(mx) => mx as u64 * usable,
                None => u64::MAX,
            }
        };
        if seats < n {
            by_course += n - seats;
            course_reasons.push(Reason::Course { course: c, chosen: n, seats });
        }
    }

    // Per student, over the courses that can open (the closed ones are the course reasons'):
    // a matching between those courses and the blocks they may use. The choices of closed
    // courses are left out whatever happens, so they add to both sums.
    let closed_choices: u64 = (0..m.courses.len()).filter(|&c| closed[c]).map(|c| chosen[c] as u64).sum();
    let mut by_student = closed_choices;
    for (s, st) in m.students.iter().enumerate() {
        let adj: Vec<Vec<usize>> =
            st.courses.iter().filter(|&&c| !closed[c]).map(|&c| m.courses[c].blocks.clone()).collect();
        let fit = matching(&adj, nb);
        if fit < adj.len() {
            by_student += (adj.len() - fit) as u64;
            reasons.push(Reason::Student { student: s, chosen: adj.len(), fit });
        }
    }
    reasons.extend(course_reasons);

    // Rooms, kind by kind; the students they leave out are ones the course sum seats.
    let (by_rooms, room_reasons) = rooms(m, &chosen, &closed, &usable);
    reasons.extend(room_reasons);
    let by_course = by_course + by_rooms;

    // Cliques of single-section courses: they only raise the bound from 0 to 1, so they
    // are looked for (and reported) only when nothing above already explains a drop.
    let mut by_clique = 0;
    if by_student == 0 && by_course == 0 {
        if let Some(r) = find_clique(m, &chosen) {
            by_clique = 1;
            reasons.push(r);
        }
    }

    Ok(Bound { drops: by_student.max(by_course).max(by_clique), reasons })
}

/// The rooms reasons. For each kind whose blocks all have a room count: every course
/// starts at the sections that seat its takers as far as it can (at least its fewest), and
/// while they outnumber the rooms the section whose loss leaves out the fewest students
/// goes. A course's losses only grow as it gives up more (the part-filled section first,
/// then full ones), so taking the smallest loss each time is the least possible in all.
/// The same for each set of blocks some course is kept to, over the courses kept within
/// it: sets that share no block hold different courses, so their losses add up; the kind
/// counts whichever says more, its blocks in all or such sets.
fn rooms(m: &Model, chosen: &[u32], closed: &[bool], usable: &[u64]) -> (u64, Vec<Reason>) {
    let mut kinds: Vec<&str> = m.blocks.iter().map(|b| b.kind.as_str()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    let seated = |c: usize, k: u64| -> u64 {
        let n = chosen[c] as u64;
        match m.courses[c].max {
            Some(mx) => n.min(k * mx as u64),
            None if k > 0 => n,
            None => 0,
        }
    };
    // The students the courses kept within `set` (blocks of one kind; every course of the
    // kind when `all`) must leave out for its rooms, and why; none when they fit, when a
    // block of the set has no room count, or when even their fewest sections do not fit
    // (there is no plan at all: the solver says so).
    let cut = |set: &[usize], all: bool| -> Option<(u64, Reason)> {
        let rooms = set.iter().map(|&b| m.blocks[b].rooms.map(u64::from)).sum::<Option<u64>>()?;
        let kind = &m.blocks[*set.first()?].kind;
        // (course, sections now, fewest sections)
        let mut at: Vec<(usize, u64, u64)> = Vec::new();
        for (c, course) in m.courses.iter().enumerate() {
            if course.kind != *kind || !course.blocks.iter().all(|b| set.contains(b)) {
                continue;
            }
            let n = chosen[c] as u64;
            let want = if closed[c] {
                0
            } else {
                match course.max {
                    Some(mx) => n.div_ceil(mx as u64),
                    None => u64::from(n > 0),
                }
                .min(usable[c])
            };
            let least = course.min_sections as u64;
            at.push((c, want.max(least), least));
        }
        let need: u64 = at.iter().map(|x| x.1).sum();
        let least: u64 = at.iter().map(|x| x.2).sum();
        if need <= rooms || least > rooms {
            return None;
        }
        let start: Vec<u64> = at.iter().map(|x| x.1).collect();
        let mut here = 0u64;
        for _ in 0..need - rooms {
            let mut best: Option<(u64, usize)> = None;
            for (i, &(c, k, lo)) in at.iter().enumerate() {
                if k > lo {
                    let loss = seated(c, k) - seated(c, k - 1);
                    if best.is_none_or(|b| loss < b.0) {
                        best = Some((loss, i));
                    }
                }
            }
            let Some((loss, i)) = best else { break };
            at[i].1 -= 1;
            here += loss;
        }
        if here == 0 {
            return None;
        }
        let cuts = at
            .iter()
            .zip(&start)
            .filter(|(x, s)| x.1 < **s)
            .map(|(&(c, k, _), &s)| (c, s, k, seated(c, s) - seated(c, k)))
            .collect();
        let kept = if all { Vec::new() } else { at.iter().map(|x| x.0).filter(|&c| chosen[c] > 0).collect() };
        Some((here, Reason::Rooms { blocks: set.to_vec(), rooms, need, cuts, kept }))
    };
    let (mut lost, mut reasons) = (0u64, Vec::new());
    for kind in kinds {
        let blocks: Vec<usize> = (0..m.blocks.len()).filter(|&b| m.blocks[b].kind == kind).collect();
        let whole = cut(&blocks, true);
        // the sets of blocks courses are kept to, and the most that ones sharing no block say
        let mut sets: Vec<&[usize]> = Vec::new();
        for course in m.courses.iter().filter(|c| c.kind == kind && c.blocks.len() < blocks.len()) {
            if !sets.contains(&course.blocks.as_slice()) {
                sets.push(&course.blocks);
            }
        }
        let mut parts: Vec<(u64, Option<Reason>, &[usize])> =
            sets.into_iter().filter_map(|set| cut(set, false).map(|(l, r)| (l, Some(r), set))).collect();
        let (mut sum, mut picked, mut used) = (0u64, Vec::new(), vec![false; m.blocks.len()]);
        loop {
            let mut best: Option<usize> = None;
            for (i, p) in parts.iter().enumerate() {
                if p.1.is_some() && !p.2.iter().any(|&b| used[b]) && best.is_none_or(|j| p.0 > parts[j].0) {
                    best = Some(i);
                }
            }
            let Some(i) = best else { break };
            for &b in parts[i].2 {
                used[b] = true;
            }
            sum += parts[i].0;
            picked.extend(parts[i].1.take());
        }
        match whole {
            Some((l, r)) if l >= sum => {
                lost += l;
                reasons.push(r);
            }
            _ => {
                lost += sum;
                reasons.extend(picked);
            }
        }
    }
    (lost, reasons)
}

/// Greedy search for single-section courses, pairwise chosen together, that outnumber the
/// blocks they can use. Deterministic; returns the clique with the largest excess.
fn find_clique(m: &Model, chosen: &[u32]) -> Option<Reason> {
    // Candidates: at most one section in all, and somebody chose them.
    let cand: Vec<usize> = (0..m.courses.len()).filter(|&c| m.courses[c].max_sections == 1 && chosen[c] > 0).collect();
    if cand.len() < 2 || cand.len() > 2000 {
        return None;
    }
    let k = cand.len();
    let idx = |c: usize| cand.iter().position(|&x| x == c);
    // witness[i][j]: a student who chose both candidates i and j.
    let mut witness = vec![vec![usize::MAX; k]; k];
    for (s, st) in m.students.iter().enumerate() {
        let mine: Vec<usize> = st.courses.iter().filter_map(|&c| idx(c)).collect();
        for a in 0..mine.len() {
            for b in a + 1..mine.len() {
                let (i, j) = (mine[a], mine[b]);
                if witness[i][j] == usize::MAX {
                    witness[i][j] = s;
                    witness[j][i] = s;
                }
            }
        }
    }
    let degree: Vec<usize> = (0..k).map(|i| (0..k).filter(|&j| witness[i][j] != usize::MAX).count()).collect();
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by(|&a, &b| degree[b].cmp(&degree[a]).then(a.cmp(&b)));
    let mut best: Option<(i64, Vec<usize>, Vec<usize>)> = None;
    for &seed in &order {
        let mut members = vec![seed];
        for &x in &order {
            if x != seed && members.iter().all(|&y| witness[x][y] != usize::MAX) {
                members.push(x);
            }
        }
        let mut blocks: Vec<usize> = members.iter().flat_map(|&i| m.courses[cand[i]].blocks.iter().copied()).collect();
        blocks.sort_unstable();
        blocks.dedup();
        let excess = members.len() as i64 - blocks.len() as i64;
        if excess > 0 && best.as_ref().is_none_or(|b| excess > b.0) {
            best = Some((excess, members, blocks));
        }
    }
    let (_, mut members, blocks) = best?;
    members.sort_unstable();
    let mut witnesses = Vec::new();
    for a in 0..members.len() {
        for b in a + 1..members.len() {
            let (i, j) = (members[a], members[b]);
            witnesses.push((cand[i], cand[j], witness[i][j]));
        }
    }
    Some(Reason::Clique { courses: members.iter().map(|&i| cand[i]).collect(), blocks, witnesses })
}
