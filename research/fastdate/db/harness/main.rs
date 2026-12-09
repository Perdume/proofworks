//! fastdate-db: the date/time conversion functions of PostgreSQL, SQLite, DuckDB and
//! MariaDB, compiled from their release sources (../upstream, cut by ../extract.py),
//! checked against fastdate's proved calendar kernel on every input of their ranges.
//!
//!   fastdate-db full    every input (a few minutes on 4 threads; results/full.txt)
//!   fastdate-db quick   windows around every boundary + a strided sample (seconds; results/quick.txt)
//!
//! Each check classifies every input as `ok` (the calendar's answer), `rejected` (the
//! function reports an error or SQL NULL) or `wrong` (it returns a different value).
//! It prints the largest interval around the documented range on which every input
//! is `ok`, and what the function does on the first input outside that interval on
//! each side. Timing goes to stderr; stdout is deterministic.
use fastdate::{civil_from_days, days_from_civil};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

unsafe extern "C" {
    fn fd_pg_date2j(y: i32, m: i32, d: i32) -> i32;
    fn fd_pg_j2date(jd: i32, out: *mut i32);
    fn fd_pg_is_valid_julian(y: i32, m: i32, d: i32) -> i32;
    fn fd_pg_is_valid_date(d: i64) -> i32;
    fn fd_pg_dt2time(t: i64, out: *mut i32);
    fn fd_pg_time2t(h: i32, m: i32, s: i32, f: i32) -> i64;
    fn fd_pg_timestamp2tm(dt: i64, out: *mut i32) -> i32;
    fn fd_pg_tm2timestamp(inp: *const i32, result: *mut i64) -> i32;
    fn fd_pg_const(which: i32) -> i64;

    fn fd_sqlite_compute_jd(y: i32, m: i32, d: i32, hms: i32, h: i32, mi: i32, s: f64, ijd: *mut i64) -> i32;
    fn fd_sqlite_compute_ymd(ijd: i64, out: *mut i32) -> i32;
    fn fd_sqlite_compute_hms(ijd: i64, out: *mut i32, s: *mut f64);

    fn fd_duck_convert(days: i32, out: *mut i32);
    fn fd_duck_try_from_date(y: i32, m: i32, d: i32, days: *mut i32) -> i32;
    fn fd_duck_time_convert(micros: i64, out: *mut i32);
    fn fd_duck_from_time(h: i32, m: i32, s: i32, us: i32) -> i64;
    fn fd_duck_timestamp_convert(ts: i64, days: *mut i32, micros: *mut i64) -> i32;
    fn fd_duck_try_from_datetime(days: i32, micros: i64, ts: *mut i64) -> i32;

    fn fd_maria_calc_daynr(y: u32, m: u32, d: u32) -> std::ffi::c_long;
    fn fd_maria_get_date_from_daynr(daynr: std::ffi::c_long, out: *mut u32) -> i32;
    fn fd_maria_days_in_year(y: u32) -> u32;
}

// ---------------------------------------------------------------------------------
// Oracle: fastdate's kernel, proved on +-1.89e12 years (crates/fastdate/PROOF.md).

const DAY_US: i64 = 86_400_000_000;
const DAY_MS: i64 = 86_400_000;
/// Julian day number of 1970-01-01.
const JD_UNIX: i64 = 2_440_588;

fn civil(days: i64) -> (i64, i64, i64) {
    let (y, m, d) = civil_from_days(days);
    (y, m as i64, d as i64)
}
fn days(y: i64, m: i64, d: i64) -> i64 {
    days_from_civil(y, m as u8, d as u8)
}
fn ymd((y, m, d): (i64, i64, i64)) -> String {
    format!("{y}-{m:02}-{d:02}")
}
fn hmsf(t: i64, unit: i64) -> (i64, i64, i64, i64) {
    let s = t / unit;
    (s / 3600, s / 60 % 60, s % 60, t % unit)
}

// ---------------------------------------------------------------------------------
// Scanning

const OK: u8 = 0;
const REJECTED: u8 = 1;
const WRONG: u8 = 2;
/// quick mode: the stride sample skips inputs the boundary windows already cover
const SKIP: u8 = 3;

#[derive(Clone, Debug)]
struct Acc {
    n: u64,
    rejected: u64,
    wrong: u64,
    rejected_doc: u64,
    wrong_doc: u64,
    /// largest non-ok input below the documented range, smallest above it
    below: Option<i64>,
    above: Option<i64>,
    first_wrong: Option<i64>,
    last_wrong: Option<i64>,
    /// the first non-ok inputs inside the documented range (at most DOC_LIST per chunk)
    doc_list: Vec<i64>,
}

const DOC_LIST: usize = 256;

impl Acc {
    fn new() -> Acc {
        Acc { n: 0, rejected: 0, wrong: 0, rejected_doc: 0, wrong_doc: 0, below: None, above: None, first_wrong: None, last_wrong: None, doc_list: Vec::new() }
    }
    fn merge(&mut self, o: &Acc) {
        self.n += o.n;
        self.rejected += o.rejected;
        self.wrong += o.wrong;
        self.rejected_doc += o.rejected_doc;
        self.wrong_doc += o.wrong_doc;
        self.below = self.below.max(o.below);
        self.above = match (self.above, o.above) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        self.first_wrong = match (self.first_wrong, o.first_wrong) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        self.last_wrong = self.last_wrong.max(o.last_wrong);
        self.doc_list.extend_from_slice(&o.doc_list);
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
}

/// Classifies `lo, lo+step, ..., <= hi` in parallel.
fn scan(lo: i64, hi: i64, step: i64, doc: (i64, i64), f: &(dyn Fn(i64) -> u8 + Sync)) -> Acc {
    if hi < lo {
        return Acc::new();
    }
    let total = ((hi as i128 - lo as i128) / step as i128 + 1) as u64;
    // small domains (one element = a whole second of microseconds) still spread over every thread
    let ch: u64 = (total / (threads() as u64 * 64)).clamp(1, 1 << 18);
    let chunks = total.div_ceil(ch);
    let next = AtomicU64::new(0);
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads())
            .map(|_| {
                sc.spawn(|| {
                    let mut acc = Acc::new();
                    loop {
                        let c = next.fetch_add(1, Ordering::Relaxed);
                        if c >= chunks {
                            break;
                        }
                        let a = c * ch;
                        let b = (a + ch).min(total);
                        for k in a..b {
                            let x = (lo as i128 + k as i128 * step as i128) as i64;
                            let r = f(x);
                            if r == SKIP {
                                continue;
                            }
                            acc.n += 1;
                            if r == OK {
                                continue;
                            }
                            let in_doc = x >= doc.0 && x <= doc.1;
                            if in_doc && acc.doc_list.len() < DOC_LIST {
                                acc.doc_list.push(x);
                            }
                            if r == WRONG {
                                acc.wrong += 1;
                                acc.wrong_doc += in_doc as u64;
                                acc.first_wrong = Some(acc.first_wrong.map_or(x, |v| v.min(x)));
                                acc.last_wrong = Some(acc.last_wrong.map_or(x, |v| v.max(x)));
                            } else {
                                acc.rejected += 1;
                                acc.rejected_doc += in_doc as u64;
                            }
                            if x < doc.0 {
                                acc.below = Some(acc.below.map_or(x, |v| v.max(x)));
                            }
                            if x > doc.1 {
                                acc.above = Some(acc.above.map_or(x, |v| v.min(x)));
                            }
                        }
                    }
                    acc
                })
            })
            .collect();
        let mut acc = Acc::new();
        for h in hs {
            acc.merge(&h.join().unwrap());
        }
        acc
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Full,
    Quick,
}

