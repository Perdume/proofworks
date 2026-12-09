//! Cross-dialect lint: where the same cron text means different things.
//!
//! Every "runs differently" finding carries a witness: a start time and the
//! first run each dialect computes after it, so the claim can be checked
//! against the real schedulers (`research/cronspec/lint_record.py` does that
//! for cronie and robfig/cron; `tests/lint.rs` replays the recording).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::civil::{Civil, Offset, days_from_civil};
use crate::next::{DstPolicy, Fold, Gap};
use crate::parse::{ErrorKind, ParseError, parse};
use crate::schedule::{DayRule, Dialect, Schedule};
use crate::tz::{LocalResult, Zone};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub const fn name(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
}

/// A concrete disagreement: the first run after `start` in `zone` per dialect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Witness {
    pub zone: String,
    pub start: i64,
    pub runs: Vec<(Dialect, Option<i64>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub dialects: Vec<Dialect>,
    pub message: String,
    pub witness: Option<Witness>,
}

/// What to compare.
#[derive(Clone, Debug)]
pub struct Options<'a> {
    /// Dialects to consider; `None` picks by field count (5 fields: cronie,
    /// k8s, github; 6: quartz and aws; 7: quartz).
    pub dialects: Option<Vec<Dialect>>,
    /// Zone for daylight-saving findings; `None` = UTC only.
    pub zone: Option<&'a Zone>,
    /// Start of the period examined (Unix seconds).
    pub from: i64,
    /// How many years of DST transitions to examine.
    pub years: u32,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Options { dialects: None, zone: None, from: days_from_civil(2026, 1, 1) * 86_400, years: 2 }
    }
}

fn fields_of(expr: &str) -> usize {
    let e = expr.trim();
    let e = e.strip_prefix("cron(").and_then(|x| x.strip_suffix(')')).unwrap_or(e);
    let mut n = e.split_whitespace().count();
    if e.starts_with("CRON_TZ=") || e.starts_with("TZ=") {
        n -= 1;
    }
    if e.starts_with('@') {
        n = 5;
    }
    n
}

fn family(n: usize) -> Vec<Dialect> {
    match n {
        6 => vec![Dialect::Quartz, Dialect::Aws],
        7 => vec![Dialect::Quartz],
        _ => vec![Dialect::Cronie, Dialect::K8s, Dialect::Github],
    }
}

fn names(ds: &[Dialect]) -> String {
    let v: Vec<&str> = ds.iter().map(|d| d.name()).collect();
    v.join(", ")
}

fn f(code: &'static str, severity: Severity, dialects: Vec<Dialect>, message: String) -> Finding {
    Finding { code, severity, dialects, message, witness: None }
}

/// Lint `expr` with default options (UTC, dialects chosen by field count).
pub fn lint(expr: &str) -> Vec<Finding> {
    lint_with(expr, &Options::default())
}

