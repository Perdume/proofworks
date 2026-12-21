//! Stage 2: which room each room proctor of a slot watches, and as 정 or 부. A minimum-cost
//! perfect matching per slot (Hungarian method): a teacher is never put in a room the rules
//! keep them from; among the rest it prefers rooms they have not had yet and the role they
//! have held less. Slots go in time order, so "had yet" means earlier in the exam.
//!
//! The stage-1 model carries Hall's condition for each slot (see
//! [`crate::model::hall_cuts`]); when a case it does not cover leaves a teacher with no
//! room, [`assign`] returns the set of teachers that cannot all be placed (König), which
//! becomes one more clause, and stage 1 runs again.
#![allow(clippy::needless_range_loop)] // index loops over parallel tables (rooms, teachers) read clearer here

use crate::model::post_role;
use crate::problem::{Duty, Place, Problem, Role};

/// Teachers of slot `slot` of whom at most `bound` may watch rooms (a Hall violator).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    /// Slot.
    pub slot: usize,
    /// Teachers whose allowed rooms all lie in a set with `bound` posts.
    pub who: Vec<usize>,
    /// Posts in that set.
    pub bound: usize,
}

const FORBIDDEN: i64 = 1 << 40;
/// Moving a teacher off the room post they held in the previous timetable (바뀐 곳만
/// 고치기): more than all other costs of a slot, a slot's worth still far below FORBIDDEN.
const MOVED: i64 = 1 << 28;