/// One check: its domain, documented range, classifier and a describer for single inputs.
struct Check<'a> {
    name: &'a str,
    input: &'a str,
    lo: i64,
    hi: i64,
    doc: (i64, i64),
    doc_text: String,
    /// extra points whose neighbourhoods quick mode scans exhaustively (the boundaries full mode finds)
    marks: &'a [i64],
    /// inputs behind one domain element (quick mode shrinks its sample by this factor)
    weight: i64,
    f: &'a (dyn Fn(i64) -> u8 + Sync),
    show: &'a dyn Fn(i64) -> String,
}

const QUICK_STRIDE: i64 = 1_000_003;
const QUICK_WINDOW: i64 = 1 << 16;

fn run(mode: Mode, c: &Check, out: &mut String) {
    let t0 = Instant::now();
    let acc = match mode {
        Mode::Full => scan(c.lo, c.hi, 1, c.doc, c.f),
        Mode::Quick => {
            let samples = (4096 / c.weight).max(8);
            let window = QUICK_WINDOW / c.weight;
            let mut pts = vec![c.lo, c.hi, c.doc.0, c.doc.1, 0];
            pts.extend_from_slice(c.marks);
            pts.sort();
            pts.dedup();
            let mut wins: Vec<(i64, i64)> = vec![];
            let mut last_hi = i64::MIN;
            for p in pts {
                let a = p.saturating_sub(window).max(c.lo).max(last_hi.saturating_add(1));
                let b = p.saturating_add(window).min(c.hi);
                if a <= b {
                    wins.push((a, b));
                    last_hi = b;
                }
            }
            let mut acc = Acc::new();
            for &(a, b) in &wins {
                acc.merge(&scan(a, b, 1, c.doc, c.f));
            }
            let outside = |x: i64| if wins.iter().any(|&(a, b)| a <= x && x <= b) { SKIP } else { (c.f)(x) };
            acc.merge(&scan(c.lo, c.hi, QUICK_STRIDE.min((c.hi - c.lo) / samples + 1), c.doc, &outside));
            acc
        }
    };
    let el = t0.elapsed().as_secs_f64();
    eprintln!("{:<22} {:>14} inputs {:>8.2} s", c.name, acc.n, el);
    let _ = writeln!(out, "== {}", c.name);
    let _ = writeln!(out, "inputs     {} in {}..={} ({} checked{})", c.input, c.lo, c.hi, acc.n, if mode == Mode::Quick { ", windows + stride sample" } else { "" });
    let _ = writeln!(out, "documented {}..={} {}: {} wrong, {} rejected", c.doc.0, c.doc.1, c.doc_text, acc.wrong_doc, acc.rejected_doc);
    let a = acc.below.map_or(c.lo, |v| v + 1);
    let b = acc.above.map_or(c.hi, |v| v - 1);
    if acc.wrong_doc + acc.rejected_doc == 0 {
        let _ = writeln!(
            out,
            "all ok on  {}..={}{}{}",
            a,
            b,
            if acc.below.is_none() { " (lower end = scan bound)" } else { "" },
            if acc.above.is_none() { " (upper end = scan bound)" } else { "" }
        );
    } else {
        // runs of non-ok inputs inside the documented range
        let mut v = acc.doc_list.clone();
        v.sort();
        v.dedup();
        let mut runs: Vec<(i64, i64)> = vec![];
        for x in v {
            match runs.last_mut() {
                Some(r) if r.1 + 1 == x => r.1 = x,
                _ => runs.push((x, x)),
            }
        }
        let full = (acc.doc_list.len() as u64) == acc.wrong_doc + acc.rejected_doc;
        let _ = writeln!(out, "not ok in documented range: {} run(s){}", runs.len(), if full { "" } else { " (first ones listed)" });
        for (p, q) in runs.iter().take(16) {
            let _ = writeln!(out, "  {p}..={q}: {} .. {}", (c.show)(*p), (c.show)(*q));
        }
        let below = if a < c.doc.0 { format!("{}..={}", a, c.doc.0 - 1) } else { "none".into() };
        let above = if b > c.doc.1 { format!("{}..={}", c.doc.1 + 1, b) } else { "none".into() };
        let _ = writeln!(out, "ok beyond  the documented range: below {below}, above {above}");
    }
    if let Some(x) = acc.below {
        let _ = writeln!(out, "below      {x}: {}", (c.show)(x));
    }
    if let Some(x) = acc.above {
        let _ = writeln!(out, "above      {x}: {}", (c.show)(x));
    }
    let _ = writeln!(out, "totals     {} wrong, {} rejected", acc.wrong, acc.rejected);
    if let (Some(f), Some(l)) = (acc.first_wrong, acc.last_wrong) {
        let _ = writeln!(out, "wrong from {f}: {}", (c.show)(f));
        let _ = writeln!(out, "wrong to   {l}: {}", (c.show)(l));
    }
    out.push('\n');
}

// ---------------------------------------------------------------------------------
// PostgreSQL

