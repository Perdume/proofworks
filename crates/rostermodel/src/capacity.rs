//! Before solving: are there enough people at all? A counting bound a SAT solver is bad at.
//!
//! The bound is sound: every roster that keeps the hard rules misses at least
//! [`Capacity::bound`] person-shifts of the `cover` minimums. When the cover rules are hard
//! and the bound is positive, no roster exists, and the report says why in numbers.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::json::{self, Value};
use crate::model::{Days, Kind, Mask, Model, ModelError};

/// Need and supply on one day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayNeed {
    /// Day (numbered from 1).
    pub day: u32,
    /// People needed on working shifts (sum of `cover` minimums over disjoint shift sets).
    pub needed: u64,
    /// People who may work that day under the hard rules.
    pub available: u64,
}

/// Result of [`capacity`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capacity {
    /// Person-shifts the `cover` minimums need over the period.
    pub needed: u64,
    /// Most working days the people can give under the hard rules.
    pub available: u64,
    /// Each day.
    pub per_day: Vec<DayNeed>,
    /// Lower bound on the missing person-shifts of any roster that keeps the hard rules.
    pub bound: u64,
    /// Some `cover` rule with a minimum is hard (then `bound > 0` means no roster exists).
    pub cover_hard: bool,
}

impl Capacity {
    /// One sentence for the user, e.g. "필요한 근무 620칸, 할 수 있는 근무 최대 575칸: 최소
    /// 45칸 부족".
    pub fn message(&self) -> String {
        if self.bound == 0 {
            format!("필요한 근무 {}칸, 할 수 있는 근무 최대 {}칸: 인원은 충분합니다", self.needed, self.available)
        } else {
            let short_days = self.per_day.iter().filter(|d| d.needed > d.available).count();
            let mut s = format!(
                "필요한 근무 {}칸, 할 수 있는 근무 최대 {}칸: 최소 {}칸 부족",
                self.needed, self.available, self.bound
            );
            if short_days > 0 {
                s.push_str(&format!(" (사람이 모자란 날 {short_days}일)"));
            }
            if self.cover_hard {
                s.push_str(". 필요 인원을 '가능하면'으로 바꾸면 부족분을 보여 주는 근무표를 만들 수 있습니다");
            }
            s
        }
    }

    /// The report as a JSON value.
    pub fn to_value(&self) -> Value {
        let days = self
            .per_day
            .iter()
            .map(|d| {
                json::obj([
                    ("day", json::int(d.day)),
                    ("needed", json::int(d.needed)),
                    ("available", json::int(d.available)),
                ])
            })
            .collect();
        json::obj([
            ("needed", json::int(self.needed)),
            ("available", json::int(self.available)),
            ("bound", json::int(self.bound)),
            ("cover_hard", Value::Bool(self.cover_hard)),
            ("message", json::s(&self.message())),
            ("per_day", Value::Arr(days)),
        ])
    }
}

/// Compare what the `cover` minimums need with what the people can give.
///
/// Need on a day: the largest minimums of `cover` rules on working shifts that count every
/// person, picked greedily over disjoint shift sets. Supply of a person: the period minus the
/// days the hard rules keep them off (a hard `count` minimum on non-working shifts, hard
/// requests for a day off, `cannot` covering every working shift), and at most a hard
/// `count` maximum over all working shifts.
pub fn capacity(m: &Model) -> Result<Capacity, ModelError> {
    m.validate()?;
    let work = m.work_mask();
    let np = m.people.len();
    let nd = m.days as usize;
    // forced_off[p][d]: person p cannot work on day d under the hard rules.
    let mut forced_off = alloc::vec![false; np * nd];
    let mut min_off = alloc::vec![0u64; np];
    let mut max_work = alloc::vec![m.days as u64; np];
    for (p, person) in m.people.iter().enumerate() {
        if work & !person.cannot == 0 {
            forced_off[p * nd..(p + 1) * nd].fill(true);
        }
    }
    let mut cover_hard = false;
    for r in &m.rules {
        if r.weight.is_some() {
            continue;
        }
        match &r.kind {
            Kind::Request { who, day, shifts, want } => {
                // Hard: the cell must be in `shifts` (or out of it). Off if that leaves no work.
                let allowed: Mask = if *want { *shifts } else { m.all_mask() & !*shifts };
                if allowed & work & !m.people[*who].cannot == 0 {
                    forced_off[*who * nd + (*day as usize - 1)] = true;
                }
            }
            Kind::Count { shifts, min, max, days } => {
                for p in 0..np {
                    if !m.applies(r, p) {
                        continue;
                    }
                    if *shifts & work == 0 {
                        min_off[p] = min_off[p].max(*min as u64);
                    }
                    if let (Some(x), Days::All) = (max, days) {
                        if work & !*shifts == 0 {
                            max_work[p] = max_work[p].min(*x as u64);
                        }
                    }
                }
            }
            Kind::Cover { min, .. } if *min > 0 => cover_hard = true,
            _ => {}
        }
    }
    let mut available = 0u64;
    for p in 0..np {
        let forced = forced_off[p * nd..(p + 1) * nd].iter().filter(|&&x| x).count() as u64;
        let free = (m.days as u64).saturating_sub(forced.max(min_off[p]));
        available += free.min(max_work[p]);
    }
    // Cover rules that count everyone on working shifts, biggest minimum first.
    let mut covers: Vec<(u32, Mask, &Days)> = Vec::new();
    for r in &m.rules {
        if r.weight == Some(0) || r.people.is_some() || r.grade.is_some() {
            continue;
        }
        if let Kind::Cover { shifts, min, days, .. } = &r.kind {
            if *min > 0 && *shifts & !work == 0 {
                covers.push((*min, *shifts, days));
            }
        }
    }
    covers.sort_by_key(|c| core::cmp::Reverse(c.0));
    let mut per_day = Vec::with_capacity(nd);
    let mut needed = 0u64;
    let mut short_days = 0u64;
    for d in 0..m.days {
        let mut used: Mask = 0;
        let mut need = 0u64;
        for (min, mask, days) in &covers {
            if m.selects(days, d) && used & mask == 0 {
                used |= mask;
                need += *min as u64;
            }
        }
        let avail = (0..np).filter(|&p| !forced_off[p * nd + d as usize]).count() as u64;
        short_days += need.saturating_sub(avail);
        needed += need;
        per_day.push(DayNeed { day: d + 1, needed: need, available: avail });
    }
    let bound = needed.saturating_sub(available).max(short_days);
    Ok(Capacity { needed, available, per_day, bound, cover_hard })
}