/// Minimum-cost perfect matching of a square matrix: `out[row] = column`.
pub fn hungarian(cost: &[Vec<i64>]) -> Vec<usize> {
    let n = cost.len();
    if n == 0 {
        return Vec::new();
    }
    // potentials method (1-based), O(n^3)
    let inf = i64::MAX / 4;
    let mut u = vec![0i64; n + 1];
    let mut v = vec![0i64; n + 1];
    let mut pm = vec![0usize; n + 1]; // column -> row
    let mut way = vec![0usize; n + 1];
    for i in 1..=n {
        pm[0] = i;
        let mut j0 = 0usize;
        let mut minv = vec![inf; n + 1];
        let mut used = vec![false; n + 1];
        loop {
            used[j0] = true;
            let i0 = pm[j0];
            let mut delta = inf;
            let mut j1 = 0usize;
            for j in 1..=n {
                if !used[j] {
                    let cur = cost[i0 - 1][j - 1] - u[i0] - v[j];
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            for j in 0..=n {
                if used[j] {
                    u[pm[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if pm[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            pm[j0] = pm[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }
    let mut out = vec![0usize; n];
    for j in 1..=n {
        if pm[j] > 0 {
            out[pm[j] - 1] = j - 1;
        }
    }
    out
}

fn mix(seed: u64, a: usize, b: usize, c: usize) -> i64 {
    let mut x = seed ^ ((a as u64) << 40) ^ ((b as u64) << 20) ^ c as u64 ^ 0x51_7CC1_B727_220A;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) % 97) as i64
}

/// Turn stage-1 choices (`room[t][s]`, `hall[t][s]`) into duties, rooms matched per slot.
pub fn assign(p: &Problem, room: &[Vec<bool>], hall: &[Vec<Option<usize>>]) -> Result<Vec<Duty>, Cut> {
    let nt = p.teachers.len();
    // 바뀐 곳만 고치기: who was in which room post in the previous timetable
    let mut was: Vec<Vec<Option<(usize, Role)>>> = vec![vec![None; p.slots.len()]; nt];
    for d in &p.from {
        if let Place::Room(r) = d.place {
            was[d.teacher][d.slot] = Some((r, d.role));
        }
    }
    let mut times = vec![vec![0i64; p.rooms.len()]; nt];
    let mut chief = vec![0i64; nt];
    let mut asst = vec![0i64; nt];
    let mut out: Vec<Duty> = Vec::new();
    for s in 0..p.slots.len() {
        for t in 0..nt {
            if let Some(h) = hall[t][s] {
                out.push(Duty { slot: s, place: Place::Hall(h), role: Role::Hall, teacher: t });
            }
        }
        // posts left after the locks
        let mut posts: Vec<(usize, Role)> = Vec::new();
        for r in 0..p.rooms.len() {
            for k in 0..p.room_size(s, r) {
                posts.push((r, post_role(p, s, r, k)));
            }
        }
        let mut locked_teachers: Vec<usize> = Vec::new();
        for l in p.locks.iter().filter(|l| l.slot == s) {
            if let Place::Room(r) = l.place {
                if let Some(i) = posts.iter().position(|&(pr, role)| pr == r && role == l.role) {
                    posts.remove(i);
                }
                locked_teachers.push(l.teacher);
                out.push(*l);
            }
        }
        let who: Vec<usize> = (0..nt).filter(|&t| room[t][s] && !locked_teachers.contains(&t)).collect();
        if who.len() != posts.len() {
            // the model and the locks disagree (cannot happen after the checks); report the
            // whole slot so the caller stops
            return Err(Cut { slot: s, who: Vec::new(), bound: posts.len() });
        }
        let ok = |t: usize, r: usize, role: Role| p.post_ok(t, s, r, role);
        let w = p.weights;
        let cost: Vec<Vec<i64>> = who
            .iter()
            .map(|&t| {
                posts
                    .iter()
                    .map(|&(r, role)| {
                        if !ok(t, r, role) {
                            return FORBIDDEN;
                        }
                        let held = if role == Role::Chief { chief[t] } else { asst[t] };
                        let moved = if was[t][s].is_some_and(|x| x != (r, role)) { MOVED } else { 0 };
                        moved + (w.repeat as i64 * times[t][r] + w.role as i64 * held) * 100 + mix(p.seed, t, r, s)
                    })
                    .collect()
            })
            .collect();
        let m = hungarian(&cost);
        if m.iter().enumerate().any(|(i, &j)| cost[i][j] >= FORBIDDEN) {
            return Err(violator(p, s, &who, &posts, &locked_teachers));
        }
        for (i, &j) in m.iter().enumerate() {
            let t = who[i];
            let (r, role) = posts[j];
            times[t][r] += 1;
            if role == Role::Chief {
                chief[t] += 1;
            } else {
                asst[t] += 1;
            }
            out.push(Duty { slot: s, place: Place::Room(r), role, teacher: t });
        }
        // locked room duties count for later slots too
        for l in p.locks.iter().filter(|l| l.slot == s) {
            if let Place::Room(r) = l.place {
                times[l.teacher][r] += 1;
                if l.role == Role::Chief {
                    chief[l.teacher] += 1;
                } else {
                    asst[l.teacher] += 1;
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

/// A Hall violator of slot `s` (König from a teacher left unmatched), widened to every
/// teacher whose allowed posts lie in the same set (a parent's are 부감독 posts only).
fn violator(p: &Problem, s: usize, who: &[usize], posts: &[(usize, Role)], locked: &[usize]) -> Cut {
    let adj: Vec<Vec<usize>> = who.iter().map(|&t| (0..posts.len()).filter(|&j| p.post_ok(t, s, posts[j].0, posts[j].1)).collect()).collect();
    let mut owner: Vec<Option<usize>> = vec![None; posts.len()];
    fn augment(i: usize, adj: &[Vec<usize>], owner: &mut [Option<usize>], seen: &mut [bool]) -> bool {
        for &j in &adj[i] {
            if seen[j] {
                continue;
            }
            seen[j] = true;
            if owner[j].is_none_or(|k| augment(k, adj, owner, seen)) {
                owner[j] = Some(i);
                return true;
            }
        }
        false
    }
    let mut free = None;
    for i in 0..who.len() {
        let mut seen = vec![false; posts.len()];
        if !augment(i, &adj, &mut owner, &mut seen) && free.is_none() {
            free = Some(i);
        }
    }
    let Some(free) = free else {
        return Cut { slot: s, who: Vec::new(), bound: posts.len() };
    };
    let mut in_z = vec![false; who.len()];
    let mut post_seen = vec![false; posts.len()];
    let mut stack = vec![free];
    in_z[free] = true;
    while let Some(i) = stack.pop() {
        for &j in &adj[i] {
            if !post_seen[j] {
                post_seen[j] = true;
                if let Some(k) = owner[j] {
                    if !in_z[k] {
                        in_z[k] = true;
                        stack.push(k);
                    }
                }
            }
        }
    }
    // the posts reached: everyone whose open posts all lie there is in the set (a teacher
    // reaches all posts of a room, so for teachers alone these are whole rooms)
    let bound = post_seen.iter().filter(|b| **b).count();
    let wide: Vec<usize> = (0..p.teachers.len()).filter(|t| !locked.contains(t)).filter(|&t| (0..posts.len()).all(|j| post_seen[j] || !p.post_ok(t, s, posts[j].0, posts[j].1))).collect();
    Cut { slot: s, who: wide, bound }
}

/// Whether every slot's room proctors (`room[t][s]`) can be given rooms under the rules
/// that are on (`homeroom(s)`, `subject(s)`, a parent's own `teacher(t)`: their child's
/// class) and the locks that are on (`lock(i)`): a maximum matching per slot (Kuhn). A
/// parent takes only 부감독 posts whatever is on. Used to confirm that a clash is minimal.
pub fn matchable(p: &Problem, room: &[Vec<bool>], homeroom: &dyn Fn(usize) -> bool, subject: &dyn Fn(usize) -> bool, lock: &dyn Fn(usize) -> bool, teacher: &dyn Fn(usize) -> bool) -> bool {
    use crate::problem::SubjectRule;
    for s in 0..p.slots.len() {
        let mut posts: Vec<(usize, Role)> = Vec::new();
        for r in 0..p.rooms.len() {
            for k in 0..p.room_size(s, r) {
                posts.push((r, post_role(p, s, r, k)));
            }
        }
        let mut locked: Vec<usize> = Vec::new();
        for (i, l) in p.locks.iter().enumerate() {
            if l.slot == s && lock(i) {
                if let Place::Room(r) = l.place {
                    if let Some(k) = posts.iter().position(|&x| x == (r, l.role)) {
                        posts.remove(k);
                        locked.push(l.teacher);
                    }
                }
            }
        }
        let who: Vec<usize> = (0..p.teachers.len()).filter(|&t| room[t][s] && !locked.contains(&t)).collect();
        let ok = |t: usize, (r, role): (usize, Role)| {
            if p.teachers[t].parent {
                return role == Role::Assistant && !(teacher(t) && p.is_homeroom(t, s, r));
            }
            !(subject(s) && p.own_subject == SubjectRule::Grade && p.subject_blocks_room(t, s, r)) && !(homeroom(s) && p.homeroom && p.is_homeroom(t, s, r))
        };
        let adj: Vec<Vec<usize>> = who.iter().map(|&t| (0..posts.len()).filter(|&j| ok(t, posts[j])).collect()).collect();
        let mut owner: Vec<Option<usize>> = vec![None; posts.len()];
        fn augment(i: usize, adj: &[Vec<usize>], owner: &mut [Option<usize>], seen: &mut [bool]) -> bool {
            for &j in &adj[i] {
                if seen[j] {
                    continue;
                }
                seen[j] = true;
                if owner[j].is_none_or(|k| augment(k, adj, owner, seen)) {
                    owner[j] = Some(i);
                    return true;
                }
            }
            false
        }
        for i in 0..who.len() {
            let mut seen = vec![false; posts.len()];
            if !augment(i, &adj, &mut owner, &mut seen) {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hungarian_small() {
        let c = vec![vec![4, 1, 3], vec![2, 0, 5], vec![3, 2, 2]];
        let m = hungarian(&c);
        let total: i64 = m.iter().enumerate().map(|(i, &j)| c[i][j]).sum();
        assert_eq!(total, 5);
        // every permutation of 4 against brute force
        let c = vec![vec![7, 3, 9, 1], vec![2, 8, 4, 6], vec![5, 5, 1, 9], vec![3, 6, 2, 8]];
        let m = hungarian(&c);
        let total: i64 = m.iter().enumerate().map(|(i, &j)| c[i][j]).sum();
        let mut best = i64::MAX;
        for a in 0..4 {
            for b in 0..4 {
                for d in 0..4 {
                    for e in 0..4 {
                        let v = [a, b, d, e];
                        if (0..4).all(|x| (0..4).filter(|&y| v[y] == x).count() == 1) {
                            best = best.min(c[0][a] + c[1][b] + c[2][d] + c[3][e]);
                        }
                    }
                }
            }
        }
        assert_eq!(total, best);
    }
}