fn pg_j2date(jd: i32) -> (i64, i64, i64) {
    let mut o = [0i32; 3];
    unsafe { fd_pg_j2date(jd, o.as_mut_ptr()) };
    (o[0] as i64, o[1] as i64, o[2] as i64)
}
fn pg_ts2tm(dt: i64) -> Option<[i32; 7]> {
    let mut o = [0i32; 7];
    (unsafe { fd_pg_timestamp2tm(dt, o.as_mut_ptr()) } == 0).then_some(o)
}
fn pg_tm2ts(t: [i32; 7]) -> Option<i64> {
    let mut r = 0i64;
    (unsafe { fd_pg_tm2timestamp(t.as_ptr(), &mut r) } == 0).then_some(r)
}

fn postgres(mode: Mode, out: &mut String) {
    let j2000 = unsafe { fd_pg_const(0) };
    let date_end = unsafe { fd_pg_const(1) };
    let ts_end_jd = unsafe { fd_pg_const(2) };
    let min_ts = unsafe { fd_pg_const(3) };
    let end_ts = unsafe { fd_pg_const(4) };
    assert_eq!(unsafe { fd_pg_const(5) }, DAY_US);
    let cal = |jd: i64| civil(jd - JD_UNIX);
    let doc_date = (0, date_end - 1);
    let doc_text = format!("({} ..= {}, \"4713 BC .. 5874897 AD\")", ymd(cal(0)), ymd(cal(date_end - 1)));

    let f = |jd: i64| if pg_j2date(jd as i32) == cal(jd) { OK } else { WRONG };
    let show = |jd: i64| format!("j2date gives {}, calendar {}", ymd(pg_j2date(jd as i32)), ymd(cal(jd)));
    run(mode, &Check { name: "pg.j2date", input: "Julian day jd (int)", lo: i32::MIN as i64, hi: i32::MAX as i64, doc: doc_date, doc_text: doc_text.clone(), weight: 1, marks: &[-32044, -32045], f: &f, show: &show }, out);

    let f = |jd: i64| {
        let (y, m, d) = cal(jd);
        if unsafe { fd_pg_date2j(y as i32, m as i32, d as i32) } as i64 == jd { OK } else { WRONG }
    };
    let show = |jd: i64| {
        let (y, m, d) = cal(jd);
        format!("date2j({}) = {}, calendar {jd}", ymd((y, m, d)), unsafe { fd_pg_date2j(y as i32, m as i32, d as i32) })
    };
    run(mode, &Check { name: "pg.date2j", input: "every date whose Julian day fits int", lo: i32::MIN as i64, hi: i32::MAX as i64, doc: doc_date, doc_text: doc_text.clone(), weight: 1, marks: &[-32045], f: &f, show: &show }, out);

    // date_in: IS_VALID_JULIAN(y, m, d), then date2j, then IS_VALID_DATE.
    let accepted = |jd: i64| {
        let (y, m, d) = cal(jd);
        let (y, m, d) = (y as i32, m as i32, d as i32);
        unsafe { fd_pg_is_valid_julian(y, m, d) != 0 && fd_pg_is_valid_date(fd_pg_date2j(y, m, d) as i64 - j2000) != 0 }
    };
    let f = |jd: i64| if accepted(jd) { OK } else { REJECTED };
    let show = |jd: i64| format!("{} {}", ymd(cal(jd)), if accepted(jd) { "accepted" } else { "rejected (date out of range)" });
    run(mode, &Check { name: "pg.date_in_range", input: "every date whose Julian day fits int", lo: i32::MIN as i64, hi: i32::MAX as i64, doc: doc_date, doc_text: doc_text.clone(), weight: 1, marks: &[], f: &f, show: &show }, out);

    // timestamp2tm (UTC): two instants per day, the first and the last microsecond.
    let kmin = i64::MIN.div_euclid(DAY_US);
    let kmax = i64::MAX.div_euclid(DAY_US);
    let doc_ts = (-j2000, ts_end_jd - j2000 - 1);
    let ts_text = format!("(days from 2000-01-01; {} ..= {}, \"4713 BC .. 294276 AD\")", ymd(cal(0)), ymd(cal(ts_end_jd - 1)));
    let ends = |k: i64| -> [i64; 2] {
        let a = (k as i128 * DAY_US as i128).max(i64::MIN as i128) as i64;
        let b = (k as i128 * DAY_US as i128 + DAY_US as i128 - 1).min(i64::MAX as i128) as i64;
        [a, b]
    };
    let ts_expect = |dt: i64| -> [i32; 7] {
        let k = dt.div_euclid(DAY_US);
        let t = dt.rem_euclid(DAY_US);
        let (y, m, d) = cal(k + j2000);
        let (h, mi, s, f) = hmsf(t, 1_000_000);
        [y as i32, m as i32, d as i32, h as i32, mi as i32, s as i32, f as i32]
    };
    let f = |k: i64| {
        let mut worst = OK;
        for dt in ends(k) {
            worst = worst.max(match pg_ts2tm(dt) {
                None => REJECTED,
                Some(v) if v == ts_expect(dt) => OK,
                Some(_) => WRONG,
            });
        }
        worst
    };
    let show = |k: i64| {
        let dt = ends(k)[0];
        match pg_ts2tm(dt) {
            None => format!("timestamp2tm({dt}) = -1 (timestamp out of range); calendar {:?}", ts_expect(dt)),
            Some(v) => format!("timestamp2tm({dt}) = {v:?}; calendar {:?}", ts_expect(dt)),
        }
    };
    run(mode, &Check { name: "pg.timestamp2tm", input: "day k (first and last microsecond)", lo: kmin, hi: kmax, doc: doc_ts, doc_text: ts_text.clone(), weight: 1, marks: &[], f: &f, show: &show }, out);

    // tm2timestamp: every date whose Julian day fits int, at 00:00:00 and 23:59:59.999999.
    let f = |jd: i64| {
        let (y, m, d) = cal(jd);
        let mut worst = OK;
        for (h, mi, s, fs) in [(0, 0, 0, 0), (23, 59, 59, 999_999)] {
            let want = (jd - j2000) as i128 * DAY_US as i128 + ((h * 60 + mi) * 60 + s) as i128 * 1_000_000 + fs as i128;
            worst = worst.max(match pg_tm2ts([y as i32, m as i32, d as i32, h, mi, s, fs]) {
                None => REJECTED,
                Some(v) if v as i128 == want => OK,
                Some(_) => WRONG,
            });
        }
        worst
    };
    let show = |jd: i64| {
        let (y, m, d) = cal(jd);
        match pg_tm2ts([y as i32, m as i32, d as i32, 0, 0, 0, 0]) {
            None => format!("tm2timestamp({} 00:00:00) = -1 (timestamp out of range)", ymd((y, m, d))),
            Some(v) => format!("tm2timestamp({} 00:00:00) = {v}; calendar {}", ymd((y, m, d)), (jd - j2000) as i128 * DAY_US as i128),
        }
    };
    let doc_tsj = (0, ts_end_jd - 1);
    run(mode, &Check { name: "pg.tm2timestamp", input: "every date whose Julian day fits int", lo: i32::MIN as i64, hi: i32::MAX as i64, doc: doc_tsj, doc_text: format!("({} ..= {})", ymd(cal(0)), ymd(cal(ts_end_jd - 1))), weight: 1, marks: &[], f: &f, show: &show }, out);

    // Exact range ends of the timestamp type.
    let _ = writeln!(out, "== pg.timestamp ends");
    for dt in [i64::MIN, min_ts - 1, min_ts, end_ts - 1, end_ts, i64::MAX] {
        let _ = writeln!(out, "timestamp2tm({dt}) = {:?}  IS_VALID_TIMESTAMP = {}", pg_ts2tm(dt), (min_ts..end_ts).contains(&dt));
    }
    out.push('\n');

    // Time of day, every microsecond: the domain is the second of the day, each
    // check runs its 1,000,000 microseconds with the expected fields counted up.
    let f = |sec: i64| {
        let (h, m, s) = ((sec / 3600) as i32, (sec / 60 % 60) as i32, (sec % 60) as i32);
        let base = sec * 1_000_000;
        let mut o = [0i32; 4];
        for us in 0..1_000_000i32 {
            let t = base + us as i64;
            unsafe { fd_pg_dt2time(t, o.as_mut_ptr()) };
            if o != [h, m, s, us] || unsafe { fd_pg_time2t(h, m, s, us) } != t {
                return WRONG;
            }
        }
        OK
    };
    let show = |sec: i64| {
        let mut o = [0i32; 4];
        unsafe { fd_pg_dt2time(sec * 1_000_000, o.as_mut_ptr()) };
        format!("dt2time gives {o:?}, calendar {:?}", hmsf(sec * 1_000_000, 1_000_000))
    };
    run(mode, &Check { name: "pg.dt2time+time2t", input: "second of the day (all 1,000,000 microseconds each)", lo: 0, hi: 86_399, doc: (0, 86_399), doc_text: "(00:00:00 ..= 23:59:59.999999)".into(), weight: 1_000_000, marks: &[], f: &f, show: &show }, out);
}