pub fn lint_with(expr: &str, o: &Options) -> Vec<Finding> {
    let ds = o.dialects.clone().unwrap_or_else(|| family(fields_of(expr)));
    let parsed: Vec<(Dialect, Result<Schedule, ParseError>)> = ds.iter().map(|&d| (d, parse(d, expr))).collect();
    let ok: Vec<(Dialect, &Schedule)> = parsed.iter().filter_map(|(d, r)| r.as_ref().ok().map(|s| (*d, s))).collect();
    let mut out = Vec::new();

    // 1. Accepted by some, rejected by others.
    for (d, r) in &parsed {
        if let Err(e) = r {
            let sev = if ok.is_empty() { Severity::Error } else { Severity::Warning };
            let (code, msg) = match (e.kind, e.field) {
                (ErrorKind::Erratic, _) => ("erratic", format!("{d}: {} (cronspec refuses it)", e.detail)),
                (ErrorKind::Unsupported, _) => ("unsupported", format!("{d}: {}", e.detail)),
                (_, Some(fl)) => ("rejected", format!("{d} rejects it: {} field: {}", fl.name(), e.detail)),
                _ => ("rejected", format!("{d} rejects it: {}", e.detail)),
            };
            out.push(f(code, sev, vec![*d], msg));
        }
    }
    if fields_of(expr) == 6 && ds.contains(&Dialect::Quartz) && ds.contains(&Dialect::Aws) {
        out.push(f(
            "field-shift",
            Severity::Warning,
            vec![Dialect::Quartz, Dialect::Aws],
            "6 fields: Quartz reads `seconds minutes hours day month weekday`, AWS reads `minutes hours day month weekday year`".into(),
        ));
    }

    // 2. Pairwise meaning (UTC), with a witness.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..ok.len() {
        match groups.iter_mut().find(|g| same_runs(ok[g[0]].1, ok[i].1)) {
            Some(g) => g.push(i),
            None => groups.push(vec![i]),
        }
    }
    if groups.len() > 1 && fields_of(expr) != 6 {
        let utc = Zone::utc();
        let all: Vec<Dialect> = ok.iter().map(|x| x.0).collect();
        let mut msg = String::from("runs differently: ");
        for (k, g) in groups.iter().enumerate() {
            if k > 0 {
                msg.push_str(" vs ");
            }
            let ds: Vec<Dialect> = g.iter().map(|&i| ok[i].0).collect();
            msg.push_str(&format!("[{}] {}", names(&ds), describe_days(ok[g[0]].1)));
        }
        msg.push_str(&why_differ(expr, &ok));
        let mut fi = f("runs-differ", Severity::Warning, all, msg);
        fi.witness = witness(&ok, &utc, o.from);
        out.push(fi);
    }

    // 3. Per-dialect explanations.
    for (d, s) in &ok {
        explain(*d, s, expr, &mut out);
    }

    // 4. Daylight saving.
    if let Some(z) = o.zone {
        if !z.is_fixed() {
            dst(&ok, z, o, &mut out);
        }
    }
    out
}

/// Do two schedules produce the same runs in UTC (and in every zone, since
/// they share a wall-clock match set)? Exact: compares the field sets and
/// the day masks of every month of a full 400-year Gregorian cycle.
fn same_runs(a: &Schedule, b: &Schedule) -> bool {
    if a.sec != b.sec || a.min != b.min || a.hour != b.hour || a.mon != b.mon {
        return false;
    }
    for y in 2000..2400 {
        if a.year_ok(y) != b.year_ok(y) {
            return false;
        }
        if !a.year_ok(y) {
            continue;
        }
        for m in 1..=12 {
            if a.mon >> m & 1 == 1 && a.day_mask(y, m) != b.day_mask(y, m) {
                return false;
            }
        }
    }
    (2400..2600).all(|y| a.year_ok(y) == b.year_ok(y))
}

