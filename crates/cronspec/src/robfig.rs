//! robfig/cron v3.0.1 `SpecSchedule.Next`, step for step, on an emulation of
//! the parts of Go's `time` package it touches (`time.Date` normalisation of
//! skipped and repeated wall-clock times, `AddDate`, `Add`, `Truncate`).
//! Kubernetes computes CronJob schedule times with this function.

use crate::civil::{Civil, days_from_civil};
use crate::schedule::{DOM_STAR, DOW_STAR, Schedule};
use crate::tz::Zone;

fn fields(t: i64, z: &Zone) -> Civil {
    Civil::from_secs(t + z.offset_at(t) as i64)
}

/// Go `time.Date(y, m, d, h, mi, s, 0, loc)` including out-of-range field
/// normalisation and Go's choice of instant for skipped/repeated times.
fn go_date(z: &Zone, y: i64, m: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    let m0 = m - 1;
    let y = y + m0.div_euclid(12);
    let m = m0.rem_euclid(12) + 1;
    let unix = (days_from_civil(y, m as u32, 1) + d - 1) * 86_400 + h * 3600 + mi * 60 + s;
    let (mut off, start, end) = z.period(unix);
    if off != 0 {
        let utc = unix - off as i64;
        if utc < start || utc >= end {
            off = z.offset_at(utc);
        }
    }
    unix - off as i64
}

fn day_matches(s: &Schedule, c: &Civil) -> bool {
    let dom = s.dom >> c.day & 1 == 1;
    let dow = s.dow >> c.weekday() & 1 == 1;
    if s.stars & (DOM_STAR | DOW_STAR) != 0 { dom && dow } else { dom || dow }
}

pub(crate) fn next(s: &Schedule, t: i64, z: &Zone) -> Option<i64> {
    let mut t = t + 1;
    let mut added = false;
    let year_limit = fields(t, z).year + 5;
    'wrap: loop {
        let c = fields(t, z);
        if c.year > year_limit {
            return None;
        }
        while s.mon >> fields(t, z).month & 1 == 0 {
            let c = fields(t, z);
            if !added {
                added = true;
                t = go_date(z, c.year, c.month as i64, 1, 0, 0, 0);
            }
            let c = fields(t, z);
            t = go_date(z, c.year, c.month as i64 + 1, c.day as i64, c.hour as i64, c.minute as i64, c.second as i64);
            if fields(t, z).month == 1 {
                continue 'wrap;
            }
        }
        while !day_matches(s, &fields(t, z)) {
            let c = fields(t, z);
            if !added {
                added = true;
                t = go_date(z, c.year, c.month as i64, c.day as i64, 0, 0, 0);
            }
            let c = fields(t, z);
            t = go_date(z, c.year, c.month as i64, c.day as i64 + 1, c.hour as i64, c.minute as i64, c.second as i64);
            let h = fields(t, z).hour as i64;
            if h != 0 {
                if h > 12 {
                    t += (24 - h) * 3600;
                } else {
                    t -= h * 3600;
                }
            }
            if fields(t, z).day == 1 {
                continue 'wrap;
            }
        }
        while s.hour >> fields(t, z).hour & 1 == 0 {
            if !added {
                added = true;
                let c = fields(t, z);
                t = go_date(z, c.year, c.month as i64, c.day as i64, c.hour as i64, 0, 0);
            }
            t += 3600;
            if fields(t, z).hour == 0 {
                continue 'wrap;
            }
        }
        while s.min >> fields(t, z).minute & 1 == 0 {
            if !added {
                added = true;
                t = t.div_euclid(60) * 60;
            }
            t += 60;
            if fields(t, z).minute == 0 {
                continue 'wrap;
            }
        }
        while s.sec >> fields(t, z).second & 1 == 0 {
            if !added {
                added = true;
            }
            t += 1;
            if fields(t, z).second == 0 {
                continue 'wrap;
            }
        }
        return Some(t);
    }
}

/// robfig has no `Prev`; this returns the last run before `t` of the
/// sequence `Next` produces when started shortly before `t`.
pub(crate) fn prev(s: &Schedule, t: i64, z: &Zone) -> Option<i64> {
    for w in [3_600i64, 86_400, 32 * 86_400, 400 * 86_400, 6 * 366 * 86_400] {
        let mut x = t - w;
        let mut last = None;
        while let Some(f) = next(s, x, z) {
            if f >= t {
                break;
            }
            last = Some(f);
            x = f;
        }
        if last.is_some() {
            return last;
        }
    }
    None
}