// ---------------------------------------------------------------------------------
// SQLite: iJD = Julian day * 86400000 (milliseconds), JD 0.0 = -4713-11-24 12:00:00.

const SQLITE_MAX_IJD: i64 = 464_269_060_799_999;

fn sqlite_ymd(ijd: i64) -> Option<(i64, i64, i64)> {
    let mut o = [0i32; 3];
    (unsafe { fd_sqlite_compute_ymd(ijd, o.as_mut_ptr()) } == 0).then_some((o[0] as i64, o[1] as i64, o[2] as i64))
}
fn sqlite_jd(y: i64, m: i64, d: i64, hms: Option<(i32, i32, f64)>) -> Option<i64> {
    let mut r = 0i64;
    let (h, mi, s) = hms.unwrap_or((0, 0, 0.0));
    (unsafe { fd_sqlite_compute_jd(y as i32, m as i32, d as i32, hms.is_some() as i32, h, mi, s, &mut r) } == 0).then_some(r)
}

fn sqlite(mode: Mode, out: &mut String) {
    let cal = |jd: i64| civil(jd - JD_UNIX);
    // The day with Julian day number jd runs from iJD jd*DAY_MS - DAY_MS/2 to jd*DAY_MS + DAY_MS/2 - 1.
    let first = |jd: i64| jd * DAY_MS - DAY_MS / 2;
    let last = |jd: i64| jd * DAY_MS + DAY_MS / 2 - 1;
    let doc = (days(0, 1, 1) + JD_UNIX, days(9999, 12, 31) + JD_UNIX);
    let doc_text = "(0000-01-01 ..= 9999-12-31)".to_string();
    let lo = days(-4713, 1, 1) + JD_UNIX - 400;
    let hi = days(10000, 12, 31) + JD_UNIX;

    let f = |jd: i64| {
        let mut worst = OK;
        for ijd in [first(jd), last(jd)] {
            worst = worst.max(match sqlite_ymd(ijd) {
                None => REJECTED,
                Some(v) if v == cal(jd) => OK,
                Some(_) => WRONG,
            });
        }
        worst
    };
    let show = |jd: i64| {
        let p = |ijd: i64| sqlite_ymd(ijd).map_or("NULL".to_string(), ymd);
        format!("computeYMD(iJD {}) = {}, computeYMD(iJD {}) = {}; calendar {}", first(jd), p(first(jd)), last(jd), p(last(jd)), ymd(cal(jd)))
    };
    run(mode, &Check { name: "sqlite.computeYMD", input: "Julian day number (first and last ms)", lo, hi, doc, doc_text: doc_text.clone(), weight: 1, marks: &[], f: &f, show: &show }, out);

    let f = |jd: i64| {
        let (y, m, d) = cal(jd);
        match sqlite_jd(y, m, d, None) {
            None => REJECTED,
            Some(v) if v == first(jd) => OK,
            Some(_) => WRONG,
        }
    };
    let show = |jd: i64| {
        let (y, m, d) = cal(jd);
        format!("computeJD({}) = {}; calendar {}", ymd((y, m, d)), sqlite_jd(y, m, d, None).map_or("error".into(), |v| v.to_string()), first(jd))
    };
    run(mode, &Check { name: "sqlite.computeJD", input: "every date (Julian day number)", lo, hi, doc, doc_text: doc_text.clone(), weight: 1, marks: &[], f: &f, show: &show }, out);

    // date('Y-M-D'): computeJD then computeYMD.
    let f = |jd: i64| {
        let (y, m, d) = cal(jd);
        match sqlite_jd(y, m, d, None).and_then(sqlite_ymd) {
            None => REJECTED,
            Some(v) if v == (y, m, d) => OK,
            Some(_) => WRONG,
        }
    };
    let show = |jd: i64| {
        let (y, m, d) = cal(jd);
        format!("date('{}') = {}", ymd((y, m, d)), sqlite_jd(y, m, d, None).and_then(sqlite_ymd).map_or("NULL".into(), ymd))
    };
    run(mode, &Check { name: "sqlite.date_roundtrip", input: "every date (Julian day number)", lo, hi, doc, doc_text: doc_text.clone(), weight: 1, marks: &[], f: &f, show: &show }, out);

    // Day-of-month overflow: SQLite accepts DD up to 31 in every month and rolls over.
    let ylo = -4713i64;
    let idx = |x: i64| (ylo + x / (12 * 31), x / 31 % 12 + 1, x % 31 + 1);
    let f = |x: i64| {
        let (y, m, d) = idx(x);
        match sqlite_jd(y, m, d, None) {
            None => REJECTED,
            Some(v) if v == first(days(y, m, 1) + d - 1 + JD_UNIX) => OK,
            Some(_) => WRONG,
        }
    };
    let show = |x: i64| {
        let (y, m, d) = idx(x);
        format!("computeJD({y}-{m:02}-{d:02}) = {:?}", sqlite_jd(y, m, d, None))
    };
    let n = (9999 - ylo + 1) * 12 * 31;
    run(mode, &Check { name: "sqlite.computeJD_dd31", input: "(Y, M, D) with Y -4713..=9999, D 1..=31 (index)", lo: 0, hi: n - 1, doc: (0, n - 1), doc_text: "(every Y-M-D the parser accepts)".into(), weight: 1, marks: &[], f: &f, show: &show }, out);

    // Time of day, every millisecond, both directions. The text parser builds
    // s = SS + (FFF / 1000.0); computeJD adds (sqlite3_int64)(s*1000 + 0.5).
    let base = 2_451_545i64; // 2000-01-01
    let f = |ms: i64| {
        let mut o = [0i32; 4];
        let mut s = 0f64;
        unsafe { fd_sqlite_compute_hms(first(base) + ms, o.as_mut_ptr(), &mut s) };
        let (h, m, sec, _) = hmsf(ms, 1000);
        let fwd = o == [h as i32, m as i32, sec as i32, (ms % 60_000) as i32];
        // parseHhMmSs: ms = ((d1*10.0 + d2)*10.0 + d3) (exact), ms /= 1000.0, s = SS + ms
        let sp = sec as f64 + (ms % 1000) as f64 / 1000.0;
        let back = sqlite_jd(2000, 1, 1, Some((h as i32, m as i32, sp))) == Some(first(base) + ms);
        if fwd && back { OK } else { WRONG }
    };
    let show = |ms: i64| {
        let mut o = [0i32; 4];
        let mut s = 0f64;
        unsafe { fd_sqlite_compute_hms(first(base) + ms, o.as_mut_ptr(), &mut s) };
        format!("computeHMS gives h,m,(int)s,(int)(1000s+.5) = {o:?} (s = {s:?})")
    };
    run(mode, &Check { name: "sqlite.computeHMS+JD", input: "millisecond of the day", lo: 0, hi: DAY_MS - 1, doc: (0, DAY_MS - 1), doc_text: "(00:00:00.000 ..= 23:59:59.999)".into(), weight: 1, marks: &[], f: &f, show: &show }, out);

    let _ = writeln!(out, "== sqlite.iJD ends");
    for ijd in [-1, 0, DAY_MS / 2 - 1, DAY_MS / 2, SQLITE_MAX_IJD, SQLITE_MAX_IJD + 1] {
        let mut o = [0i32; 4];
        let mut s = 0f64;
        unsafe { fd_sqlite_compute_hms(ijd, o.as_mut_ptr(), &mut s) };
        let _ = writeln!(out, "iJD {ijd}: computeYMD {}, computeHMS {:02}:{:02}:{:06.3}", sqlite_ymd(ijd).map_or("NULL".into(), ymd), o[0], o[1], s);
    }
    out.push('\n');
}