/// A start time at or after `from` where the dialects' next runs differ:
/// first by following the runs from `from`, then by locating the first day
/// whose day-field verdicts differ and starting just before it.
fn witness(ok: &[(Dialect, &Schedule)], z: &Zone, from: i64) -> Option<Witness> {
    let probe = |t: i64| -> Vec<(Dialect, Option<i64>)> { ok.iter().map(|(d, s)| (*d, s.next_after(t, z))).collect() };
    let differs = |r: &[(Dialect, Option<i64>)]| r.iter().any(|x| x.1 != r[0].1);
    let mut t = from;
    for _ in 0..256 {
        let runs = probe(t);
        if differs(&runs) {
            return Some(Witness { zone: z.name().into(), start: t, runs });
        }
        t = runs.iter().filter_map(|r| r.1).min()?;
    }
    let c = Civil::from_secs(from);
    let (mut y, mut m) = (c.year, c.month);
    for _ in 0..12 * 400 {
        let masks: Vec<u32> = ok.iter().map(|(_, s)| if s.year_ok(y) && s.mon >> m & 1 == 1 { s.day_mask(y, m) } else { 0 }).collect();
        let diff = masks.iter().fold(0u32, |acc, &x| acc | (x ^ masks[0]));
        if diff != 0 {
            let d = diff.trailing_zeros();
            let start = (days_from_civil(y, m, d) * 86_400 - 1).max(from);
            let runs = probe(start);
            if differs(&runs) {
                return Some(Witness { zone: z.name().into(), start, runs });
            }
        }
        (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    }
    None
}

/// A short reason for the usual causes of disagreement.
fn why_differ(expr: &str, ok: &[(Dialect, &Schedule)]) -> String {
    let mut why = Vec::new();
    let rules: Vec<DayRule> = ok.iter().map(|x| x.1.rule).collect();
    if rules.contains(&DayRule::And) && rules.contains(&DayRule::Or) {
        let d = ok[0].0;
        let (dom, dow) = (field_at(expr, d, 2).unwrap_or(""), field_at(expr, d, 4).unwrap_or(""));
        if dom.starts_with("*/") || dow.starts_with("*/") || dom.starts_with("*,") || dow.starts_with("*,") {
            why.push("cronie and GitHub treat a day field that starts with `*` (such as `*/2`) as unrestricted and AND the two day fields; robfig/cron does that only for exactly `*`, `?` or `*/1`, otherwise it ORs them");
        } else if dom.contains('*') || dow.contains('*') || dom.contains('?') || dow.contains('?') {
            why.push("robfig/cron treats any `*` or `?` element (even inside a list) as unrestricted; cronie looks only at the first character");
        }
    }
    let mins: Vec<u64> = ok.iter().map(|x| x.1.min).collect();
    if mins.iter().any(|m| *m != mins[0]) {
        why.push("the minute field expands differently");
    }
    if why.is_empty() { String::new() } else { format!(": {}", why.join("; ")) }
}

fn describe_days(s: &Schedule) -> &'static str {
    match s.rule {
        DayRule::Or => "(day-of-month OR day-of-week)",
        DayRule::And => "(day-of-month AND day-of-week)",
        DayRule::DomOnly => "(day-of-month only)",
        DayRule::DowOnly => "(day-of-week only)",
    }
}

fn dow_field(expr: &str, d: Dialect) -> Option<&str> {
    let e = expr.trim();
    let e = e.strip_prefix("cron(").and_then(|x| x.strip_suffix(')')).unwrap_or(e);
    let v: Vec<&str> = e.split_whitespace().filter(|t| !t.starts_with("CRON_TZ=") && !t.starts_with("TZ=")).collect();
    match d {
        Dialect::Quartz => v.get(5).copied(),
        _ => v.get(4).copied(),
    }
}

fn field_at(expr: &str, d: Dialect, k: usize) -> Option<&str> {
    let e = expr.trim();
    let e = e.strip_prefix("cron(").and_then(|x| x.strip_suffix(')')).unwrap_or(e);
    let v: Vec<&str> = e.split_whitespace().filter(|t| !t.starts_with("CRON_TZ=") && !t.starts_with("TZ=")).collect();
    let off = if d == Dialect::Quartz { 1 } else { 0 };
    v.get(k + off).copied()
}

