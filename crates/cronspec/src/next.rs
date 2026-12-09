//! next/prev search: a field-skipping walk over wall-clock time, then a
//! daylight-saving policy that maps each wall-clock match to instants.

use crate::civil::{Civil, days_in_month};
use crate::schedule::{Dialect, Schedule, YEAR0, YEARS};
use crate::tz::{LocalResult, Zone};

/// What happens to a wall-clock match that the clock skipped (spring
/// forward), e.g. 02:30 on the night clocks jump from 02:00 to 03:00.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    /// The run is lost.
    Skip,
    /// It runs at the instant the gap ends (03:00 in the example).
    Transition,
    /// It runs as if the old offset still held (03:30 in the example).
    Shift,
}

/// What happens to a wall-clock match that occurs twice (fall back).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// Only the first occurrence.
    Early,
    /// Only the second occurrence.
    Late,
    /// Both occurrences.
    Twice,
}

/// How a scheduler handles daylight-saving transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DstPolicy {
    /// crond's main loop (cronie `cron.c`): for clock jumps of 5 to 179
    /// minutes forward, fixed-time jobs scheduled in the gap run once when
    /// the gap ends and wildcard jobs (minute or hour field starting with
    /// `*`) are skipped; for jumps back of up to 181 minutes, fixed-time
    /// jobs run once and wildcard jobs run in both passes. Jumps of 1-4
    /// minutes run everything at the gap end; larger jumps skip (forward)
    /// or repeat (back) everything.
    Cronie,
    /// robfig/cron v3.0.1 `SpecSchedule.Next` on Go's `time` package,
    /// reproduced step by step (Kubernetes CronJob).
    Robfig,
    /// The same rule for every job.
    Fixed { gap: Gap, fold: Fold },
}

impl DstPolicy {
    /// The policy a dialect's scheduler applies.
    pub const fn of(d: Dialect) -> DstPolicy {
        match d {
            Dialect::Cronie => DstPolicy::Cronie,
            Dialect::K8s => DstPolicy::Robfig,
            // Measured against Quartz 2.5.2 getTimeAfter (research/cronspec).
            Dialect::Quartz => DstPolicy::Fixed { gap: Gap::Skip, fold: Fold::Late },
            // docs.github.com: "scheduled workflows in skipped hours advance
            // to the next valid time"; repeated hours are undocumented.
            Dialect::Github => DstPolicy::Fixed { gap: Gap::Transition, fold: Fold::Early },
            // docs.aws.amazon.com (EventBridge Scheduler): skipped in spring,
            // "runs only once, at the second 2:30 a.m." in fall.
            Dialect::Aws => DstPolicy::Fixed { gap: Gap::Skip, fold: Fold::Late },
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            DstPolicy::Cronie => "cronie",
            DstPolicy::Robfig => "robfig",
            DstPolicy::Fixed { gap, fold } => match (gap, fold) {
                (Gap::Skip, Fold::Early) => "skip/early",
                (Gap::Skip, Fold::Late) => "skip/late",
                (Gap::Skip, Fold::Twice) => "skip/twice",
                (Gap::Transition, Fold::Early) => "transition/early",
                (Gap::Transition, Fold::Late) => "transition/late",
                (Gap::Transition, Fold::Twice) => "transition/twice",
                (Gap::Shift, Fold::Early) => "shift/early",
                (Gap::Shift, Fold::Late) => "shift/late",
                (Gap::Shift, Fold::Twice) => "shift/twice",
            },
        }
    }

    /// Parse `cronie`, `robfig`, or `<skip|transition|shift>/<early|late|twice>`.
    pub fn from_name(s: &str) -> Option<DstPolicy> {
        match s {
            "cronie" => return Some(DstPolicy::Cronie),
            "robfig" => return Some(DstPolicy::Robfig),
            _ => {}
        }
        let (g, f) = s.split_once('/')?;
        let gap = match g {
            "skip" => Gap::Skip,
            "transition" => Gap::Transition,
            "shift" => Gap::Shift,
            _ => return None,
        };
        let fold = match f {
            "early" => Fold::Early,
            "late" => Fold::Late,
            "twice" => Fold::Twice,
            _ => return None,
        };
        Some(DstPolicy::Fixed { gap, fold })
    }