// ---------------------------------------------------------------------------------
// DuckDB: date_t = int32 days since 1970-01-01, +-(2^31-1) are +-infinity;
// timestamp_t = int64 microseconds, +-(2^63-1) are +-infinity.

fn duck_convert(d: i32) -> (i64, i64, i64) {
    let mut o = [0i32; 3];
    unsafe { fd_duck_convert(d, o.as_mut_ptr()) };
    (o[0] as i64, o[1] as i64, o[2] as i64)
}
fn duck_from_date(y: i64, m: i64, d: i64) -> Option<i32> {
    let mut r = 0i32;
    (unsafe { fd_duck_try_from_date(y as i32, m as i32, d as i32, &mut r) } != 0).then_some(r)
}

fn duckdb(mode: Mode, out: &mut String) {
    let dmin = -(i32::MAX as i64) + 1;
    let dmax = i32::MAX as i64 - 1;
    let doc = (dmin, dmax);
    let doc_text = format!("({} ..= {}, \"5877642-06-25 (BC) .. 5881580-07-10\")", ymd(civil(dmin)), ymd(civil(dmax)));

    let f = |x: i64| if duck_convert(x as i32) == civil(x) { OK } else { WRONG };
    let show = |x: i64| format!("Date::Convert gives {}, calendar {}", ymd(duck_convert(x as i32)), ymd(civil(x)));
    run(mode, &Check { name: "duckdb.Date::Convert", input: "date_t days (int32)", lo: i32::MIN as i64, hi: i32::MAX as i64, doc, doc_text: doc_text.clone(), weight: 1, marks: &[], f: &f, show: &show }, out);

    let f = |x: i64| {
        let (y, m, d) = civil(x);
        match duck_from_date(y, m, d) {
            None => REJECTED,
            Some(v) if v as i64 == x => OK,
            Some(_) => WRONG,
        }
    };
    let show = |x: i64| {
        let (y, m, d) = civil(x);
        format!("TryFromDate({}) = {:?}", ymd((y, m, d)), duck_from_date(y, m, d))
    };
    run(mode, &Check { name: "duckdb.Date::TryFromDate", input: "every date whose day count fits int32", lo: i32::MIN as i64, hi: i32::MAX as i64, doc, doc_text: doc_text.clone(), weight: 1, marks: &[], f: &f, show: &show }, out);

    // Time of day, every microsecond (24:00:00 included): per second, as for PostgreSQL.
    let f = |sec: i64| {
        let (h, m, s) = ((sec / 3600) as i32, (sec / 60 % 60) as i32, (sec % 60) as i32);
        let base = sec * 1_000_000;
        let n = if sec == 86_400 { 1 } else { 1_000_000 };
        let mut o = [0i32; 4];
        for us in 0..n {
            let t = base + us as i64;
            unsafe { fd_duck_time_convert(t, o.as_mut_ptr()) };
            if o != [h, m, s, us] || unsafe { fd_duck_from_time(h, m, s, us) } != t {
                return WRONG;
            }
        }
        OK
    };
    let show = |sec: i64| {
        let mut o = [0i32; 4];
        unsafe { fd_duck_time_convert(sec * 1_000_000, o.as_mut_ptr()) };
        format!("Time::Convert gives {o:?}")
    };
    run(mode, &Check { name: "duckdb.Time::Convert+FromTime", input: "second of the day (all 1,000,000 microseconds each; 24:00:00)", lo: 0, hi: 86_400, doc: (0, 86_400), doc_text: "(00:00:00 ..= 24:00:00)".into(), weight: 1_000_000, marks: &[], f: &f, show: &show }, out);

    // Timestamps: the first and last finite microsecond of every day (finite: strictly
    // between the +-infinity codes +-(2^63-1)).
    let kmin = i64::MIN.div_euclid(DAY_US);
    let kmax = i64::MAX.div_euclid(DAY_US);
    let ends = |k: i64| -> [i64; 2] {
        let a = (k as i128 * DAY_US as i128).max(-(i64::MAX as i128) + 1) as i64;
        let b = (k as i128 * DAY_US as i128 + DAY_US as i128 - 1).min(i64::MAX as i128 - 1) as i64;
        [a, b]
    };
    let one = |ts: i64| -> u8 {
        let (mut d, mut t, mut back) = (0i32, 0i64, 0i64);
        if unsafe { fd_duck_timestamp_convert(ts, &mut d, &mut t) } != 0 {
            return REJECTED;
        }
        if d as i64 != ts.div_euclid(DAY_US) || t != ts.rem_euclid(DAY_US) || duck_convert(d) != civil(d as i64) {
            return WRONG;
        }
        match unsafe { fd_duck_try_from_datetime(d, t, &mut back) } {
            0 => REJECTED,
            _ if back == ts => OK,
            _ => WRONG,
        }
    };
    let f = |k: i64| ends(k).iter().map(|&ts| one(ts)).max().unwrap();
    let show = |k: i64| {
        let ts = ends(k)[0];
        let (mut d, mut t, mut back) = (0i32, 0i64, 0i64);
        let r = unsafe { fd_duck_timestamp_convert(ts, &mut d, &mut t) };
        let ok = unsafe { fd_duck_try_from_datetime(d, t, &mut back) };
        format!("Convert({ts}) = (ret {r}, {} {:?}); TryFromDatetime back = ({ok}, {back})", ymd(duck_convert(d)), hmsf(t, 1_000_000))
    };
    let tdoc = (days(-290308, 12, 22), days(294247, 1, 10));
    run(mode, &Check { name: "duckdb.Timestamp", input: "day k (first and last finite microsecond)", lo: kmin, hi: kmax, doc: tdoc, doc_text: "(290309-12-22 (BC) ..= 294247-01-10)".into(), weight: 1, marks: &[], f: &f, show: &show }, out);

    let _ = writeln!(out, "== duckdb.timestamp ends");
    for ts in [-i64::MAX, -i64::MAX + 1, (kmin + 1) * DAY_US, i64::MAX - 1, i64::MAX] {
        let (mut d, mut t, mut back) = (0i32, 0i64, 0i64);
        let r = unsafe { fd_duck_timestamp_convert(ts, &mut d, &mut t) };
        if r != 0 {
            let _ = writeln!(out, "Convert({ts}) throws (infinite timestamp)");
            continue;
        }
        let ok = unsafe { fd_duck_try_from_datetime(d, t, &mut back) };
        let (h, m, s, us) = hmsf(t, 1_000_000);
        let _ = writeln!(out, "Convert({ts}) = {} {h:02}:{m:02}:{s:02}.{us:06}; TryFromDatetime back = {} ({back})", ymd(duck_convert(d)), if ok != 0 { "ok" } else { "rejected" });
    }
    out.push('\n');
}