fn explain(d: Dialect, s: &Schedule, expr: &str, out: &mut Vec<Finding>) {
    let utc = Zone::utc();
    // Never runs (or not within 400 years).
    if s.next_local(days_from_civil(2026, 1, 1) * 86_400).is_none() {
        out.push(f("never", Severity::Error, vec![d], format!("{d}: never runs (no matching date)")));
        return;
    }
    // Day-of-month OR day-of-week.
    if s.rule == DayRule::Or && matches!(d, Dialect::Cronie | Dialect::K8s | Dialect::Github) {
        out.push(f(
            "dom-or-dow",
            Severity::Info,
            vec![d],
            format!("{d}: runs on the listed days of the month OR the listed weekdays (not only days that are both)"),
        ));
    }
    // Step that does not divide the field: uneven spacing at the wrap.
    for (k, name, span) in [(0usize, "minute", 60u32), (1, "hour", 24)] {
        if let Some(fl) = field_at(expr, d, k) {
            if let Some(st) = fl.strip_prefix("*/").and_then(|x| x.parse::<u32>().ok()) {
                if st > 1 && span % st != 0 {
                    let last = (span - 1) / st * st;
                    out.push(f(
                        "uneven-step",
                        Severity::Info,
                        vec![d],
                        format!(
                            "{d}: `*/{st}` in the {name} field restarts at 0 each {}: runs at {last} then 0, {} apart, not {st}",
                            if k == 0 { "hour" } else { "day" },
                            span - last
                        ),
                    ));
                }
            }
        }
    }
    // Days of month that some months lack.
    if matches!(s.rule, DayRule::Or | DayRule::And | DayRule::DomOnly) && s.dom != 0 && s.dom & 0x0fff_fffe == 0 && s.dom_last == 0 {
        out.push(f("short-months", Severity::Info, vec![d], format!("{d}: only days 29-31 are listed, so some months have no run")));
    }
    match d {
        Dialect::Github => {
            // Shortest interval GitHub honours is 5 minutes.
            let t0 = days_from_civil(2026, 1, 5) * 86_400;
            if let (Some(a), Some(b)) = (s.next_after(t0, &utc), s.next_after(t0, &utc).and_then(|a| s.next_after(a, &utc))) {
                if b - a < 300 {
                    out.push(f(
                        "github-interval",
                        Severity::Warning,
                        vec![d],
                        "github: runs more often than every 5 minutes; GitHub Actions runs schedules at most every 5 minutes".into(),
                    ));
                }
            }
            if s.rule == DayRule::Or {
                out.push(f(
                    "github-undocumented",
                    Severity::Warning,
                    vec![d],
                    "github: both day fields are restricted; GitHub does not document whether they combine with OR (crontab) or AND".into(),
                ));
            }
        }
        Dialect::K8s => {
            if s.tz.is_some() {
                out.push(f(
                    "k8s-tz-prefix",
                    Severity::Warning,
                    vec![d],
                    "k8s: Kubernetes rejects CRON_TZ=/TZ= in .spec.schedule; set .spec.timeZone instead".into(),
                ));
            }
        }
        Dialect::Quartz | Dialect::Aws => {
            if let Some(w) = dow_field(expr, d) {
                if w.bytes().any(|c| c.is_ascii_digit()) && w != "?" {
                    out.push(f(
                        "sunday-is-1",
                        Severity::Info,
                        vec![d],
                        format!("{d}: weekday numbers count Sunday as 1 (1-7 = SUN-SAT); in crontab 1 is Monday"),
                    ));
                }
            }
            if d == Dialect::Quartz && s.dom_near | s.dom_near_last != 0 {
                out.push(f(
                    "quartz-w",
                    Severity::Warning,
                    vec![d],
                    "quartz: Quartz 2.5.2 skips runs on `W` days when the nearest weekday is after the nominal day or when the next run is computed from an earlier day (FINDINGS.md F5)".into(),
                ));
            }
            if d == Dialect::Quartz {
                let up = expr.to_ascii_uppercase();
                for tok in up.split_whitespace() {
                    for v in tok.split(',') {
                        if quartz_trailing(v) {
                            out.push(f("quartz-ignored-text", Severity::Warning, vec![d], format!("quartz: Quartz ignores part of `{v}`")));
                        }
                        if quartz_step_zero(v) {
                            out.push(f(
                                "quartz-step-zero",
                                Severity::Warning,
                                vec![d],
                                format!("quartz: Quartz accepts the step of 0 in `{v}`: `*/0` runs at every value, `a-b/0` only at a (FINDINGS.md F6)"),
                            ));
                        }
                    }
                }
            }
        }
        Dialect::Cronie => {}
    }
}

/// `/0`, `/00`, ...: a step that Quartz 2.5.2 accepts although it is zero.
fn quartz_step_zero(v: &str) -> bool {
    v.split_once('/').is_some_and(|(_, step)| {
        let digits = step.bytes().take_while(u8::is_ascii_digit).count();
        digits > 0 && step.as_bytes()[..digits].iter().all(|&c| c == b'0')
    })
}