    /// Instants at which a wall-clock match `local` fires (0, 1 or 2).
    pub(crate) fn fire(&self, s: &Schedule, local: i64, zone: &Zone) -> ([i64; 2], usize) {
        let (gap, fold) = match *self {
            DstPolicy::Fixed { gap, fold } => (gap, fold),
            DstPolicy::Cronie | DstPolicy::Robfig => {
                let wild = s.is_wildcard_job();
                match zone.resolve(local) {
                    LocalResult::Unique(u) => return ([u, 0], 1),
                    LocalResult::Gap { before, after, .. } => {
                        let g = (after - before) / 60;
                        let gap = if matches!(self, DstPolicy::Robfig) || g >= 180 || (wild && g >= 5) { Gap::Skip } else { Gap::Transition };
                        (gap, Fold::Early)
                    }
                    LocalResult::Fold { early, late } => {
                        let o = ((late - early) / 60) as i32;
                        let fold = if matches!(self, DstPolicy::Robfig) || wild || o >= 182 { Fold::Twice } else { Fold::Early };
                        let _ = (early, late);
                        (Gap::Skip, fold)
                    }
                }
            }
        };
        match zone.resolve(local) {
            LocalResult::Unique(u) => ([u, 0], 1),
            LocalResult::Gap { at, before, .. } => match gap {
                Gap::Skip => ([0, 0], 0),
                Gap::Transition => ([at, 0], 1),
                Gap::Shift => ([local - before as i64, 0], 1),
            },
            LocalResult::Fold { early, late } => match fold {
                Fold::Early => ([early, 0], 1),
                Fold::Late => ([late, 0], 1),
                Fold::Twice => ([early, late], 2),
            },
        }
    }
}

fn next_bit(mask: u64, from: i64) -> Option<i64> {
    if !(0..64).contains(&from) {
        return None;
    }
    let m = mask >> from;
    (m != 0).then(|| from + m.trailing_zeros() as i64)
}

fn prev_bit(mask: u64, from: i64) -> Option<i64> {
    if from < 0 {
        return None;
    }
    let m = if from >= 63 { mask } else { mask & ((2u64 << from) - 1) };
    (m != 0).then(|| 63 - m.leading_zeros() as i64)
}

impl Schedule {
    fn year_bounds(&self, y: i64, forward: bool) -> Option<i64> {
        // Next (or previous) year allowed by the year field, from y.
        match &self.years {
            None => Some(y),
            Some(b) => {
                let mut k = y - YEAR0;
                while (0..YEARS as i64).contains(&k) {
                    if b[k as usize / 64] >> (k % 64) & 1 == 1 {
                        return Some(k + YEAR0);
                    }
                    k += if forward { 1 } else { -1 };
                }
                if forward && k < 0 {
                    return self.year_bounds(YEAR0, true);
                }
                if !forward && k >= YEARS as i64 {
                    return self.year_bounds(YEAR0 + YEARS as i64 - 1, false);
                }
                None
            }
        }
    }

    /// The first wall-clock time strictly after `after` (seconds, local
    /// time written as UTC) that matches every field. `None` if the
    /// expression never matches again (checked over a full 400-year
    /// Gregorian cycle).
    pub fn next_local(&self, after: i64) -> Option<i64> {
        let c = Civil::from_secs(after.checked_add(1)?);
        let (mut y, mut mo, mut d, mut h, mut mi, mut s) = (c.year, c.month as i64, c.day as i64, c.hour as i64, c.minute as i64, c.second as i64);
        let limit = y + 401;
        loop {
            if y > limit {
                return None;
            }
            let ny = self.year_bounds(y, true)?;
            if ny != y {
                (y, mo, d, h, mi, s) = (ny, 1, 1, 0, 0, 0);
                continue;
            }
            match next_bit(self.mon as u64, mo) {
                None => {
                    (y, mo, d, h, mi, s) = (y + 1, 1, 1, 0, 0, 0);
                    continue;
                }
                Some(m) if m != mo => (mo, d, h, mi, s) = (m, 1, 0, 0, 0),
                _ => {}
            }
            let mask = self.day_mask(y, mo as u32) as u64;
            match next_bit(mask, d) {
                None => {
                    (mo, d, h, mi, s) = (mo + 1, 1, 0, 0, 0);
                    continue;
                }
                Some(x) if x != d => (d, h, mi, s) = (x, 0, 0, 0),
                _ => {}
            }
            match next_bit(self.hour as u64, h) {
                None => {
                    (d, h, mi, s) = (d + 1, 0, 0, 0);
                    continue;
                }
                Some(x) if x != h => (h, mi, s) = (x, 0, 0),
                _ => {}
            }
            match next_bit(self.min, mi) {
                None => {
                    (h, mi, s) = (h + 1, 0, 0);
                    continue;
                }
                Some(x) if x != mi => (mi, s) = (x, 0),
                _ => {}
            }
            match next_bit(self.sec, s) {
                None => {
                    (mi, s) = (mi + 1, 0);
                    continue;
                }
                Some(x) => s = x,
            }
            let c = Civil { year: y, month: mo as u32, day: d as u32, hour: h as u32, minute: mi as u32, second: s as u32 };
            return Some(c.to_secs());
        }
    }