// ---------------------------------------------------------------------------------
// MariaDB: day number 1 = 0000-01-01 (TO_DAYS / FROM_DAYS).

const MARIA_UNIX: i64 = 719_528; // TO_DAYS('1970-01-01')

fn maria_from(daynr: i64) -> Option<(i64, i64, i64)> {
    let mut o = [0u32; 3];
    (unsafe { fd_maria_get_date_from_daynr(daynr as std::ffi::c_long, o.as_mut_ptr()) } == 0).then_some((o[0] as i64, o[1] as i64, o[2] as i64))
}

fn mariadb(mode: Mode, out: &mut String) {
    let doc = (days(0, 1, 1), days(9999, 12, 31));
    let doc_text = "(0000-01-01 ..= 9999-12-31)".to_string();
    let f = |x: i64| {
        let (y, m, d) = civil(x);
        if unsafe { fd_maria_calc_daynr(y as u32, m as u32, d as u32) } as i64 == x + MARIA_UNIX { OK } else { WRONG }
    };
    let show = |x: i64| {
        let (y, m, d) = civil(x);
        format!("calc_daynr({}) = {}, calendar {}", ymd((y, m, d)), unsafe { fd_maria_calc_daynr(y as u32, m as u32, d as u32) }, x + MARIA_UNIX)
    };
    let hi = days(5_900_000, 1, 1);
    run(mode, &Check { name: "mariadb.calc_daynr", input: "every date from 0000-01-01 (unix day)", lo: doc.0, hi, doc, doc_text: doc_text.clone(), weight: 1, marks: &[days(1, 1, 1), 2_148_190_866], f: &f, show: &show }, out);

    let doc_n = (days(1, 1, 1) + MARIA_UNIX, days(9999, 12, 31) + MARIA_UNIX);
    let f = |n: i64| match maria_from(n) {
        None => REJECTED,
        Some(v) if v == civil(n - MARIA_UNIX) => OK,
        Some(_) => WRONG,
    };
    let show = |n: i64| format!("get_date_from_daynr({n}) = {}; calendar {}", maria_from(n).map_or("error (FROM_DAYS gives 0000-00-00)".into(), ymd), ymd(civil(n - MARIA_UNIX)));
    run(mode, &Check { name: "mariadb.get_date_from_daynr", input: "day number (int32 window)", lo: i32::MIN as i64, hi: i32::MAX as i64, doc: doc_n, doc_text: "(366 ..= 3652424, 0001-01-01 ..= 9999-12-31)".into(), weight: 1, marks: &[], f: &f, show: &show }, out);

    let _ = writeln!(out, "== mariadb.year0");
    for (y, m, d) in [(0, 1, 1), (0, 2, 28), (0, 2, 29), (0, 3, 1), (0, 12, 31), (1, 1, 1)] {
        let n = unsafe { fd_maria_calc_daynr(y, m, d) };
        let _ = writeln!(out, "calc_daynr({y:04}-{m:02}-{d:02}) = {n}  proleptic Gregorian {}", days(y as i64, m as i64, d as i64) + MARIA_UNIX);
    }
    out.push('\n');
}