/// Quartz silently drops text after a value it understood (`5X`, `JANUARY`,
/// `1-5X`, `JAN-MAR/2`).
fn quartz_trailing(v: &str) -> bool {
    let b = v.as_bytes();
    if b.is_empty() || v == "?" || v == "*" || v == "L" || v == "LW" {
        return false;
    }
    if b[0].is_ascii_alphabetic() && !v.starts_with("L-") {
        // NAME, NAME-NAME, NAME#n, NAMEL
        let ok = b.len() == 3 || (b.len() == 7 && b[3] == b'-') || (b.len() == 5 && b[3] == b'#') || (b.len() == 4 && b[3] == b'L');
        return !ok;
    }
    let mut i = 0;
    let num = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > s
    };
    if b[0] == b'*' || b[0] == b'/' {
        i = 1;
        if b[0] == b'/' || (i < b.len() && b[i] == b'/') {
            if b[0] == b'*' {
                i += 1;
            }
            num(&mut i);
        }
        return i < b.len();
    }
    if v.starts_with("L-") {
        i = 2;
        num(&mut i);
        if i < b.len() && b[i] == b'W' {
            i += 1;
        }
        return i < b.len();
    }
    if !num(&mut i) {
        return false;
    }
    if i < b.len() && matches!(b[i], b'L' | b'W') {
        i += 1;
    } else if i < b.len() && b[i] == b'#' {
        i += 1;
        num(&mut i);
    } else {
        if i < b.len() && b[i] == b'-' {
            i += 1;
            num(&mut i);
        }
        if i < b.len() && b[i] == b'/' {
            i += 1;
            num(&mut i);
        }
    }
    i < b.len()
}

/// What each dialect does with wall-clock matches inside DST gaps/folds.
fn dst(ok: &[(Dialect, &Schedule)], z: &Zone, o: &Options, out: &mut Vec<Finding>) {
    let end = o.from + o.years as i64 * 366 * 86_400;
    for (at, before, after) in z.transitions(o.from, end) {
        let spring = after > before;
        // Wall-clock window affected: the gap [at+before, at+after) or the
        // repeated span [at+after, at+before).
        let (w0, w1) = if spring { (at + before as i64, at + after as i64) } else { (at + after as i64, at + before as i64) };
        let mut lines: Vec<(Dialect, String)> = Vec::new();
        let mut all_runs: Vec<Vec<i64>> = Vec::new();
        let mut hit = false;
        for (d, s) in ok {
            let policy = DstPolicy::of(*d);
            let mut runs: Vec<i64> = Vec::new();
            let mut t = at - 6 * 3600;
            // Runs from 6 h before the change up to and including the first
            // run more than 6 h after it (a single robfig Next call can
            // carry a DST error into the next day).
            while let Some(x) = s.next_after_with(t, z, policy) {
                runs.push(x);
                if x > at + 6 * 3600 || runs.len() > 800 {
                    break;
                }
                t = x;
            }
            let inside = s.next_local(w0 - 1).is_some_and(|l| l < w1);
            hit |= inside;
            lines.push((*d, if inside { outcome(s, policy, z, w0, w1, &runs, spring) } else { String::new() }));
            all_runs.push(runs);
        }
        let differ = all_runs.iter().any(|r| *r != all_runs[0]);
        if differ {
            // Describe dialects without matches in the window by their runs
            // next to the transition (robfig, for one, steps by whole hours
            // and can lose runs just outside a 30-minute fold).
            for (k, (_, l)) in lines.iter_mut().enumerate() {
                if l.is_empty() {
                    let near: Vec<String> =
                        all_runs[k].iter().filter(|&&r| (r - at).abs() <= 2 * 3600).take(3).map(|&r| format!("{}", Offset(r, z.offset_at(r)))).collect();
                    *l = if near.is_empty() { "no runs within 2 h of the change".into() } else { format!("runs near the change: {}", near.join(", ")) };
                }
            }
            hit = true;
        }
        if !hit {
            continue;
        }
        let day = Civil::from_secs(at + after as i64);
        let what = if spring { "skipped" } else { "repeated" };
        let c0 = Civil::from_secs(w0);
        let c1 = Civil::from_secs(w1);
        let mut msg = format!(
            "{} {:04}-{:02}-{:02}: wall-clock {:02}:{:02}-{:02}:{:02} is {what}; ",
            z.name(),
            day.year,
            day.month,
            day.day,
            c0.hour,
            c0.minute,
            c1.hour,
            c1.minute
        );
        let mut distinct: Vec<&String> = Vec::new();
        for (k, (d, l)) in lines.iter().enumerate() {
            if l.is_empty() {
                continue;
            }
            if !distinct.contains(&l) {
                distinct.push(l);
            }
            if k > 0 && !msg.ends_with("; ") {
                msg.push_str("; ");
            }
            msg.push_str(&format!("{d}: {l}"));
        }
        // Dialects differ when their runs around the transition differ (a
        // dialect without matches in the window has no entry).
        let sev = if differ { Severity::Warning } else { Severity::Info };
        let mut fi = f(if differ { "dst-differs" } else { "dst" }, sev, ok.iter().map(|x| x.0).collect(), msg);
        if differ {
            let t = at - 6 * 3600;
            fi.witness =
                Some(Witness { zone: z.name().into(), start: t, runs: ok.iter().map(|(d, s)| (*d, s.next_after_with(t, z, DstPolicy::of(*d)))).collect() });
            // Make the witness start just before the first disagreement.
            if let Some(w) = dst_witness(ok, z, at) {
                fi.witness = Some(w);
            }
        }
        out.push(fi);
    }
}

