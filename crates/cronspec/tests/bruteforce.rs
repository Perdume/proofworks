//! The fast next/prev search against brute-force enumeration.
//!
//! For random expressions in every dialect, the first 32 runs after a start
//! time must equal what a plain walk over every second (Quartz) or minute
//! (the rest) of the next 8 years produces, with skipped and repeated
//! wall-clock times mapped by an independent statement of each DST policy;
//! and prev_before must walk the same runs backwards.
//!
//! CRONSPEC_BRUTE_N sets the number of expressions per dialect (default 2000;
//! `make verify-full` uses 20000).

use cronspec::civil::{Civil, days_from_civil, days_in_month, parse_datetime};
use cronspec::{Dialect, DstPolicy, Fold, Gap, LocalResult, Schedule, Zone, parse};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn int(&mut self, lo: u32, hi: u32) -> u32 {
        lo + (self.next() % (hi - lo + 1) as u64) as u32
    }
    fn p(&mut self, x: f64) -> bool {
        (self.next() % 10_000) as f64 / 10_000.0 < x
    }
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[(self.next() % v.len() as u64) as usize]
    }
}

fn elem(r: &mut Rng, lo: u32, hi: u32, nstep: bool) -> String {
    let k = r.int(0, 99);
    let a = r.int(lo, hi);
    match k {
        0..=11 => "*".into(),
        12..=24 => format!("*/{}", r.int(1, hi - lo + 1)),
        25..=29 if nstep => format!("{a}/{}", r.int(1, hi - lo + 1)),
        30..=59 => a.to_string(),
        60..=84 => format!("{a}-{}", r.int(a, hi)),
        _ => format!("{a}-{}/{}", r.int(a, hi), r.int(1, hi - lo + 1)),
    }
}

fn field(r: &mut Rng, lo: u32, hi: u32, nstep: bool, sparse: bool) -> String {
    if sparse && r.p(0.6) {
        return r.int(lo, hi).to_string();
    }
    let n = [1, 1, 1, 2, 3][r.int(0, 4) as usize];
    (0..n).map(|_| elem(r, lo, hi, nstep)).collect::<Vec<_>>().join(",")
}

fn random_expr(d: Dialect, r: &mut Rng) -> String {
    match d {
        Dialect::Cronie | Dialect::K8s | Dialect::Github => {
            let dow_hi = if d == Dialect::Cronie { 7 } else { 6 };
            let ns = d != Dialect::Cronie;
            format!(
                "{} {} {} {} {}",
                field(r, 0, 59, ns, true),
                field(r, 0, 23, ns, true),
                field(r, 1, 31, ns, false),
                field(r, 1, 12, ns, false),
                field(r, 0, dow_hi, ns, false)
            )
        }
        Dialect::Quartz | Dialect::Aws => {
            let days = if r.p(0.5) {
                let dom = if r.p(0.3) {
                    let opts = ["L", "L-2", "LW", "15W", "1W", "L-3W", "31W"];
                    let mut o: Vec<&str> = opts.to_vec();
                    if d == Dialect::Aws {
                        o = vec!["L", "15W", "1W", "28W"];
                    }
                    r.pick(&o).to_string()
                } else {
                    field(r, 1, 31, true, false)
                };
                format!("{dom} {} ?", field(r, 1, 12, true, false))
            } else {
                let dow = if r.p(0.3) {
                    format!("{}{}", r.int(1, 7), r.pick(&["L", "#1", "#2", "#4", "#5"]))
                } else if d == Dialect::Aws {
                    let a = r.int(1, 7);
                    if r.p(0.5) { a.to_string() } else { format!("{a}-{}", r.int(a, 7)) }
                } else {
                    field(r, 1, 7, true, false)
                };
                format!("? {} {dow}", field(r, 1, 12, true, false))
            };
            let year = if r.p(0.2) {
                format!(" {}-{}", r.int(2026, 2028), r.int(2028, 2034))
            } else if d == Dialect::Aws {
                " *".into()
            } else {
                String::new()
            };
            if d == Dialect::Quartz {
                format!("{} {} {} {days}{year}", field(r, 0, 59, true, true), field(r, 0, 59, true, true), field(r, 0, 23, true, true))
            } else {
                format!("{} {} {days}{year}", field(r, 0, 59, true, true), field(r, 0, 23, true, true))
            }
        }
    }
}

/// The DST policies restated from their definitions (not from next.rs).
fn fire(p: DstPolicy, wild: bool, l: i64, z: &Zone) -> Vec<i64> {
    let res = z.resolve(l);
    let (gap, fold) = match p {
        DstPolicy::Fixed { gap, fold } => (gap, fold),
        DstPolicy::Cronie => match res {
            LocalResult::Gap { before, after, .. } => {
                let mins = (after - before) / 60;
                (if mins >= 180 || (mins >= 5 && wild) { Gap::Skip } else { Gap::Transition }, Fold::Early)
            }
            LocalResult::Fold { early, late } => {
                let mins = (late - early) / 60;
                (Gap::Skip, if wild || mins >= 182 { Fold::Twice } else { Fold::Early })
            }
            LocalResult::Unique(_) => (Gap::Skip, Fold::Early),
        },
        DstPolicy::Robfig => unreachable!(),
    };
    match res {
        LocalResult::Unique(u) => vec![u],
        LocalResult::Gap { at, before, .. } => match gap {
            Gap::Skip => vec![],
            Gap::Transition => vec![at],
            Gap::Shift => vec![l - before as i64],
        },
        LocalResult::Fold { early, late } => match fold {
            Fold::Early => vec![early],
            Fold::Late => vec![late],
            Fold::Twice => vec![early, late],
        },
    }
}