// ---------------------------------------------------------------------------------
// fastdate::db against the excerpts: the same "stored or not, and as what" answer
// on every day of a window that contains each database's whole range.

fn fastdate_db(mode: Mode, out: &mut String) {
    use fastdate::db::Db;
    let j2000 = unsafe { fd_pg_const(0) };
    let lo = i32::MIN as i64 - JD_UNIX;
    let hi = i32::MAX as i64 - JD_UNIX;
    // PostgreSQL date_in: IS_VALID_JULIAN, date2j, IS_VALID_DATE; then j2date back
    let f = |x: i64| {
        let (y, m, d) = civil(x);
        let want = if y.abs() < 6_000_000 {
            let (y, m, d) = (y as i32, m as i32, d as i32);
            let ok = unsafe { fd_pg_is_valid_julian(y, m, d) != 0 && fd_pg_is_valid_date(fd_pg_date2j(y, m, d) as i64 - j2000) != 0 };
            ok.then(|| unsafe { fd_pg_date2j(y, m, d) } as i64 - j2000)
        } else {
            None
        };
        let back_ok = want.is_none_or(|v| pg_j2date((v + j2000) as i32) == civil(x) && Db::Postgres.load(v) == Some(x));
        if Db::Postgres.store(x) == want && back_ok { OK } else { WRONG }
    };
    let show = |x: i64| format!("{} fastdate::db {:?}", ymd(civil(x)), Db::Postgres.store(x));
    run(mode, &Check { name: "fastdate::db postgres", input: "unix day", lo: lo - 2_000_000, hi, doc: Db::Postgres.range(), doc_text: "(the module's range)".into(), weight: 1, marks: &[], f: &f, show: &show }, out);

    // SQLite date('Y-M-D'): computeJD, then computeYMD must give the date back
    let f = |x: i64| {
        let (y, m, d) = civil(x);
        let want = if (-9999..=9999).contains(&y) {
            sqlite_jd(y, m, d, None).filter(|&j| sqlite_ymd(j) == Some((y, m, d)))
        } else {
            None
        };
        let back_ok = want.is_none_or(|v| Db::Sqlite.load(v) == Some(x));
        if Db::Sqlite.store(x) == want && back_ok { OK } else { WRONG }
    };
    let show = |x: i64| format!("{} fastdate::db {:?}", ymd(civil(x)), Db::Sqlite.store(x));
    run(mode, &Check { name: "fastdate::db sqlite", input: "unix day", lo: days(-9999, 1, 1), hi: days(9999, 12, 31) + 1_000_000, doc: Db::Sqlite.range(), doc_text: "(the module's range)".into(), weight: 1, marks: &[], f: &f, show: &show }, out);

    // DuckDB: Date::TryFromDate, and Date::Convert back
    let f = |x: i64| {
        let (y, m, d) = civil(x);
        let want = if y.abs() < 1 << 31 { duck_from_date(y, m, d).map(|v| v as i64) } else { None };
        let back_ok = want.is_none_or(|v| duck_convert(v as i32) == civil(x) && Db::DuckDb.load(v) == Some(x));
        if Db::DuckDb.store(x) == want && back_ok { OK } else { WRONG }
    };
    let show = |x: i64| format!("{} fastdate::db {:?}", ymd(civil(x)), Db::DuckDb.store(x));
    run(mode, &Check { name: "fastdate::db duckdb", input: "unix day", lo: i32::MIN as i64 - 1_000_000, hi: i32::MAX as i64 + 1_000_000, doc: Db::DuckDb.range(), doc_text: "(the module's range)".into(), weight: 1, marks: &[], f: &f, show: &show }, out);

    // MariaDB: valid DATE (year 0..=9999, Feb 29 only where calc_days_in_year is 366),
    // TO_DAYS = calc_daynr, and FROM_DAYS = get_date_from_daynr back from 366 on
    let f = |x: i64| {
        let (y, m, d) = civil(x);
        let valid = (0..=9999).contains(&y) && !(m == 2 && d == 29 && unsafe { fd_maria_days_in_year(y as u32) } != 366);
        let want = valid.then(|| unsafe { fd_maria_calc_daynr(y as u32, m as u32, d as u32) } as i64);
        let back_ok = want.is_none_or(|v| if v < 366 { maria_from(v).is_none() && Db::MariaDb.load(v).is_none() } else { maria_from(v) == Some(civil(x)) && Db::MariaDb.load(v) == Some(x) });
        if Db::MariaDb.store(x) == want && back_ok { OK } else { WRONG }
    };
    let show = |x: i64| format!("{} fastdate::db {:?}", ymd(civil(x)), Db::MariaDb.store(x));
    run(mode, &Check { name: "fastdate::db mariadb", input: "unix day", lo: days(-1000, 1, 1), hi: days(11000, 1, 1), doc: Db::MariaDb.range(), doc_text: "(the module's range)".into(), weight: 1, marks: &[], f: &f, show: &show }, out);
}

