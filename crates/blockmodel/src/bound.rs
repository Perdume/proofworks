//! Reasons a plan must leave choices out, found before any solving, each one a person can
//! check by hand.
//!
//! - A student whose choices cannot all sit in different allowed blocks (a matching
//!   between their courses and the blocks falls short).
//! - A course chosen by more students than its sections can seat, or one that cannot open
//!   at all (fewer takers than its smallest section, no section allowed). Its choices are
//!   left out whatever happens, so they count in both sums below.
//! - A course with teachers opens only in the blocks one of them can come to: every reason
//!   reckons with those blocks, and names them where they are fewer than the course's.
//! - Rooms: when every block of a kind has a room count, the sections of that kind's
//!   courses cannot outnumber the rooms in all. If seating the takers needs more sections,
//!   the sections whose loss leaves out the fewest students still leave some out. These
//!   add to the course sum (they are students the course reasons count as seated). The
//!   same holds for the courses kept to some blocks (a 선택군's blocks) and those blocks'
//!   rooms; such sets of blocks that share no block add up, and count when they say more
//!   than the kind's blocks in all.
//! - Special rooms (a `rooms` rule: a lab the courses share): the rule's courses cannot have
//!   more sections in a block than its rooms, so in all no more than its rooms times the
//!   blocks they may use; the same reckoning as for classrooms. Rules that share no course
//!   add up, and count when they say more than the classrooms.
//! - Teachers: the courses only some teachers can teach have no more sections in all than
//!   those teachers can take, each one section a block (in the blocks they come to) and no
//!   more than their most; the same reckoning as for classrooms. Sets of courses with no
//!   course in common add up (they may share teachers: each set's sections are bounded on
//!   their own), and count when they say more than the rooms.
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
use crate::model::{Model, ModelError, Rule, josa};