    /// The last wall-clock time strictly before `before` that matches.
    pub fn prev_local(&self, before: i64) -> Option<i64> {
        let c = Civil::from_secs(before.checked_sub(1)?);
        let (mut y, mut mo, mut d, mut h, mut mi, mut s) = (c.year, c.month as i64, c.day as i64, c.hour as i64, c.minute as i64, c.second as i64);
        let limit = y - 401;
        loop {
            if y < limit {
                return None;
            }
            let py = self.year_bounds(y, false)?;
            if py != y {
                (y, mo, d, h, mi, s) = (py, 12, 31, 23, 59, 59);
                continue;
            }
            match prev_bit(self.mon as u64, mo) {
                None => {
                    (y, mo, d, h, mi, s) = (y - 1, 12, 31, 23, 59, 59);
                    continue;
                }
                Some(m) if m != mo => (mo, d, h, mi, s) = (m, 31, 23, 59, 59),
                _ => {}
            }
            let dim = days_in_month(y, mo as u32) as i64;
            if d > dim {
                (d, h, mi, s) = (dim, 23, 59, 59);
            }
            let mask = self.day_mask(y, mo as u32) as u64;
            match prev_bit(mask, d) {
                None => {
                    if mo == 1 {
                        (y, mo) = (y - 1, 12);
                    } else {
                        mo -= 1;
                    }
                    (d, h, mi, s) = (31, 23, 59, 59);
                    continue;
                }
                Some(x) if x != d => (d, h, mi, s) = (x, 23, 59, 59),
                _ => {}
            }
            match prev_bit(self.hour as u64, h) {
                None => {
                    (d, h, mi, s) = (d - 1, 23, 59, 59);
                    if d == 0 {
                        if mo == 1 {
                            (y, mo) = (y - 1, 12);
                        } else {
                            mo -= 1;
                        }
                        d = 31;
                    }
                    continue;
                }
                Some(x) if x != h => (h, mi, s) = (x, 59, 59),
                _ => {}
            }
            match prev_bit(self.min, mi) {
                None => {
                    (h, mi, s) = (h - 1, 59, 59);
                    if h < 0 {
                        (d, h) = (d - 1, 23);
                        if d == 0 {
                            if mo == 1 {
                                (y, mo) = (y - 1, 12);
                            } else {
                                mo -= 1;
                            }
                            d = 31;
                        }
                    }
                    continue;
                }
                Some(x) if x != mi => (mi, s) = (x, 59),
                _ => {}
            }
            match prev_bit(self.sec, s) {
                None => {
                    (mi, s) = (mi - 1, 59);
                    if mi < 0 {
                        (h, mi) = (h - 1, 59);
                        if h < 0 {
                            (d, h) = (d - 1, 23);
                            if d == 0 {
                                if mo == 1 {
                                    (y, mo) = (y - 1, 12);
                                } else {
                                    mo -= 1;
                                }
                                d = 31;
                            }
                        }
                    }
                    continue;
                }
                Some(x) => s = x,
            }
            let c = Civil { year: y, month: mo as u32, day: d as u32, hour: h as u32, minute: mi as u32, second: s as u32 };
            return Some(c.to_secs());
        }
    }

    /// Next run strictly after instant `t` in `zone` under the dialect's
    /// own daylight-saving policy.
    pub fn next_after(&self, t: i64, zone: &Zone) -> Option<i64> {
        self.next_after_with(t, zone, DstPolicy::of(self.dialect))
    }

    /// Previous run strictly before instant `t`.
    pub fn prev_before(&self, t: i64, zone: &Zone) -> Option<i64> {
        self.prev_before_with(t, zone, DstPolicy::of(self.dialect))
    }