/// Walk every second/minute of wall-clock time from start_local - 1 day for
/// 8 years, skipping days that cannot match, and collect runs after t0.
fn brute(s: &Schedule, z: &Zone, p: DstPolicy, t0: i64, want: usize) -> Vec<i64> {
    let (lo, _) = z.offset_span();
    let first = Civil::from_secs(t0 + lo as i64 - 86_400);
    let mut out: Vec<i64> = Vec::new();
    let end_year = first.year + 8;
    let (mut y, mut m, mut d) = (first.year, first.month, first.day);
    let wild = s.is_wildcard_job();
    let mut horizon = i64::MAX;
    while y < end_year {
        let c = Civil { year: y, month: m, day: d, hour: 0, minute: 0, second: 0 };
        let day0 = days_from_civil(y, m, d) * 86_400;
        if day0 - 2 * 86_400 > horizon {
            break;
        }
        if day_matches(s, &c) {
            for minute in 0..1440i64 {
                let l = day0 + minute * 60;
                let (h, mi) = (minute / 60, minute % 60);
                if s.hours() >> h & 1 == 0 || s.minutes() >> mi & 1 == 0 {
                    continue;
                }
                for sec in 0..60 {
                    if s.seconds() >> sec & 1 == 0 {
                        continue;
                    }
                    let cc = Civil::from_secs(l + sec);
                    if !s.matches(&cc) {
                        continue;
                    }
                    for f in fire(p, wild, l + sec, z) {
                        if f > t0 {
                            out.push(f);
                        }
                    }
                }
            }
            if out.len() >= want + 4 && horizon == i64::MAX {
                out.sort();
                horizon = out[want - 1];
            }
        }
        d += 1;
        if d > days_in_month(y, m) {
            d = 1;
            m += 1;
            if m > 12 {
                m = 1;
                y += 1;
            }
        }
    }
    out.sort();
    out.dedup();
    out.truncate(want);
    out
}

fn day_matches(s: &Schedule, c: &Civil) -> bool {
    s.months() >> c.month & 1 == 1 && s.day_mask(c.year, c.month) >> c.day & 1 == 1
}

#[test]
fn next_and_prev_match_brute_force() {
    let n: usize = std::env::var("CRONSPEC_BRUTE_N").ok().and_then(|v| v.parse().ok()).unwrap_or(2000);
    let zones = [
        Zone::utc(),
        Zone::posix("America/New_York", "EST5EDT,M3.2.0,M11.1.0").unwrap(),
        Zone::posix("Australia/Lord_Howe", "<+1030>-10:30<+11>-11,M10.1.0,M4.1.0").unwrap(),
        Zone::posix("America/Santiago", "<-04>4<-03>,M9.1.6/24,M4.1.6/24").unwrap(),
    ];
    let starts = ["2026-01-01T00:00:00Z", "2026-03-08T03:00:00Z", "2026-11-01T02:00:00Z", "2026-04-04T20:00:00Z", "2026-10-03T12:00:00Z"];
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let mut checked = 0;
    let mut runs = 0;
    for d in Dialect::ALL {
        let mut done = 0;
        let mut tries = 0;
        while done < n && tries < 20 * n {
            tries += 1;
            let e = random_expr(d, &mut r);
            let Ok(s) = parse(d, &e) else { continue };
            done += 1;
            let z = &zones[r.int(0, zones.len() as u32 - 1) as usize];
            let t0 = parse_datetime(starts[r.int(0, starts.len() as u32 - 1) as usize]).unwrap().0;
            // robfig's policy is a port of Go code, checked against Go in the
            // suites; here its wall-clock search is checked with cronie's.
            let p = if d == Dialect::K8s { DstPolicy::Fixed { gap: Gap::Skip, fold: Fold::Twice } } else { DstPolicy::of(d) };
            let want = if d == Dialect::Quartz && s.seconds().count_ones() > 20 { 12 } else { 32 };
            let b = brute(&s, z, p, t0, want);
            let mut fast = Vec::new();
            let mut t = t0;
            while fast.len() < b.len() {
                match s.next_after_with(t, z, p) {
                    Some(x) => {
                        fast.push(x);
                        t = x;
                    }
                    None => break,
                }
            }
            assert_eq!(fast, b, "{d} {e:?} in {} from {t0}", z.name());
            // prev walks the same runs back.
            for k in (1..fast.len()).rev() {
                assert_eq!(s.prev_before_with(fast[k], z, p), Some(fast[k - 1]), "{d} {e:?} prev in {}", z.name());
            }
            if let Some(&f0) = fast.first() {
                let p0 = s.prev_before_with(f0, z, p);
                assert!(p0.is_none_or(|x| x <= t0), "{d} {e:?}: prev of first run is after start");
            }
            checked += 1;
            runs += fast.len();
        }
    }
    println!("bruteforce: {checked} expressions, {runs} runs: next and prev equal brute-force enumeration");
}