/// One reason, with what a person needs to check it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Student `student` chose `chosen` courses that can open, but at most `fit` of them can
    /// sit in different allowed blocks.
    Student { student: usize, chosen: usize, fit: usize },
    /// Course `course` was chosen by `chosen` students but can seat at most `seats`.
    /// `lab`: the `rooms` rule whose special rooms hold it to fewer sections, if one does.
    /// `staffed`: the blocks its teachers can come to hold it to fewer sections (none, when
    /// `seats` is 0).
    Course { course: usize, chosen: u64, seats: u64, lab: Option<usize>, staffed: bool },
    /// `courses` (each opens at most one section) are pairwise chosen together, but can
    /// only use `blocks`. `witnesses` holds one student per pair: (course, course, student).
    Clique { courses: Vec<usize>, blocks: Vec<usize>, witnesses: Vec<(usize, usize, usize)> },
    /// `blocks` (one kind) have `rooms` rooms in all, but seating the takers of their
    /// courses needs `need` sections. `cuts` are the sections given up with the fewest
    /// students left out: (course, sections before, sections after, students left out).
    /// `kept`: when `blocks` are some of their kind's, the courses that may go only into
    /// them (the ones counted); empty when they are all the kind's blocks.
    Rooms { blocks: Vec<usize>, rooms: u64, need: u64, cuts: Vec<(usize, u64, u64, u64)>, kept: Vec<usize> },
    /// The courses of rule `rule` (`rooms`: special rooms they share) may have `sections`
    /// sections in all in `blocks`, but seating their takers needs `need`. `cuts` as for
    /// `Rooms`.
    Shared { rule: usize, blocks: Vec<usize>, sections: u64, need: u64, cuts: Vec<(usize, u64, u64, u64)> },
    /// `courses` (the courses only `teachers` can teach) may have `sections` sections in all,
    /// the sum of what each teacher can take (`takes`, in teacher order: one section a block
    /// of those courses that they come to, no more than their most), but seating their takers
    /// needs `need`. `cuts` as for `Rooms`.
    Staff {
        teachers: Vec<usize>,
        takes: Vec<u64>,
        courses: Vec<usize>,
        sections: u64,
        need: u64,
        cuts: Vec<(usize, u64, u64, u64)>,
    },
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
        let staffed = m.staffed_blocks();
        // "물리학은 교사가 올 수 있는 A, B 블록에만" for a course its teachers hold to fewer blocks
        let kept = |c: usize| -> Option<String> {
            let (id, b) = (&m.courses[c].id, &staffed[c]);
            (!b.is_empty() && b.len() < m.courses[c].blocks.len())
                .then(|| format!("{id}{} 교사가 올 수 있는 {} 블록에만", josa(id, "은", "는"), m.block_names(b)))
        };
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
                    let mut why = format!("{}개는 조정 필요", chosen - fit);
                    for w in st.courses.iter().filter_map(|&c| kept(c)) {
                        why.push_str(", ");
                        why.push_str(&w);
                    }
                    format!("{}: {which} 서로 다른 블록에 넣을 수 있는 것은 {fit}개뿐 ({why})", st.id)
                }
                Reason::Course { course, chosen, seats, lab, staffed: by_staff } => {
                    let c = &m.courses[*course];
                    let lab = match lab.and_then(|i| m.rules.get(i)) {
                        Some(Rule::Rooms { name, rooms, .. }) => {
                            format!("{name}{} {rooms}개라 반은 블록마다 {rooms}개까지, ", josa(name, "이", "가"))
                        }
                        _ => String::new(),
                    };
                    let lab = match staffed.get(*course) {
                        Some(b) if *by_staff && !b.is_empty() => {
                            format!("{lab}교사가 올 수 있는 블록이 {}뿐이라 ", m.block_names(b))
                        }
                        _ => lab,
                    };
                    if *seats == 0 && *chosen < c.min as u64 {
                        format!("{}: {chosen}명만 골라 반의 최소 인원 {}명이 안 되므로 반을 열 수 없음 ({chosen}명은 조정 필요)", c.id, c.min)
                    } else if *seats == 0 && staffed.get(*course).is_some_and(|b| b.is_empty()) {
                        format!(
                            "{}: {chosen}명이 골랐지만 가르칠 교사가 이 과목의 블록({})에 올 수 없어 반을 열 수 없음 ({chosen}명은 조정 필요)",
                            c.id,
                            m.block_names(&c.blocks)
                        )
                    } else if *seats == 0 {
                        format!("{}: {chosen}명이 골랐지만 열 수 있는 반이 없음 ({chosen}명은 조정 필요)", c.id)
                    } else {
                        format!(
                            "{}: {chosen}명이 골랐지만 {lab}열 수 있는 반의 자리는 {seats}명뿐 ({}명은 조정 필요)",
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
                    let cut = cut_words(m, *need, *rooms, cuts);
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
                Reason::Staff { teachers, takes, courses, sections, need, cuts } => {
                    let names: Vec<&str> = teachers.iter().map(|&t| m.teachers[t].id.as_str()).collect();
                    let mut blocks: Vec<usize> = courses.iter().flat_map(|&c| m.courses[c].blocks.iter().copied()).collect();
                    blocks.sort_unstable();
                    blocks.dedup();
                    // what holds each teacher back: their most, the blocks they come to, or
                    // one section a block
                    let each: Vec<String> = teachers
                        .iter()
                        .zip(takes)
                        .map(|(&t, &k)| {
                            let tc = &m.teachers[t];
                            let here: Vec<usize> = tc.blocks.iter().copied().filter(|b| blocks.contains(b)).collect();
                            match tc.max {
                                Some(most) if u64::from(most) == k && here.len() as u64 > k => {
                                    format!("{} 최대 {k}개", tc.id)
                                }
                                _ if here.is_empty() => format!(
                                    "{}{} {} 블록에 오지 않음",
                                    tc.id,
                                    josa(&tc.id, "은", "는"),
                                    m.block_names(&blocks)
                                ),
                                _ if here.len() < blocks.len() => {
                                    format!("{} {} 블록에만 와서 {k}개", tc.id, m.block_names(&here))
                                }
                                _ => format!("{} 블록마다 하나씩 {k}개", tc.id),
                            }
                        })
                        .collect();
                    let last = &m.courses[*courses.last().unwrap_or(&0)].id;
                    format!(
                        "{}{} 맡는 {}{} 반을 {}{sections}개까지 열 수 있는데 ({}), {}",
                        names.join(", "),
                        josa(names.last().copied().unwrap_or(""), "이", "가"),
                        m.course_names(courses),
                        josa(last, "은", "는"),
                        if courses.len() > 1 { "합쳐 " } else { "" },
                        each.join(", "),
                        cut_words(m, *need, *sections, cuts)
                    )
                }
                Reason::Shared { rule, blocks, sections, need, cuts } => {
                    let Some(Rule::Rooms { name, courses, rooms }) = m.rules.get(*rule) else {
                        return String::new();
                    };
                    let last = &m.courses[*courses.last().unwrap_or(&0)].id;
                    format!(
                        "{name} {rooms}개를 {}쓰는 {}{} 블록 {}에서 반을 {sections}개까지 열 수 있는데, {}",
                        if courses.len() > 1 { "함께 " } else { "" },
                        m.course_names(courses),
                        josa(last, "은", "는"),
                        m.block_names(blocks),
                        cut_words(m, *need, *sections, cuts)
                    )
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
                    Reason::Shared { .. } => "shared",
                    Reason::Staff { .. } => "staff",
                };
                json::obj([("kind", json::s(kind)), ("message", json::s(&msg))])
            })
            .collect();
        json::obj([("drops", json::int(self.drops)), ("reasons", Value::Arr(reasons))])
    }
}

