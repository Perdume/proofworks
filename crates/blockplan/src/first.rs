//! A first plan in a moment, without search: each course's sections spread over the blocks
//! where its students clash least, each student matched to the sections of their courses,
//! sections too small closed.
//!
//! The search starts from it ([`crate::solve`]). Without it the solver's first answer
//! leaves every choice out, and the linear search's bound on the left-out choices (a
//! totalizer as large as that count) takes much of the memory and time: on a made-up school
//! of 400 students with 7 choices in 7 blocks the page's engine took 1,067 MB and 11.8 s to
//! the optimum, and takes 396 MB and 5.2 s from this plan (with the search's copies of the
//! formula gone too); 500 students with 8 choices, 2,098 MB and 37 s before, 851 MB and 14 s.
//!
//! The plan keeps every hard rule (blocks a course may use, classrooms, special rooms,
//! `apart`, sections per block and in all, section sizes, teachers one section a block,
//! only in the blocks they come to and within their loads); when the checker finds it breaks one anyway (a course nobody can
//! teach, sizes no split can meet) there is no first plan and the search begins as before.

use blockmodel::{Model, Plan, Rule, Section, check};

/// A first plan of `m` that the checker accepts, or none.
pub fn first_plan(m: &Model) -> Option<Plan> {
    let (nb, nc, ns) = (m.blocks.len(), m.courses.len(), m.students.len());
    let mut takers: Vec<Vec<usize>> = vec![Vec::new(); nc];
    for (s, st) in m.students.iter().enumerate() {
        for &c in &st.courses {
            takers[c].push(s);
        }
    }
    // students who chose both courses (small schools of courses only: the table is nc²)
    let together: Vec<Vec<u32>> = if nc <= 600 {
        let mut t = vec![vec![0u32; nc]; nc];
        for st in &m.students {
            for &c in &st.courses {
                for &d in &st.courses {
                    if c != d {
                        t[c][d] += 1;
                    }
                }
            }
        }
        t
    } else {
        Vec::new()
    };
    let both = |c: usize, d: usize| together.get(c).map_or(0, |row| row[d]);
    let apart: Vec<Vec<usize>> = {
        let mut a = vec![Vec::new(); nc];
        for r in &m.rules {
            if let Rule::Apart(cs) = r {
                for &c in cs {
                    a[c].extend(cs.iter().copied().filter(|&d| d != c));
                }
            }
        }
        a
    };
    let labs: Vec<(Vec<usize>, u32)> = m
        .rules
        .iter()
        .filter_map(|r| match r {
            Rule::Rooms { courses, rooms, .. } => Some((courses.clone(), *rooms)),
            Rule::Apart(_) => None,
        })
        .collect();
    let teachers_of: Vec<Vec<usize>> =
        (0..nc).map(|c| (0..m.teachers.len()).filter(|&t| m.teachers[t].courses.contains(&c)).collect()).collect();
    // the blocks each course may use where one of its teachers comes
    let staffed = m.staffed_blocks();

    // How many sections: as many as the takers need, within the course's counts, and no
    // more than its takers can fill to the smallest size.
    let want: Vec<u32> = (0..nc)
        .map(|c| {
            let course = &m.courses[c];
            let n = takers[c].len() as u32;
            let need = match course.max {
                Some(mx) if mx > 0 => n.div_ceil(mx),
                _ => u32::from(n > 0),
            };
            let mut k = need.clamp(course.min_sections, course.max_sections.max(course.min_sections));
            while k > course.min_sections && n < course.min.saturating_mul(k) {
                k -= 1;
            }
            k.min(course.per_block.saturating_mul(staffed[c].len() as u32))
        })
        .collect();

    // Sections into blocks: the courses with the fewest blocks to go to first, then the
    // most chosen; each section where its takers clash least with what is there.
    let mut order: Vec<usize> = (0..nc).filter(|&c| want[c] > 0).collect();
    order.sort_by_key(|&c| (staffed[c].len(), core::cmp::Reverse(takers[c].len()), c));
    let mut placed = vec![vec![0u32; nb]; nc];
    let mut rooms_left: Vec<u32> = m.blocks.iter().map(|b| b.rooms.unwrap_or(u32::MAX)).collect();
    let mut in_block = vec![0u32; nb];
    let mut labs_left: Vec<Vec<u32>> = labs.iter().map(|(_, r)| vec![*r; nb]).collect();
    let mut load_left: Vec<u32> = m.teachers.iter().map(|t| t.max.unwrap_or(u32::MAX)).collect();
    let mut busy = vec![vec![false; nb]; m.teachers.len()];
    // the teachers of each course's sections in each block
    let mut staff: Vec<Vec<Vec<usize>>> = vec![vec![Vec::new(); nb]; nc];
    // every course's fewest sections first, then the rest, so no course is crowded out of
    // the sections it must have
    let passes: Vec<(usize, u32)> = order
        .iter()
        .map(|&c| (c, m.courses[c].min_sections.min(want[c])))
        .chain(order.iter().map(|&c| (c, want[c] - m.courses[c].min_sections.min(want[c]))))
        .collect();
    for &(c, count) in &passes {
        let course = &m.courses[c];
        for _ in 0..count {
            let free_teacher = |b: usize, busy: &[Vec<bool>], load_left: &[u32]| {
                // the teacher with the fewest other courses to teach, then the most sections left
                teachers_of[c]
                    .iter()
                    .copied()
                    .filter(|&t| !busy[t][b] && load_left[t] > 0 && m.teachers[t].blocks.contains(&b))
                    .min_by_key(|&t| (m.teachers[t].courses.len(), core::cmp::Reverse(load_left[t]), t))
            };
            let fits = |b: usize| {
                placed[c][b] < course.per_block
                    && rooms_left[b] > 0
                    && labs.iter().zip(&labs_left).all(|((cs, _), left)| !cs.contains(&c) || left[b] > 0)
                    && apart[c].iter().all(|&d| placed[d][b] == 0)
                    && (teachers_of[c].is_empty() || free_teacher(b, &busy, &load_left).is_some())
            };
            // takers of c that the sections already in b keep busy there, and a section of
            // c already in b (more of them in one block help no one choose)
            let clash = |b: usize| -> u64 {
                let mut x = u64::from(placed[c][b]) * takers[c].len() as u64 * 1000 / u64::from(want[c].max(1)) / 2;
                if !together.is_empty() {
                    for d in 0..nc {
                        if d != c && placed[d][b] > 0 {
                            x += u64::from(both(c, d)) * u64::from(placed[d][b]) * 1000 / u64::from(want[d].max(1));
                        }
                    }
                }
                x
            };
            let Some(b) = staffed[c].iter().copied().filter(|&b| fits(b)).min_by_key(|&b| (clash(b), in_block[b], b))
            else {
                break;
            };
            placed[c][b] += 1;
            in_block[b] += 1;
            rooms_left[b] -= 1;
            for ((cs, _), left) in labs.iter().zip(labs_left.iter_mut()) {
                if cs.contains(&c) {
                    left[b] -= 1;
                }
            }
            if let Some(t) = free_teacher(b, &busy, &load_left) {
                busy[t][b] = true;
                load_left[t] -= 1;
                staff[c][b].push(t);
            }
        }
    }

    // Students into sections: those with the fewest blocks open to them first, each the
    // most of their choices (a matching of choices to blocks with seats).
    let cap = |c: usize, k: u32| match m.courses[c].max {
        _ if k == 0 => 0,
        Some(mx) => u64::from(mx) * u64::from(k),
        None => u64::MAX,
    };
    let mut used = vec![vec![0u64; nb]; nc];
    let mut at: Vec<Vec<Option<usize>>> = m.students.iter().map(|st| vec![None; st.courses.len()]).collect();
    let mut by_options: Vec<usize> = (0..ns).collect();
    by_options.sort_by_key(|&s| {
        (m.students[s].courses.iter().map(|&c| placed[c].iter().filter(|&&k| k > 0).count()).sum::<usize>(), s)
    });
    for &s in &by_options {
        let cs = &m.students[s].courses;
        let mut owner: Vec<Option<usize>> = vec![None; nb]; // block -> choice index
        for i in 0..cs.len() {
            let mut seen = vec![false; nb];
            augment(i, cs, &placed, &used, &cap, &mut owner, &mut seen);
        }
        for (b, o) in owner.iter().enumerate() {
            if let Some(i) = *o {
                at[s][i] = Some(b);
                used[cs[i]][b] += 1;
            }
        }
    }

    // Sections too small: fewer of them where their takers are too few, none where they are
    // too few for one, as long as the course keeps its fewest sections in all; their
    // students try another block of the course with a seat where they are free.
    let mut members: Vec<Vec<Vec<usize>>> = vec![vec![Vec::new(); nb]; nc];
    for (s, st) in m.students.iter().enumerate() {
        for (i, &c) in st.courses.iter().enumerate() {
            if let Some(b) = at[s][i] {
                members[c][b].push(s);
            }
        }
    }
    for c in 0..nc {
        let course = &m.courses[c];
        for b in 0..nb {
            let (k, t) = (placed[c][b], members[c][b].len() as u32);
            if k == 0 {
                continue;
            }
            let fit = t.checked_div(course.min).map_or(k, |q| q.min(k));
            let total: u32 = placed[c].iter().sum();
            let fit = fit.max(k.saturating_sub(total.saturating_sub(course.min_sections)));
            if fit < k {
                staff[c][b].truncate(fit as usize);
                placed[c][b] = fit;
            }
            let over = (members[c][b].len() as u64).saturating_sub(cap(c, placed[c][b]));
            for _ in 0..over {
                let s = members[c][b].pop().expect("over the cap");
                let i = m.students[s].courses.iter().position(|&x| x == c).expect("chosen");
                at[s][i] = None;
            }
        }
    }
    for c in 0..nc {
        for b in 0..nb {
            used[c][b] = members[c][b].len() as u64;
        }
    }
    // every choice without a place, those just taken out included, in student order
    let loose: Vec<(usize, usize)> = (0..ns)
        .flat_map(|s| (0..m.students[s].courses.len()).map(move |i| (s, i)))
        .filter(|&(s, i)| at[s][i].is_none())
        .collect();
    for &(s, i) in &loose {
        let c = m.students[s].courses[i];
        let free = |b: usize| at[s].iter().all(|&x| x != Some(b));
        let spot = (0..nb)
            .filter(|&b| placed[c][b] > 0 && used[c][b] < cap(c, placed[c][b]) && free(b))
            .min_by_key(|&b| (used[c][b] * 1000 / u64::from(placed[c][b]), b));
        if let Some(b) = spot {
            at[s][i] = Some(b);
            used[c][b] += 1;
            members[c][b].push(s);
        }
    }

    // The plan: each block's takers of a course split as evenly as they go into its sections.
    let mut plan = Plan::default();
    for b in 0..nb {
        for c in 0..nc {
            let k = placed[c][b] as usize;
            if k == 0 {
                continue;
            }
            let mut who = members[c][b].clone();
            who.sort_unstable();
            let (each, extra) = (who.len() / k, who.len() % k);
            let mut from = 0;
            for j in 0..k {
                let n = each + usize::from(j < extra);
                plan.sections.push(Section {
                    course: c,
                    block: b,
                    teacher: staff[c][b].get(j).copied(),
                    students: who[from..from + n].to_vec(),
                });
                from += n;
            }
        }
    }
    for (s, st) in m.students.iter().enumerate() {
        for (i, &c) in st.courses.iter().enumerate() {
            if at[s][i].is_none() {
                plan.dropped.push((s, c));
            }
        }
    }
    let rep = check(m, &plan).ok()?;
    rep.feasible().then_some(plan)
}

/// Kuhn's augmenting path for choice `i` of a student with courses `cs`: a block where its
/// course has a seat, taking it from another of the student's choices that can move.
fn augment(
    i: usize,
    cs: &[usize],
    placed: &[Vec<u32>],
    used: &[Vec<u64>],
    cap: &dyn Fn(usize, u32) -> u64,
    owner: &mut [Option<usize>],
    seen: &mut [bool],
) -> bool {
    let c = cs[i];
    let nb = owner.len();
    // the emptiest of the course's blocks first, so its sections fill evenly
    let mut blocks: Vec<usize> = (0..nb).filter(|&b| placed[c][b] > 0 && used[c][b] < cap(c, placed[c][b])).collect();
    blocks.sort_by_key(|&b| (used[c][b] * 1000 / u64::from(placed[c][b]), b));
    for b in blocks {
        if seen[b] {
            continue;
        }
        seen[b] = true;
        let ok = match owner[b] {
            None => true,
            Some(j) => augment(j, cs, placed, used, cap, owner, seen),
        };
        if ok {
            owner[b] = Some(i);
            return true;
        }
    }
    false
}