fn dst_witness(ok: &[(Dialect, &Schedule)], z: &Zone, at: i64) -> Option<Witness> {
    let mut t = at - 6 * 3600;
    for _ in 0..512 {
        let runs: Vec<(Dialect, Option<i64>)> = ok.iter().map(|(d, s)| (*d, s.next_after_with(t, z, DstPolicy::of(*d)))).collect();
        if runs.iter().any(|r| r.1 != runs[0].1) {
            return Some(Witness { zone: z.name().into(), start: t, runs });
        }
        let n = runs.iter().filter_map(|r| r.1).min()?;
        if t > at + 6 * 3600 {
            return None;
        }
        t = n;
    }
    None
}

fn outcome(s: &Schedule, p: DstPolicy, z: &Zone, w0: i64, w1: i64, runs: &[i64], spring: bool) -> String {
    // Wall-clock matches in the window, and the runs they produced.
    let mut n = 0;
    let mut l = w0 - 1;
    while let Some(x) = s.next_local(l).filter(|&x| x < w1) {
        n += 1;
        l = x;
        if n > 3600 {
            break;
        }
    }
    let in_window: Vec<i64> = runs
        .iter()
        .copied()
        .filter(|&r| {
            let loc = r + z.offset_at(r) as i64;
            if spring { matches!(z.resolve(w0), LocalResult::Gap { at, .. } if r == at) || (loc >= w0 && loc < w1) } else { loc >= w0 && loc < w1 }
        })
        .collect();
    let rule = match p {
        DstPolicy::Fixed { gap, fold } => {
            if spring {
                match gap {
                    Gap::Skip => "skipped",
                    Gap::Transition => "runs when the gap ends",
                    Gap::Shift => "runs shifted by the gap length",
                }
            } else {
                match fold {
                    Fold::Early => "runs in the first pass only",
                    Fold::Late => "runs in the second pass only",
                    Fold::Twice => "runs in both passes",
                }
            }
        }
        DstPolicy::Robfig => {
            if spring {
                "skipped"
            } else {
                "runs in both passes"
            }
        }
        DstPolicy::Cronie => {
            if s.is_wildcard_job() {
                if spring { "skipped (wildcard job)" } else { "runs in both passes (wildcard job)" }
            } else if spring {
                "runs once when the gap ends (fixed-time job)"
            } else {
                "runs in the first pass only (fixed-time job)"
            }
        }
    };
    let times: Vec<String> = in_window.iter().take(4).map(|&r| format!("{}", Offset(r, z.offset_at(r)))).collect();
    let mut s =
        if n == 1 { format!("1 match {rule}") } else { format!("{n} matches {}", rule.strip_prefix("runs").map_or(String::from(rule), |r| format!("run{r}"))) };
    // A skipped match has no run; a run at the gap's end is then an ordinary
    // match, so listing it would read as if the skipped ones moved there.
    if !times.is_empty() && !rule.starts_with("skipped") {
        s.push_str(&format!(" -> {}{}", times.join(", "), if in_window.len() > 4 { ", ..." } else { "" }));
    }
    s
}