/// "신청 인원대로 열려면 반이 10개 필요해요. 반 2개를 줄이면 …": what giving up sections
/// down to `rooms` costs, course by course.
fn cut_words(m: &Model, need: u64, rooms: u64, cuts: &[Cut]) -> String {
    let lost: u64 = cuts.iter().map(|x| x.3).sum();
    let mut w = String::new();
    for (i, &(c, from, to, n)) in cuts.iter().enumerate() {
        if i > 0 {
            w.push_str(", ");
        }
        w.push_str(&format!("{} 반 {from}→{to}개 {n}명", m.courses[c].id));
    }
    format!(
        "신청 인원대로 열려면 반이 {need}개 필요해요. 반 {}개를 줄이면 가장 적게 빠지는 경우에도 {lost}명이 빠져요 ({w})",
        need - rooms
    )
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
    // A course with teachers opens only where one of them can come: reckon with those
    // blocks (the messages name them).
    let full = m;
    let staffed = m.staffed_blocks();
    let narrowed;
    let m = if (0..m.courses.len()).any(|c| staffed[c].len() < m.courses[c].blocks.len()) {
        let mut x = m.clone();
        for (course, blocks) in x.courses.iter_mut().zip(staffed) {
            course.blocks = blocks;
        }
        narrowed = x;
        &narrowed
    } else {
        m
    };
    let nb = m.blocks.len();
    let chosen = m.chosen_counts();
    let mut reasons = Vec::new();

    // Per course: seats = max size × usable sections (a block gives a course at most
    // per_block sections, and no more than its rooms or the special rooms it needs); a
    // course whose sections cannot reach the minimum size seats nobody (it is closed).
    let mut by_course = 0u64;
    let mut closed = vec![false; m.courses.len()];
    let mut usable = vec![0u64; m.courses.len()];
    let mut course_reasons = Vec::new();
    for (c, course) in m.courses.iter().enumerate() {
        let n = chosen[c] as u64;
        // sections a block may hold: per_block, its rooms, and the special rooms it needs
        let over = |blocks: &[usize], per: u64| -> u64 {
            let room: u64 = blocks.iter().map(|&b| m.blocks[b].rooms.map_or(per, |r| per.min(r as u64))).sum();
            (course.max_sections as u64).min(room)
        };
        let in_blocks = |per: u64| over(&course.blocks, per);
        let lab = (0..m.rules.len())
            .filter_map(|i| match &m.rules[i] {
                Rule::Rooms { courses, rooms, .. } if courses.contains(&c) => Some((*rooms as u64, i)),
                _ => None,
            })
            .min();
        let per = lab.map_or(course.per_block as u64, |(r, _)| r.min(course.per_block as u64));
        usable[c] = in_blocks(per);
        let lab = lab.map(|(_, i)| i).filter(|_| usable[c] < in_blocks(course.per_block as u64));
        let staffed = usable[c] > 0 && usable[c] < over(&full.courses[c].blocks, per);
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
            course_reasons.push(Reason::Course { course: c, chosen: n, seats, lab, staffed });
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

    // Rooms, kind by kind, and special rooms, rule by rule; the students they leave out
    // are ones the course sum seats.
    let (by_rooms, room_reasons) = rooms(m, &chosen, &closed, &usable);
    reasons.extend(room_reasons);
    let (by_shared, shared_reasons) = shared(m, &chosen, &closed, &usable);
    reasons.extend(shared_reasons);
    let (by_staff, staff_reasons) = staff(m, &chosen, &closed, &usable);
    reasons.extend(staff_reasons);
    let by_course = by_course + by_rooms.max(by_shared).max(by_staff);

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

/// The rooms reasons. For each kind whose blocks all have a room count, [`trim`] says what
/// its courses lose to the rooms in all. The same for each set of blocks some course is
/// kept to, over the courses kept within it: sets that share no block hold different
/// courses, so their losses add up; the kind counts whichever says more, its blocks in all
/// or such sets.
fn rooms(m: &Model, chosen: &[u32], closed: &[bool], usable: &[u64]) -> (u64, Vec<Reason>) {
    let mut kinds: Vec<&str> = m.blocks.iter().map(|b| b.kind.as_str()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    // The students the courses kept within `set` (blocks of one kind; every course of the
    // kind when `all`) must leave out for its rooms, and why; none when they fit or when a
    // block of the set has no room count.
    let cut = |set: &[usize], all: bool| -> Option<(u64, Reason)> {
        let rooms = set.iter().map(|&b| m.blocks[b].rooms.map(u64::from)).sum::<Option<u64>>()?;
        let kind = &m.blocks[*set.first()?].kind;
        let courses: Vec<usize> = (0..m.courses.len())
            .filter(|&c| m.courses[c].kind == *kind && m.courses[c].blocks.iter().all(|b| set.contains(b)))
            .collect();
        let (here, need, cuts) = trim(m, chosen, closed, usable, &courses, rooms)?;
        let kept = if all { Vec::new() } else { courses.into_iter().filter(|&c| chosen[c] > 0).collect() };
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

/// Sections a course gives up: (course, sections before, after, students left out).
type Cut = (usize, u64, u64, u64);

/// The fewest students `courses` leave out when their sections may number `rooms` in all:
/// every course starts at the sections that seat its takers as far as it can (at least its
/// fewest), and while they outnumber the rooms the section whose loss leaves out the fewest
/// students goes. A course's losses only grow as it gives up more (the part-filled section
/// first, then full ones), so taking the smallest loss each time is the least possible in
/// all. `(left out, sections needed, cuts)`; none when they fit, or when even their fewest
/// sections do not (there is no plan at all: the solver says so).
fn trim(
    m: &Model,
    chosen: &[u32],
    closed: &[bool],
    usable: &[u64],
    courses: &[usize],
    rooms: u64,
) -> Option<(u64, u64, Vec<Cut>)> {
    let seated = |c: usize, k: u64| -> u64 {
        let n = chosen[c] as u64;
        match m.courses[c].max {
            Some(mx) => n.min(k * mx as u64),
            None if k > 0 => n,
            None => 0,
        }
    };
    // (course, sections now, fewest sections)
    let mut at: Vec<(usize, u64, u64)> = Vec::new();
    for &c in courses {
        let course = &m.courses[c];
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
    Some((here, need, cuts))
}

/// The special rooms reasons: for each `rooms` rule, its courses may have at most its rooms
/// in each block they may use (and no more than that block's classrooms), so at most their
/// sum in all; [`trim`] says what that costs. Rules that share no course hold different
/// choices, so their losses add up; the most such rules say.
fn shared(m: &Model, chosen: &[u32], closed: &[bool], usable: &[u64]) -> (u64, Vec<Reason>) {
    let mut parts: Vec<(u64, Option<Reason>, &[usize])> = Vec::new();
    for (i, r) in m.rules.iter().enumerate() {
        let Rule::Rooms { courses, rooms, .. } = r else { continue };
        let mut blocks: Vec<usize> = courses.iter().flat_map(|&c| m.courses[c].blocks.iter().copied()).collect();
        blocks.sort_unstable();
        blocks.dedup();
        let per = *rooms as u64;
        let sections: u64 = blocks.iter().map(|&b| m.blocks[b].rooms.map_or(per, |x| per.min(x as u64))).sum();
        if let Some((lost, need, cuts)) = trim(m, chosen, closed, usable, courses, sections) {
            parts.push((lost, Some(Reason::Shared { rule: i, blocks, sections, need, cuts }), courses));
        }
    }
    let (mut sum, mut picked, mut used) = (0u64, Vec::new(), vec![false; m.courses.len()]);
    loop {
        let mut best: Option<usize> = None;
        for (i, p) in parts.iter().enumerate() {
            if p.1.is_some() && !p.2.iter().any(|&c| used[c]) && best.is_none_or(|j| p.0 > parts[j].0) {
                best = Some(i);
            }
        }
        let Some(i) = best else { break };
        for &c in parts[i].2 {
            used[c] = true;
        }
        sum += parts[i].0;
        picked.extend(parts[i].1.take());
    }
    (sum, picked)
}

/// The teacher reasons: for each set of teachers (a course's teachers, and the teachers of
/// courses linked by teachers they share), the courses only they can teach have at most
/// what those teachers can take in the blocks the courses may use: each teacher one section
/// a block they come to, and no more than their most. [`trim`] says what that costs. Sets
/// with no course in common add up, the most such sets say.
fn staff(m: &Model, chosen: &[u32], closed: &[bool], usable: &[u64]) -> (u64, Vec<Reason>) {
    let (nc, nt) = (m.courses.len(), m.teachers.len());
    if nt == 0 {
        return (0, Vec::new());
    }
    let q = m.qualified();
    // the teacher sets: each course's, and each group of courses linked by shared teachers
    let mut sets: Vec<Vec<usize>> = Vec::new();
    let mut push = |mut ts: Vec<usize>| {
        ts.sort_unstable();
        ts.dedup();
        if !ts.is_empty() && !sets.contains(&ts) {
            sets.push(ts);
        }
    };
    for c in 0..nc {
        if chosen[c] > 0 {
            push(q[c].clone());
        }
    }
    let mut group: Vec<usize> = (0..nt).collect();
    fn root(g: &mut [usize], x: usize) -> usize {
        let mut r = x;
        while g[r] != r {
            r = g[r];
        }
        let mut y = x;
        while g[y] != r {
            let next = g[y];
            g[y] = r;
            y = next;
        }
        r
    }
    for ts in q.iter().filter(|ts| ts.len() > 1) {
        for &t in &ts[1..] {
            let (a, b) = (root(&mut group, ts[0]), root(&mut group, t));
            group[a] = b;
        }
    }
    let mut by_group: Vec<Vec<usize>> = vec![Vec::new(); nt];
    for t in 0..nt {
        let r = root(&mut group, t);
        by_group[r].push(t);
    }
    for ts in by_group {
        push(ts);
    }
    let mut parts: Vec<(u64, Option<Reason>, Vec<usize>)> = Vec::new();
    for ts in sets {
        let courses: Vec<usize> =
            (0..nc).filter(|&c| !q[c].is_empty() && q[c].iter().all(|t| ts.binary_search(t).is_ok())).collect();
        let mut blocks: Vec<usize> = courses.iter().flat_map(|&c| m.courses[c].blocks.iter().copied()).collect();
        blocks.sort_unstable();
        blocks.dedup();
        let takes: Vec<u64> = ts
            .iter()
            .map(|&t| {
                let tc = &m.teachers[t];
                let here = tc.blocks.iter().filter(|b| blocks.binary_search(b).is_ok()).count() as u64;
                tc.max.map_or(here, |mx| here.min(u64::from(mx)))
            })
            .collect();
        let sections: u64 = takes.iter().sum();
        if let Some((lost, need, cuts)) = trim(m, chosen, closed, usable, &courses, sections) {
            let reason = Reason::Staff { teachers: ts, takes, courses: courses.clone(), sections, need, cuts };
            parts.push((lost, Some(reason), courses));
        }
    }
    let (mut sum, mut picked, mut used) = (0u64, Vec::new(), vec![false; nc]);
    loop {
        let mut best: Option<usize> = None;
        for (i, p) in parts.iter().enumerate() {
            if p.1.is_some() && !p.2.iter().any(|&c| used[c]) && best.is_none_or(|j| p.0 > parts[j].0) {
                best = Some(i);
            }
        }
        let Some(i) = best else { break };
        for &c in &parts[i].2 {
            used[c] = true;
        }
        sum += parts[i].0;
        picked.extend(parts[i].1.take());
    }
    (sum, picked)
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
