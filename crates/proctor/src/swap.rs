//! 맞바꾸기 찾기: who could take one duty off a teacher's hands with every rule kept. A
//! teacher asks to be let off a duty (a meeting, a class trip, a clash only they know of);
//! the 교무 teacher needs the people to ask. The holder is to be free in that period, so
//! every other teacher (or parent) free then may cover the duty (they take it, its holder
//! does one fewer) or swap (they take it and hand the holder one of their duties in a
//! period where the holder is free). Changing rooms within the period is the table's own
//! edit (pick someone on duty then), not an offer here. Each such timetable goes
//! through the independent checker ([`crate::check`]); those that keep every rule are
//! listed with what they do to the fair shares ([`cost`]), the fairest first.

use crate::check::{self, Tally};
use crate::model;
use crate::problem::{Duty, Problem};

/// One way to take a duty off its holder's hands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Who takes the duty.
    pub teacher: usize,
    /// The duty they hand the holder in exchange (an index into the duties), or `None`:
    /// they cover it.
    pub back: Option<usize>,
    /// The cost of the fair shares after it less the cost before ([`cost`]): below 0 the
    /// timetable is fairer, 0 as fair.
    pub delta: i64,
}

/// What the cost of the counts depends on, worked out once for a problem.
struct Shares {
    /// Each teacher's fair share of the posts ([`model::targets`]).
    tau: Vec<f64>,
    /// Posts in all, in 1st periods, in last periods, in corridors; and the posts the
    /// teachers fill (corridors are theirs alone).
    total: f64,
    first: f64,
    last: f64,
    halls: f64,
    teachers: f64,
    /// Per teacher, the slots with posts they could take: all, 1st, last. And the corridor
    /// posts there are.
    open: Vec<[usize; 3]>,
    hall_posts: usize,
}

impl Shares {
    fn of(p: &Problem) -> Shares {
        let ns = p.slots.len();
        let posts = |s: usize| p.posts(s) as f64;
        let cap = model::caps(p);
        let open = (0..p.teachers.len())
            .map(|t| {
                let n = |f: &dyn Fn(usize) -> bool| (0..ns).filter(|&s| f(s) && !p.away(t, s) && p.posts(s) > 0).count();
                [n(&|_| true), n(&|s| p.is_first(s)), n(&|s| p.is_last(s))]
            })
            .collect();
        Shares {
            tau: model::targets(p, &cap),
            total: (0..ns).map(posts).sum(),
            first: (0..ns).filter(|&s| p.is_first(s)).map(posts).sum(),
            last: (0..ns).filter(|&s| p.is_last(s)).map(posts).sum(),
            halls: (0..ns).map(|s| (0..p.halls.len()).map(|h| p.hall_need(s, h)).sum::<usize>() as f64).sum(),
            teachers: model::teacher_posts(p) as f64,
            open,
            hall_posts: (0..ns).map(|s| (0..p.halls.len()).filter(|&h| p.hall_need(s, h) > 0).count()).sum(),
        }
    }

    fn cost(&self, p: &Problem, tally: &[Tally]) -> u64 {
        if self.total == 0.0 {
            return 0;
        }
        let w = p.weights;
        // the n-th one over the share's ceiling weighs n times the weight (up to what can be)
        let over = |x: usize, share: f64, weight: u64, n: usize| -> u64 {
            let hi = (share - 1e-9).ceil().max(0.0) as usize;
            if weight == 0 || n == 0 || hi >= n {
                return 0;
            }
            (hi + 1..=x).map(|k| weight * (k - hi) as u64).sum()
        };
        let mut cost = 0;
        for (t, x) in tally.iter().enumerate().take(p.teachers.len()) {
            if p.teachers[t].reduce >= 100 || p.teachers[t].parent {
                continue;
            }
            let tau = self.tau[t];
            let [n, nf, nl] = self.open[t];
            let hi = (tau - 1e-9).ceil().max(0.0) as usize;
            let lo = (tau + 1e-9).floor().max(0.0) as usize;
            if w.fair > 0 && n > 0 {
                cost += (hi + 1..=x.count.min(n)).map(|k| w.fair * (k - hi) as u64).sum::<u64>();
                cost += (x.count + 1..=lo.min(n)).map(|k| w.fair * (lo - k + 1) as u64).sum::<u64>();
            }
            cost += over(x.first, tau * self.first / self.total, w.edge, nf);
            cost += over(x.last, tau * self.last / self.total, w.edge, nl);
            let hall = if self.teachers > 0.0 { tau * self.halls / self.teachers } else { 0.0 };
            cost += over(x.hall, hall, w.hall, self.hall_posts);
        }
        cost
    }
}

/// The cost of a timetable's counts (the checker's tally) against the fair shares, as the
/// solver counts it: the n-th duty over or under a teacher's share weighs n times the
/// fair weight, 1st and last periods and corridors over their shares likewise (the 정·부
/// and same-room preferences are the matching's, not counted here).
pub fn cost(p: &Problem, tally: &[Tally]) -> u64 {
    Shares::of(p).cost(p, tally)
}

/// Every way to take duty `k` off its holder's hands, leaving them free in its period, that
/// keeps every rule: another teacher free then covers it, or takes it and hands back one
/// of their own duties in a period where the holder is free. The fairest first, then swaps
/// before covers, then by teacher and duty. Empty when `k` is not a duty or nothing keeps
/// every rule (a timetable that already breaks one gets only what mends it).
pub fn offers(p: &Problem, duties: &[Duty], k: usize) -> Vec<Offer> {
    let Some(&d) = duties.get(k) else { return Vec::new() };
    let (a, s) = (d.teacher, d.slot);
    let shares = Shares::of(p);
    let base = shares.cost(p, &check::check(p, duties).tally) as i64;
    let at = |t: usize, slot: usize| duties.iter().position(|x| x.teacher == t && x.slot == slot);
    let mut out = Vec::new();
    let mut work = duties.to_vec();
    let mut keep = |b: usize, back: Option<usize>, work: &mut Vec<Duty>| {
        work[k].teacher = b;
        if let Some(e) = back {
            work[e].teacher = a;
        }
        let r = check::check(p, work);
        if r.ok() {
            out.push(Offer { teacher: b, back, delta: shares.cost(p, &r.tally) as i64 - base });
        }
        work[k] = duties[k];
        if let Some(e) = back {
            work[e] = duties[e];
        }
    };
    for b in (0..p.teachers.len()).filter(|&b| b != a && !p.away(b, s) && at(b, s).is_none()) {
        keep(b, None, &mut work);
        for e in (0..duties.len()).filter(|&e| duties[e].teacher == b) {
            let t = duties[e].slot;
            if !p.away(a, t) && at(a, t).is_none() {
                keep(b, Some(e), &mut work);
            }
        }
    }
    out.sort_by_key(|o| (o.delta, o.back.is_none(), o.teacher, o.back));
    out
}