// ---------------------------------------------------------------------------------
// `sample`: inputs at every range end plus seeded random ones, with what the
// excerpts return, for product_check.py to compare against the real databases.

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo) as u64 + 1)) as i64
    }
}

fn near(points: &[i64], k: i64) -> Vec<i64> {
    let mut v = vec![];
    for &p in points {
        for d in -k..=k {
            v.push(p.saturating_add(d));
        }
    }
    v
}

fn sample(n: usize) {
    let mut rng = Rng(20261209);
    let j2000 = unsafe { fd_pg_const(0) };
    let date_end = unsafe { fd_pg_const(1) };
    let min_ts = unsafe { fd_pg_const(3) };
    let end_ts = unsafe { fd_pg_const(4) };
    // PostgreSQL date: Julian day -> (y, m, d) or "rejected" when date_in / date_pli refuse it
    let mut v = near(&[0, date_end - 1, j2000, JD_UNIX, 1721426], 2);
    v.extend((0..n).map(|_| rng.range(0, date_end - 1)));
    for jd in v {
        let (y, m, d) = civil(jd - JD_UNIX);
        let ok = unsafe { fd_pg_is_valid_julian(y as i32, m as i32, d as i32) != 0 && fd_pg_is_valid_date(fd_pg_date2j(y as i32, m as i32, d as i32) as i64 - j2000) != 0 };
        let (py, pm, pd) = pg_j2date(jd as i32);
        let txt = fastdate::db::Db::Postgres.text(jd - JD_UNIX).map_or("-".into(), |t| t.to_string());
        println!("pg.date\t{jd}\t{}", if ok { format!("{py}\t{pm}\t{pd}\t{txt}") } else { "rejected".into() });
    }
    // PostgreSQL timestamp: microseconds from 2000-01-01 -> fields or "rejected"
    let mut v = near(&[min_ts, end_ts - 1, 0], 2);
    v.extend((0..n).map(|_| rng.range(min_ts, end_ts - 1)));
    for dt in v {
        let ok = (min_ts..end_ts).contains(&dt);
        match pg_ts2tm(dt) {
            Some(t) if ok => println!("pg.ts\t{dt}\t{}", t.map(|x| x.to_string()).join("\t")),
            _ => println!("pg.ts\t{dt}\trejected"),
        }
    }
    // SQLite: unix day -> date(n*86400, 'unixepoch') through computeYMD
    let lo = -2_440_588i64; // JD 0
    let hi = days(9999, 12, 31);
    let mut v = near(&[lo, hi, 0, days(0, 1, 1)], 2);
    v.extend((0..n).map(|_| rng.range(lo, hi)));
    for d in v {
        let ijd = (d + JD_UNIX) * DAY_MS - DAY_MS / 2;
        let txt = fastdate::db::Db::Sqlite.text(d).map_or("-".into(), |t| t.to_string());
        println!("sqlite.date\t{d}\t{}", sqlite_ymd(ijd).map_or("NULL".into(), |(y, m, dd)| format!("{y}\t{m}\t{dd}\t{txt}")));
    }
    // SQLite: julianday('Y-M-D') through computeJD (iJD) for the same days
    let mut v = near(&[lo, hi, 0], 2);
    v.extend((0..n).map(|_| rng.range(lo, hi)));
    for d in v {
        let (y, m, dd) = civil(d);
        println!("sqlite.jd\t{y}\t{m}\t{dd}\t{}", sqlite_jd(y, m, dd, None).filter(|&j| j >= 0 && j <= SQLITE_MAX_IJD).map_or("NULL".into(), |j| j.to_string()));
    }
    // DuckDB date: days -> (y, m, d); TryFromDate decides whether the text is accepted back
    let dmax = i32::MAX as i64 - 1;
    let mut v = near(&[-dmax, dmax, 0], 1);
    v.extend((0..n).map(|_| rng.range(-dmax, dmax)));
    for d in v {
        let (y, m, dd) = duck_convert(d as i32);
        let back = duck_from_date(y, m, dd);
        let txt = fastdate::db::Db::DuckDb.text(d).map_or("-".into(), |t| t.to_string());
        println!("duckdb.date\t{d}\t{y}\t{m}\t{dd}\t{}\t{txt}", back.map_or("rejected".into(), |b| b.to_string()));
    }
    // DuckDB timestamp: microseconds -> days, micros of day
    let mut v = vec![-i64::MAX + 1, -i64::MAX + 2, i64::MAX - 1, i64::MAX - 2, 0, -1];
    v.extend((0..n).map(|_| rng.range(-i64::MAX + 1, i64::MAX - 1)));
    for ts in v {
        let (mut d, mut t) = (0i32, 0i64);
        unsafe { fd_duck_timestamp_convert(ts, &mut d, &mut t) };
        let (y, m, dd) = duck_convert(d);
        let (h, mi, s, us) = hmsf(t, 1_000_000);
        println!("duckdb.ts\t{ts}\t{y}\t{m}\t{dd}\t{h}\t{mi}\t{s}\t{us}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = match args.get(1).map(|s| s.as_str()) {
        Some("full") => Mode::Full,
        Some("quick") => Mode::Quick,
        Some("sample") => {
            sample(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3000));
            return;
        }
        _ => {
            eprintln!("usage: fastdate-db full|quick [postgres|sqlite|duckdb|mariadb|fastdate ...] | sample [N]");
            std::process::exit(2);
        }
    };
    let only: Vec<&str> = args[2..].iter().map(|s| s.as_str()).collect();
    let want = |db: &str| only.is_empty() || only.contains(&db);
    eprintln!("fastdate-db: build {}, DuckDB compiled with {}, {} threads", env!("FASTDATE_DB_BUILD"), env!("FASTDATE_DB_CXX_USED"), threads());
    let t0 = Instant::now();
    let mut out = String::new();
    if want("postgres") {
        postgres(mode, &mut out);
    }
    if want("sqlite") {
        sqlite(mode, &mut out);
    }
    if want("duckdb") {
        duckdb(mode, &mut out);
    }
    if want("mariadb") {
        mariadb(mode, &mut out);
    }
    if want("fastdate") {
        fastdate_db(mode, &mut out);
    }
    print!("{out}");
    eprintln!("fastdate-db: {:.1} s", t0.elapsed().as_secs_f64());
}