    pub fn next_after_with(&self, t: i64, zone: &Zone, policy: DstPolicy) -> Option<i64> {
        if policy == DstPolicy::Robfig {
            // Away from offset changes robfig's walk finds the plain next
            // wall-clock match (within its five-year limit); only near a
            // transition does its Go time.Date arithmetic change the answer.
            let off = zone.offset_at(t) as i64;
            if let Some(l) = self.next_local(t + off) {
                let cand = l - off;
                let in_limit = Civil::from_secs(l).year <= Civil::from_secs(t + 1 + off).year + 5;
                if in_limit && (zone.is_fixed() || zone.transitions(t - 2 * 86_400, cand + 2 * 86_400).is_empty()) {
                    return Some(cand);
                }
            }
            return crate::robfig::next(self, t, zone);
        }
        let (lo, hi) = zone.offset_span();
        // Every run f(L) of a wall-clock match L satisfies
        // L - hi <= f(L) <= L - lo, which bounds the candidates.
        let mut l = t + lo as i64;
        let mut best: Option<i64> = None;
        let mut first = true;
        while let Some(cand) = self.next_local(l) {
            if let Some(b) = best {
                if cand - hi as i64 > b {
                    break;
                }
            }
            let (f, n) = policy.fire(self, cand, zone);
            for &x in &f[..n] {
                if x > t && best.is_none_or(|b| x < b) {
                    best = Some(x);
                }
            }
            if let (true, false, Some(b)) = (first, zone.is_fixed(), best) {
                first = false;
                // No offset change near the answer: runs are monotonic in
                // wall-clock time and the first candidate wins.
                if zone.transitions(t - 2 * 86_400, b + 2 * 86_400).is_empty() {
                    break;
                }
            }
            l = cand;
        }
        best
    }

    pub fn prev_before_with(&self, t: i64, zone: &Zone, policy: DstPolicy) -> Option<i64> {
        if policy == DstPolicy::Robfig {
            return crate::robfig::prev(self, t, zone);
        }
        let (lo, hi) = zone.offset_span();
        let mut l = t + hi as i64;
        let mut best: Option<i64> = None;
        let mut first = true;
        while let Some(cand) = self.prev_local(l) {
            if let Some(b) = best {
                if cand - (lo as i64) < b {
                    break;
                }
            }
            let (f, n) = policy.fire(self, cand, zone);
            for &x in &f[..n] {
                if x < t && best.is_none_or(|b| x > b) {
                    best = Some(x);
                }
            }
            if let (true, false, Some(b)) = (first, zone.is_fixed(), best) {
                first = false;
                if zone.transitions(b - 2 * 86_400, t + 2 * 86_400).is_empty() {
                    break;
                }
            }
            l = cand;
        }
        best
    }

    /// Runs after `t`, in order.
    pub fn iter_after<'a>(&'a self, t: i64, zone: &'a Zone) -> impl Iterator<Item = i64> + 'a {
        let policy = DstPolicy::of(self.dialect);
        let mut cur = t;
        core::iter::from_fn(move || {
            let n = self.next_after_with(cur, zone, policy)?;
            cur = n;
            Some(n)
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{Dialect, Zone, parse};
    use alloc::format;
    use alloc::string::String;

    /// The fast path of the robfig policy must agree with the full port of
    /// robfig's walk everywhere, including around 30- and 60-minute changes.
    #[test]
    fn robfig_fast_path_matches_port() {
        let zones = [
            Zone::posix("America/New_York", "EST5EDT,M3.2.0,M11.1.0").unwrap(),
            Zone::posix("Australia/Lord_Howe", "<+1030>-10:30<+11>-11,M10.1.0,M4.1.0").unwrap(),
            Zone::posix("America/Santiago", "<-04>4<-03>,M9.1.6/24,M4.1.6/24").unwrap(),
            Zone::utc(),
        ];
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let mut checked = 0;
        for _ in 0..400 {
            let pick = |r: u64, opts: &[&str]| String::from(opts[r as usize % opts.len()]);
            let min = pick(rnd(6), &["0", "30", "*/15", "*", "5,35", "59"]);
            let hour = pick(rnd(7), &["0", "1", "2", "*", "1-3", "0,2", "23"]);
            let dom = pick(rnd(5), &["*", "1", "15", "*/2", "29"]);
            let mon = pick(rnd(4), &["*", "2", "3,4,10,11", "*/3"]);
            let dow = pick(rnd(5), &["*", "0", "1-5", "6", "*/2"]);
            let e = format!("{min} {hour} {dom} {mon} {dow}");
            let s = parse(Dialect::K8s, &e).unwrap();
            let z = &zones[rnd(zones.len() as u64) as usize];
            // Start somewhere in 2026-2027, half the time in the three days
            // before an offset change.
            let mut t = 1_767_225_600 + rnd(2 * 365) as i64 * 86_400 + rnd(86_400) as i64;
            if rnd(2) == 0 {
                if let Some(&(at, _, _)) = z.transitions(t, t + 400 * 86_400).first() {
                    t = at - rnd(3 * 86_400) as i64;
                }
            }
            for _ in 0..8 {
                let fast = s.next_after_with(t, z, super::DstPolicy::Robfig);
                let port = crate::robfig::next(&s, t, z);
                assert_eq!(fast, port, "{e} in {} after {t}", z.name());
                checked += 1;
                match port {
                    Some(n) => t = n,
                    None => break,
                }
            }
        }
        assert!(checked > 2000);
    }
}
