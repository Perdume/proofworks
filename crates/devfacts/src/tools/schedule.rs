//! Schedules and versions: `cron_schedule`, `semver_check`, `license_check`,
//! `k8s_quantity` (SELECTION.md B3).
//!
//! Each tool answers from an engine that is checked against the real
//! implementation (cronie, robfig/cron, Quartz; node-semver; npm
//! spdx-expression-parse and spdx-satisfies; Kubernetes apimachinery), so the
//! model can quote the result instead of reasoning about the rules.

use cronspec::civil::{Civil, Offset, Utc, parse_datetime};
use cronspec::{DayRule, Dialect, DstPolicy, Fold, Gap, LintOptions, LocalResult, Severity, Zone};
use k8squantity::{Format, Quantity};
use mcpserve::json::{self, Json};
use mcpserve::{Tool, ToolResult};
use semverreq::{Range, Version};

/// The four tools, in the order `tools/list` shows them.
pub fn tools() -> Vec<Tool> {
    vec![cron_tool(), semver_tool(), license_tool(), k8s_tool()]
}

// ---------------------------------------------------------------------------
// Argument helpers (the input schema has already been checked by mcpserve)
// ---------------------------------------------------------------------------

fn arg_str<'a>(args: &'a Json, key: &str) -> Option<&'a str> {
    json::get(args, key).and_then(json::as_str)
}

fn arg_strs<'a>(args: &'a Json, key: &str) -> Vec<&'a str> {
    json::get(args, key).and_then(json::as_array).map(|a| a.iter().filter_map(json::as_str).collect()).unwrap_or_default()
}

fn opt_s(v: Option<String>) -> Json {
    v.map(json::s).unwrap_or(Json::Null)
}

/// `a, b and c` for summaries.
fn and_list(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

// ===========================================================================
// cron_schedule
// ===========================================================================

const CRON_DESCRIPTION: &str = "\
When a cron expression runs, as the scheduler that will run it reads it. Call this instead of \
computing next/previous run times, weekdays or daylight-saving effects yourself, and whenever you \
write, convert, review or debug a schedule: GitHub Actions `on.schedule` (dialect `github`), \
Kubernetes CronJob `.spec.schedule` (`k8s`), crontab/cron.d (`cronie`), Quartz or Spring \
`CronTrigger` through Quartz (`quartz`, seconds first, Sunday = 1), AWS EventBridge Scheduler \
`cron(...)` (`aws`, year last). Returns the runs in UTC and in the zone, the field-by-field \
reading, the day-of-month/day-of-week rule and DST policy of that scheduler, and warnings where \
other schedulers read the same text differently, each with a witness start time and every \
scheduler's next run. Common mistakes it catches: `0 8 */3 * 1` is AND in crontab but OR in \
Kubernetes; `30 2 * * *` in America/New_York runs at 03:00 under cron on the spring-forward day \
and not at all under Kubernetes; Quartz `2-6` is Monday-Friday but crontab `2-6` is \
Tuesday-Saturday. Pass the zone the scheduler uses (GitHub: the entry's `timezone:`, else UTC; \
Kubernetes: `.spec.timeZone`; crontab: `CRON_TZ=`; EventBridge: ScheduleExpressionTimezone).";

const CRON_INPUT: &str = r#"{
  "type": "object",
  "properties": {
    "expression": {"type": "string", "minLength": 1, "maxLength": 1000,
      "description": "The schedule as written: five fields (crontab, Kubernetes, GitHub), six or seven with seconds first (Quartz), `cron(...)` with year last (AWS), or a macro such as @daily."},
    "dialect": {"type": "string", "enum": ["cronie", "k8s", "quartz", "github", "aws"],
      "description": "Whose rules apply: cronie (crontab), k8s (Kubernetes CronJob, robfig/cron), quartz, github (GitHub Actions), aws (EventBridge Scheduler)."},
    "timezone": {"type": "string", "minLength": 1, "maxLength": 200,
      "description": "IANA zone (Asia/Seoul) or POSIX TZ rule (EST5EDT,M3.2.0,M11.1.0) the scheduler uses. Default UTC, or the CRON_TZ= prefix of the expression."},
    "from": {"type": "string", "minLength": 16, "maxLength": 40,
      "description": "Start instant, RFC 3339 (2026-03-08T07:00:00Z or with an offset); without an offset it is a wall-clock time in `timezone`. Default: now. Runs are strictly after (next) or before (prev) it."},
    "count": {"type": "integer", "minimum": 1, "maximum": 50, "description": "How many runs to list (default 5)."},
    "direction": {"type": "string", "enum": ["next", "prev"], "description": "next (default) or prev: runs before `from`, newest first, for 'when should it last have run'."}
  },
  "required": ["expression", "dialect"],
  "additionalProperties": false
}"#;

const CRON_OUTPUT: &str = r#"{
  "type": "object",
  "properties": {
    "expression": {"type": "string"},
    "dialect": {"type": "string"},
    "dialect_source": {"type": "string"},
    "valid": {"type": "boolean"},
    "error": {"type": ["string", "null"]},
    "timezone": {"type": "string"},
    "timezone_source": {"type": "string", "enum": ["argument", "expression", "default"]},
    "from": {"type": "string"},
    "direction": {"type": "string", "enum": ["next", "prev"]},
    "runs": {"type": "array", "items": {"type": "object", "properties": {
      "utc": {"type": "string"}, "local": {"type": "string"}, "weekday": {"type": "string"}},
      "required": ["utc", "local", "weekday"], "additionalProperties": false}},
    "more_runs": {"type": "boolean"},
    "fields": {"type": ["array", "null"], "items": {"type": "object", "properties": {
      "field": {"type": "string"}, "text": {"type": ["string", "null"]}, "values": {"type": "string"},
      "special": {"type": ["string", "null"]}},
      "required": ["field", "text", "values", "special"], "additionalProperties": false}},
    "day_rule": {"type": ["object", "null"], "properties": {
      "rule": {"type": "string", "enum": ["or", "and", "day_of_month_only", "day_of_week_only"]},
      "explanation": {"type": "string"}},
      "required": ["rule", "explanation"], "additionalProperties": false},
    "dst": {"type": ["object", "null"], "properties": {
      "policy": {"type": "string"}, "job_kind": {"type": "string", "enum": ["fixed-time", "wildcard"]},
      "zone_has_dst": {"type": "boolean"}, "explanation": {"type": "string"}, "basis": {"type": "string"}},
      "required": ["policy", "job_kind", "zone_has_dst", "explanation", "basis"], "additionalProperties": false},
    "findings": {"type": "array", "items": {"type": "object", "properties": {
      "code": {"type": "string"}, "severity": {"type": "string", "enum": ["info", "warning", "error"]},
      "dialects": {"type": "array", "items": {"type": "string"}}, "message": {"type": "string"},
      "witness": {"type": ["object", "null"], "properties": {
        "timezone": {"type": "string"}, "start": {"type": "string"},
        "runs": {"type": "array", "items": {"type": "object", "properties": {
          "dialect": {"type": "string"}, "next_run": {"type": ["string", "null"]}},
          "required": ["dialect", "next_run"], "additionalProperties": false}}},
        "required": ["timezone", "start", "runs"], "additionalProperties": false}},
      "required": ["code", "severity", "dialects", "message", "witness"], "additionalProperties": false}},
    "compared_dialects": {"type": "array", "items": {"type": "string"}},
    "notes": {"type": "array", "items": {"type": "string"}}
  },
  "required": ["expression", "dialect", "dialect_source", "valid", "error", "timezone", "timezone_source", "from",
    "direction", "runs", "more_runs", "fields", "day_rule", "dst", "findings", "compared_dialects", "notes"],
  "additionalProperties": false
}"#;

fn cron_tool() -> Tool {
    Tool::new("cron_schedule", "When a cron line really runs, per scheduler", CRON_DESCRIPTION, CRON_INPUT, cron_schedule)
        .output_schema(CRON_OUTPUT)
        .read_only()
        .idempotent()
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

fn load_zone(name: &str) -> Result<Zone, String> {
    Zone::load(name).map_err(|e| {
        let dir = std::env::var("TZDIR").unwrap_or_else(|_| "/usr/share/zoneinfo".into());
        let tzdata = std::path::Path::new(&dir).join("UTC").exists() || std::path::Path::new(&dir).join("Etc").exists();
        let mut m = format!(
            "unknown time zone {name:?} ({e:?}): pass an IANA name such as \"Asia/Seoul\" or \"America/New_York\", \"UTC\", or a POSIX TZ rule such as \"EST5EDT,M3.2.0,M11.1.0\""
        );
        if !tzdata {
            m.push_str(&format!(
                "; note: no tz database was found at {dir} on this machine (set TZDIR), so only UTC and POSIX rules work"
            ));
        }
        m
    })
}

/// The dialects a lint compares: those that share the expression's field
/// layout (as cronspec's own default), plus the requested one.
fn lint_family(expr: &str, d: Dialect) -> Vec<Dialect> {
    let e = expr.trim();
    let e = e.strip_prefix("cron(").and_then(|x| x.strip_suffix(')')).unwrap_or(e);
    let mut n = e.split_whitespace().count();
    if e.starts_with("CRON_TZ=") || e.starts_with("TZ=") {
        n = n.saturating_sub(1);
    }
    if e.starts_with('@') {
        n = 5;
    }
    let mut v = match n {
        6 => vec![Dialect::Quartz, Dialect::Aws],
        7 => vec![Dialect::Quartz],
        _ => vec![Dialect::Cronie, Dialect::K8s, Dialect::Github],
    };
    if !v.contains(&d) {
        v.push(d);
    }
    v
}

/// Field names, in order, for a dialect and a field count.
fn field_names(d: Dialect, n: usize) -> Option<&'static [&'static str]> {
    const FIVE: &[&str] = &["minute", "hour", "day_of_month", "month", "day_of_week"];
    const QUARTZ6: &[&str] = &["second", "minute", "hour", "day_of_month", "month", "day_of_week"];
    const QUARTZ7: &[&str] = &["second", "minute", "hour", "day_of_month", "month", "day_of_week", "year"];
    const AWS: &[&str] = &["minute", "hour", "day_of_month", "month", "day_of_week", "year"];
    match (d, n) {
        (Dialect::Cronie | Dialect::K8s | Dialect::Github, 5) => Some(FIVE),
        (Dialect::Quartz, 6) => Some(QUARTZ6),
        (Dialect::Quartz, 7) => Some(QUARTZ7),
        (Dialect::Aws, 6) => Some(AWS),
        _ => None,
    }
}

/// The written text of each field (`None` for macros such as `@daily`).
fn field_texts(expr: &str, d: Dialect) -> Option<Vec<(&'static str, String)>> {
    let mut e = expr.trim();
    if d == Dialect::Aws {
        e = e.strip_prefix("cron(").and_then(|x| x.strip_suffix(')')).unwrap_or(e);
    }
    let mut parts: Vec<&str> = e.split_whitespace().collect();
    if parts.first().is_some_and(|p| p.starts_with("CRON_TZ=") || p.starts_with("TZ=")) {
        parts.remove(0);
    }
    let names = field_names(d, parts.len())?;
    Some(names.iter().zip(parts).map(|(n, p)| (*n, p.to_string())).collect())
}

/// `0,15,30,45`, `1-5`, `*` from a bit set over lo..=hi.
fn compact(bits: u64, lo: u32, hi: u32, name: impl Fn(u32) -> String) -> String {
    let on: Vec<u32> = (lo..=hi).filter(|i| bits >> i & 1 == 1).collect();
    if on.len() as u32 == hi - lo + 1 {
        return "*".into();
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < on.len() {
        let mut j = i;
        while j + 1 < on.len() && on[j + 1] == on[j] + 1 {
            j += 1;
        }
        if j - i >= 2 {
            out.push(format!("{}-{}", name(on[i]), name(on[j])));
        } else {
            for &v in &on[i..=j] {
                out.push(name(v));
            }
        }
        i = j + 1;
    }
    out.join(",")
}

fn ordinal(n: u32) -> &'static str {
    match n {
        1 => "first",
        2 => "second",
        3 => "third",
        4 => "fourth",
        5 => "fifth",
        _ => "n-th",
    }
}

/// Quartz/AWS weekday token (1-7 = SUN-SAT, or a name) as a name.
fn quartz_weekday(tok: &str) -> String {
    const FULL: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    if let Ok(n) = tok.parse::<usize>() {
        if (1..=7).contains(&n) {
            return FULL[n - 1].into();
        }
    }
    let up = tok.to_ascii_uppercase();
    for (i, w) in ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"].iter().enumerate() {
        if up == *w {
            return FULL[i].into();
        }
    }
    format!("weekday {tok}")
}

/// Plain-words reading of Quartz/AWS `L`, `W` and `#` tokens.
fn special_reading(field: &str, text: &str) -> Option<String> {
    let mut out = Vec::new();
    for part in text.split(',') {
        let up = part.to_ascii_uppercase();
        let s = if field == "day_of_month" {
            if up == "L" {
                "the last day of the month".to_string()
            } else if up == "LW" {
                "the last weekday (Mon-Fri) of the month".to_string()
            } else if let Some(k) = up.strip_prefix("L-") {
                match k.strip_suffix('W') {
                    Some(k) => format!("the weekday (Mon-Fri) nearest to {k} days before the last day of the month"),
                    None => format!("{k} days before the last day of the month"),
                }
            } else if let Some(d) = up.strip_suffix('W') {
                format!("the weekday (Mon-Fri) nearest to day {d}, within the same month")
            } else {
                continue;
            }
        } else if field == "day_of_week" {
            if up == "L" {
                "Saturday (`L` alone in day-of-week means 7)".to_string()
            } else if let Some((w, n)) = up.split_once('#') {
                let n: u32 = n.parse().unwrap_or(0);
                format!("the {} {} of the month", ordinal(n), quartz_weekday(w))
            } else if let Some(w) = up.strip_suffix('L') {
                format!("the last {} of the month", quartz_weekday(w))
            } else {
                continue;
            }
        } else {
            continue;
        };
        out.push(s);
    }
    (!out.is_empty()).then(|| out.join("; "))
}

fn dst_explanation(p: DstPolicy) -> (String, &'static str) {
    match p {
        DstPolicy::Cronie => (
            "cronie: for clock jumps of 5 to 179 minutes forward, fixed-time jobs whose time was skipped run once when the gap ends and wildcard jobs (minute or hour field starting with `*`) lose the skipped runs; for jumps back of up to 181 minutes, fixed-time jobs run once and wildcard jobs run in both passes. Larger jumps skip or repeat everything.".into(),
            "cronie cron.c, checked against a harness built from that source",
        ),
        DstPolicy::Robfig => (
            "robfig/cron v3 (Kubernetes CronJob controller): a run whose wall-clock time is skipped by spring-forward does not happen that day; a fixed-time run in the repeated fall-back hour happens in both passes.".into(),
            "robfig/cron v3.0.1 on Go's time package, measured case by case (not documented by Kubernetes)",
        ),
        DstPolicy::Fixed { gap, fold } => {
            let g = match gap {
                Gap::Skip => "a run in the skipped spring-forward hour does not happen",
                Gap::Transition => "a run in the skipped spring-forward hour happens when the gap ends (02:30 becomes 03:00)",
                Gap::Shift => "a run in the skipped spring-forward hour happens as if the old offset still held (02:30 becomes 03:30)",
            };
            let f = match fold {
                Fold::Early => "a run in the repeated fall-back hour happens once, in the first pass",
                Fold::Late => "a run in the repeated fall-back hour happens once, in the second pass",
                Fold::Twice => "a run in the repeated fall-back hour happens in both passes",
            };
            (format!("{g}; {f}."), "")
        }
    }
}

fn dst_basis(d: Dialect) -> &'static str {
    match d {
        Dialect::Cronie => "cronie cron.c, checked against a harness built from that source",
        Dialect::K8s => "robfig/cron v3.0.1 on Go's time package, measured case by case (not documented by Kubernetes)",
        Dialect::Quartz => "Quartz 2.5.2 getTimeAfter, measured",
        Dialect::Github => "GitHub documents that runs in a skipped hour advance to the next valid time; the repeated hour is undocumented (one run assumed)",
        Dialect::Aws => "EventBridge Scheduler documentation (skipped in spring, once at the second occurrence in fall)",
    }
}

fn dialect_notes(d: Dialect, zone_name: &str, zone_given: bool) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    match d {
        Dialect::Github => {
            v.push("GitHub Actions: the time zone is the schedule entry's `timezone:` key (an IANA name), UTC when absent; the shortest interval is 5 minutes; only the workflow file on the default branch is scheduled; runs can be delayed under load, especially at the start of every hour, and queued runs can be dropped; public repositories' schedules are disabled after 60 days without activity. Source: https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#schedule".into());
        }
        Dialect::K8s => {
            v.push("Kubernetes CronJob: the zone is `.spec.timeZone` (IANA name, stable since v1.27); without it the kube-controller-manager's local zone applies; `CRON_TZ=`/`TZ=` inside `.spec.schedule` fails validation. A run that cannot start within `.spec.startingDeadlineSeconds` is skipped, and after more than 100 missed schedules only the latest is started. Source: https://kubernetes.io/docs/concepts/workloads/controllers/cron-jobs/".into());
        }
        Dialect::Cronie => {
            v.push("crontab (cronie): the zone is a `CRON_TZ=` line in that crontab, else the system zone; an unescaped `%` in the command becomes a newline. Debian/Ubuntu ship Vixie cron with Debian patches, whose field syntax is the same family. Source: https://man7.org/linux/man-pages/man5/crontab.5.html".into());
        }
        Dialect::Quartz => {
            v.push("Quartz: seconds come first, exactly one of day-of-month and day-of-week must be `?`, and weekday 1 is Sunday (1-7 = SUN-SAT). Spring `@Scheduled(cron=...)` is not Quartz: it counts 0 or 7 as Sunday and 1 as Monday, so prefer weekday names. Source: https://www.quartz-scheduler.org/documentation/quartz-2.5.x/tutorials/tutorial-lesson-06.html".into());
        }
        Dialect::Aws => {
            v.push("EventBridge Scheduler: `cron(minutes hours day-of-month month day-of-week year)`, exactly one day field must be `?`, the zone is ScheduleExpressionTimezone (UTC when absent); older EventBridge scheduled rules run in UTC only. Source: https://docs.aws.amazon.com/scheduler/latest/UserGuide/schedule-types.html".into());
        }
    }
    if !zone_given && zone_name == "UTC" && d != Dialect::Github && d != Dialect::Aws {
        v.push(format!(
            "No timezone was given, so times are in UTC; {} uses its own zone (see above), pass it as `timezone` to get the real run times.",
            d.name()
        ));
    }
    v
}

fn cron_schedule(args: &Json) -> ToolResult {
    let expr = arg_str(args, "expression").unwrap_or("").to_string();
    let dname = arg_str(args, "dialect").unwrap_or("cronie");
    let Some(d) = Dialect::from_name(dname) else {
        return ToolResult::error(format!("unknown dialect {dname:?}: use cronie, k8s, quartz, github or aws"));
    };
    let count = json::get(args, "count").and_then(json::as_u64).unwrap_or(5) as usize;
    let prev = arg_str(args, "direction") == Some("prev");
    let parsed = cronspec::parse(d, &expr);

    // Zone: argument, else the expression's CRON_TZ= prefix, else UTC.
    let (zone, zone_source) = match arg_str(args, "timezone") {
        Some(z) => match load_zone(z) {
            Ok(zone) => (zone, "argument"),
            Err(e) => return ToolResult::error(e),
        },
        None => match parsed.as_ref().ok().and_then(|s| s.tz()) {
            Some(z) => match load_zone(z) {
                Ok(zone) => (zone, "expression"),
                Err(e) => return ToolResult::error(format!("the expression's CRON_TZ= prefix: {e}")),
            },
            None => (Zone::utc(), "default"),
        },
    };

    let start = match arg_str(args, "from") {
        None => now(),
        Some(s) => match parse_datetime(s) {
            Some((t, Some(off))) => t - off as i64,
            Some((t, None)) => match zone.resolve(t) {
                LocalResult::Unique(u) => u,
                LocalResult::Gap { at, .. } => at,
                LocalResult::Fold { early, .. } => early,
            },
            None => {
                return ToolResult::error(format!(
                    "`from` {s:?} is not a date-time: use RFC 3339 such as \"2026-03-08T07:00:00Z\" or \"2026-03-08T02:30:00-05:00\", or \"2026-03-08T02:30\" for a wall-clock time in `timezone`"
                ));
            }
        },
    };

    let family = lint_family(&expr, d);
    let lint_zone = (!zone.is_fixed()).then_some(&zone);
    let findings = cronspec::lint_with(&expr, &LintOptions { dialects: Some(family.clone()), zone: lint_zone, from: start, years: 1 });
    let findings_json: Vec<Json> = findings
        .iter()
        .map(|f| {
            let witness = f.witness.as_ref().map(|w| {
                let wz = if w.zone == zone.name() { zone.clone() } else { Zone::load(&w.zone).unwrap_or_else(|_| Zone::utc()) };
                json::obj(vec![
                    ("timezone", json::s(w.zone.clone())),
                    ("start", json::s(Offset(w.start, wz.offset_at(w.start)).to_string())),
                    (
                        "runs",
                        json::arr(
                            w.runs
                                .iter()
                                .map(|(dd, r)| {
                                    json::obj(vec![
                                        ("dialect", json::s(dd.name())),
                                        ("next_run", opt_s(r.map(|x| Offset(x, wz.offset_at(x)).to_string()))),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ])
            });
            json::obj(vec![
                ("code", json::s(f.code)),
                ("severity", json::s(f.severity.name())),
                ("dialects", json::strs(f.dialects.iter().map(|x| x.name()))),
                ("message", json::s(f.message.clone())),
                ("witness", json::opt(witness)),
            ])
        })
        .collect();
    let notes = dialect_notes(d, zone.name(), zone_source != "default");
    let from_text = Utc(start).to_string();
    let base = |valid: bool, error: Option<String>| {
        vec![
            ("expression", json::s(expr.clone())),
            ("dialect", json::s(d.name())),
            ("dialect_source", json::s(d.source())),
            ("valid", json::b(valid)),
            ("error", opt_s(error)),
            ("timezone", json::s(zone.name())),
            ("timezone_source", json::s(zone_source)),
            ("from", json::s(from_text.clone())),
            ("direction", json::s(if prev { "prev" } else { "next" })),
        ]
    };

    let s = match parsed {
        Ok(s) => s,
        Err(e) => {
            let accepted: Vec<String> =
                family.iter().filter(|x| **x != d && cronspec::parse(**x, &expr).is_ok()).map(|x| x.name().to_string()).collect();
            let mut summary = format!("{} rejects `{expr}`: {e}.", d.name());
            if !accepted.is_empty() {
                summary.push_str(&format!(" It is valid in {} (see findings).", and_list(&accepted)));
            }
            let mut o = base(false, Some(e.to_string()));
            o.extend([
                ("runs", json::arr(vec![])),
                ("more_runs", json::b(false)),
                ("fields", Json::Null),
                ("day_rule", Json::Null),
                ("dst", Json::Null),
                ("findings", json::arr(findings_json)),
                ("compared_dialects", json::strs(family.iter().map(|x| x.name()))),
                ("notes", json::strs(notes)),
            ]);
            return ToolResult::ok(summary, json::obj(o));
        }
    };

    // Runs.
    let policy = DstPolicy::of(d);
    let mut runs = Vec::new();
    let mut t = start;
    let mut more = true;
    for _ in 0..count {
        let r = if prev { s.prev_before_with(t, &zone, policy) } else { s.next_after_with(t, &zone, policy) };
        match r {
            Some(x) => {
                let off = zone.offset_at(x);
                let wd = Civil::from_secs(x + off as i64).weekday() as usize;
                runs.push((Utc(x).to_string(), Offset(x, off).to_string(), WEEKDAYS[wd]));
                t = x;
            }
            None => {
                more = false;
                break;
            }
        }
    }
    if more {
        let r = if prev { s.prev_before_with(t, &zone, policy) } else { s.next_after_with(t, &zone, policy) };
        more = r.is_some();
    }

    // Fields.
    let texts = field_texts(&expr, d);
    let text_of = |name: &str| texts.as_ref().and_then(|v| v.iter().find(|(n, _)| *n == name).map(|(_, t)| t.clone()));
    let num = |v: u32| v.to_string();
    let mut fields = Vec::new();
    let mut push = |name: &str, values: String| {
        let text = text_of(name);
        let special = if matches!(d, Dialect::Quartz | Dialect::Aws) { text.as_deref().and_then(|t| special_reading(name, t)) } else { None };
        fields.push(json::obj(vec![
            ("field", json::s(name)),
            ("text", opt_s(text)),
            ("values", json::s(values)),
            ("special", opt_s(special)),
        ]));
    };
    if d.has_seconds() {
        push("second", compact(s.seconds(), 0, 59, num));
    }
    push("minute", compact(s.minutes(), 0, 59, num));
    push("hour", compact(s.hours() as u64, 0, 23, num));
    let (dom_values, dow_values) = match s.day_rule() {
        DayRule::DomOnly => (compact(s.days_of_month() as u64, 1, 31, num), "?".to_string()),
        DayRule::DowOnly => ("?".to_string(), compact(s.days_of_week() as u64, 0, 6, |i| WEEKDAYS[i as usize].to_string())),
        _ => (compact(s.days_of_month() as u64, 1, 31, num), compact(s.days_of_week() as u64, 0, 6, |i| WEEKDAYS[i as usize].to_string())),
    };
    push("day_of_month", dom_values);
    push("month", compact(s.months() as u64, 1, 12, num));
    push("day_of_week", dow_values);
    if let Some(y) = text_of("year") {
        push("year", y);
    }

    let (rule, rule_text) = match s.day_rule() {
        DayRule::Or => (
            "or",
            "both day fields are restricted, so a day matches when EITHER the day of the month OR the weekday matches (not only days that are both)",
        ),
        DayRule::And => (
            "and",
            match d {
                Dialect::Cronie | Dialect::Github => "at most one day field is restricted (a field starting with `*`, such as `*/3`, counts as unrestricted), so a day must match both fields",
                Dialect::K8s => "at most one day field is restricted (only exactly `*`, `?` or `*/1` count as unrestricted), so a day must match both fields",
                _ => "a day must match both fields",
            },
        ),
        DayRule::DomOnly => ("day_of_month_only", "day-of-week is `?`: only the day-of-month field selects days"),
        DayRule::DowOnly => ("day_of_week_only", "day-of-month is `?`: only the day-of-week field selects days"),
    };
    let (dst_text, _) = dst_explanation(policy);
    let job_kind = if s.is_wildcard_job() { "wildcard" } else { "fixed-time" };

    // Summary.
    let run_list: Vec<String> = runs.iter().take(3).map(|r| r.1.clone()).collect();
    let mut summary = if runs.is_empty() {
        format!("`{expr}` ({}) has no {} run {} {from_text}.", d.name(), if prev { "previous" } else { "next" }, if prev { "before" } else { "after" })
    } else {
        format!(
            "`{expr}` as {} in {}: {} runs {}{}.",
            d.name(),
            zone.name(),
            if prev { "previous" } else { "next" },
            run_list.join(", "),
            if runs.len() > 3 { " and more" } else { "" }
        )
    };
    if rule == "or" {
        summary.push_str(" Day rule: a day runs when EITHER its day of the month OR its weekday matches, not only days that match both.");
    }
    let warn: Vec<String> =
        findings.iter().filter(|f| f.severity >= Severity::Warning).map(|f| format!("{} ({})", f.code, f.message)).collect();
    if !warn.is_empty() {
        summary.push_str(&format!(" Warnings: {}.", warn.join("; ")));
    }

    let mut o = base(true, None);
    o.extend([
        (
            "runs",
            json::arr(
                runs.into_iter()
                    .map(|(u, l, w)| json::obj(vec![("utc", json::s(u)), ("local", json::s(l)), ("weekday", json::s(w))]))
                    .collect(),
            ),
        ),
        ("more_runs", json::b(more)),
        ("fields", json::arr(fields)),
        ("day_rule", json::obj(vec![("rule", json::s(rule)), ("explanation", json::s(rule_text))])),
        (
            "dst",
            json::obj(vec![
                ("policy", json::s(policy.name())),
                ("job_kind", json::s(job_kind)),
                ("zone_has_dst", json::b(!zone.is_fixed())),
                ("explanation", json::s(dst_text)),
                ("basis", json::s(dst_basis(d))),
            ]),
        ),
        ("findings", json::arr(findings_json)),
        ("compared_dialects", json::strs(family.iter().map(|x| x.name()))),
        ("notes", json::strs(notes)),
    ]);
    ToolResult::ok(summary, json::obj(o))
}

// ===========================================================================
// semver_check
// ===========================================================================

const SEMVER_DESCRIPTION: &str = "\
Whether versions satisfy an npm version range, decided exactly as node-semver 7.8.6 (what npm, \
pnpm and yarn use for package.json) decides. Call this instead of reasoning about `^`, `~`, x-ranges, \
hyphen ranges, `||` or prerelease tags. Returns, per version, satisfies plus the reason \
(outside the range, or excluded by npm's prerelease rule), the range desugared into plain \
comparators exactly as node prints `new Range(r).range` (`^0.2.3` is `>=0.2.3 <0.3.0-0`, \
`^0.0.3` is `>=0.0.3 <0.0.4-0`), and maxSatisfying. Common mistakes it catches: `1.3.0-beta` does \
NOT satisfy `^1.2.0` (a prerelease only matches a comparator with the same major.minor.patch \
and a prerelease); `^0.2.3` does not allow 0.3.0; a bare `1.0` in npm means `1.0.x`, while \
Cargo reads `1.0` as `^1.0`. Only npm semantics: Cargo, PEP 440 and Go modules differ.";

const SEMVER_INPUT: &str = r#"{
  "type": "object",
  "properties": {
    "range": {"type": "string", "maxLength": 4096, "description": "npm range, e.g. ^1.2.0, ~0.3, >=1.0.0 <2.0.0 || 3.x, 1.2 - 2.0, *"},
    "versions": {"type": "array", "maxItems": 1000, "items": {"type": "string", "maxLength": 300},
      "description": "Versions to test (may be empty to only desugar the range)."}
  },
  "required": ["range", "versions"],
  "additionalProperties": false
}"#;

const SEMVER_OUTPUT: &str = r#"{
  "type": "object",
  "properties": {
    "range": {"type": "string"},
    "valid": {"type": "boolean"},
    "desugared": {"type": ["string", "null"]},
    "comparator_sets": {"type": ["array", "null"], "items": {"type": "array", "items": {"type": "string"}}},
    "results": {"type": "array", "items": {"type": "object", "properties": {
      "version": {"type": "string"}, "valid": {"type": "boolean"}, "normalized": {"type": ["string", "null"]},
      "satisfies": {"type": "boolean"},
      "reason": {"type": "string", "enum": ["satisfies", "outside_range", "prerelease_excluded", "invalid_version", "invalid_range"]}},
      "required": ["version", "valid", "normalized", "satisfies", "reason"], "additionalProperties": false}},
    "max_satisfying": {"type": ["string", "null"]},
    "engine": {"type": "string"},
    "notes": {"type": "array", "items": {"type": "string"}}
  },
  "required": ["range", "valid", "desugared", "comparator_sets", "results", "max_satisfying", "engine", "notes"],
  "additionalProperties": false
}"#;

fn semver_tool() -> Tool {
    Tool::new("semver_check", "Which versions an npm range accepts", SEMVER_DESCRIPTION, SEMVER_INPUT, semver_check)
        .output_schema(SEMVER_OUTPUT)
        .read_only()
        .idempotent()
}

/// A bare partial version such as `1.0` or `2` (no operator): npm reads it
/// as an x-range, Cargo as a caret requirement.
fn bare_partial(tok: &str) -> bool {
    let t = tok.trim_start_matches(['v', '=']);
    let parts: Vec<&str> = t.split('.').collect();
    (1..=2).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn semver_check(args: &Json) -> ToolResult {
    let range_text = arg_str(args, "range").unwrap_or("");
    let versions = arg_strs(args, "versions");
    let range = Range::parse(range_text);
    let mut notes: Vec<String> = Vec::new();
    let mut results = Vec::new();
    let mut best: Option<(&str, Version)> = None;
    let (mut n_sat, mut n_pre) = (0usize, 0usize);
    let mut pre_excluded: Vec<String> = Vec::new();
    for &vt in &versions {
        let v = Version::parse(vt);
        let (sat, reason) = match (&range, &v) {
            (None, _) => (false, "invalid_range"),
            (_, None) => (false, "invalid_version"),
            (Some(r), Some(v)) => {
                if r.test(v) {
                    (true, "satisfies")
                } else if v.is_prerelease() && r.test_comparators(v) {
                    (false, "prerelease_excluded")
                } else {
                    (false, "outside_range")
                }
            }
        };
        if sat {
            n_sat += 1;
            let v = v.clone().unwrap();
            // node's maxSatisfying: a later version replaces the best only if greater.
            if best.as_ref().is_none_or(|(_, b)| *b < v) {
                best = Some((vt, v));
            }
        }
        if reason == "prerelease_excluded" {
            n_pre += 1;
            if pre_excluded.len() < 3 {
                pre_excluded.push(vt.to_string());
            }
        }
        results.push(json::obj(vec![
            ("version", json::s(vt)),
            ("valid", json::b(v.is_some())),
            ("normalized", opt_s(v.as_ref().map(|x| x.to_string()))),
            ("satisfies", json::b(sat)),
            ("reason", json::s(reason)),
        ]));
    }
    let desugared = range.as_ref().map(|r| r.to_string());
    let sets = desugared.as_ref().map(|d| {
        json::arr(d.split("||").map(|set| json::strs(set.split(' ').filter(|c| !c.is_empty()))).collect())
    });
    if n_pre > 0 {
        let example = pre_excluded.first().and_then(|v| Version::parse(v)).map(|v| v.to_string()).unwrap_or_default();
        notes.push(format!(
            "npm prerelease rule: a prerelease version ({}) satisfies a range only if some comparator in the same `||` set has the same major.minor.patch and a prerelease tag, even when the version is inside the numeric bounds. To accept it, the set needs such a comparator (for example `>={example}`), or code must pass includePrerelease: true.",
            and_list(&pre_excluded)
        ));
    }
    if range.is_some() && range_text.split(|c: char| c.is_whitespace() || c == '|').any(bare_partial) {
        notes.push("A bare `1.0` or `1` in npm is an x-range (`1.0` = `>=1.0.0 <1.1.0-0`); Cargo reads the same text as `^1.0` (>=1.0.0, <2.0.0). This tool answers for npm only.".into());
    }
    if desugared.as_deref() == Some("") {
        notes.push("The range matches every version that has no prerelease tag (`*`, `x` and an empty range are the same).".into());
    }
    let summary = match (&range, &desugared) {
        (None, _) => format!(
            "`{range_text}` is not a valid npm range (node-semver throws on it), so no version satisfies it. Valid forms: 1.2.3, ^1.2.3, ~1.2, 1.x, >=1.0.0 <2.0.0, 1.0.0 - 2.0.0, joined with ||."
        ),
        (Some(_), Some(d)) => {
            let mut s = format!("`{range_text}` means `{}` in npm.", if d.is_empty() { "*" } else { d.as_str() });
            if !versions.is_empty() {
                s.push_str(&format!(" {n_sat} of {} versions {} it", versions.len(), if n_sat == 1 { "satisfies" } else { "satisfy" }));
                match &best {
                    Some((b, _)) => s.push_str(&format!("; max satisfying: {b}.")),
                    None => s.push('.'),
                }
            }
            if n_pre > 0 {
                s.push_str(&format!(" {} excluded only by npm's prerelease rule.", and_list(&pre_excluded)));
            }
            s
        }
        _ => unreachable!(),
    };
    ToolResult::ok(
        summary,
        json::obj(vec![
            ("range", json::s(range_text)),
            ("valid", json::b(range.is_some())),
            ("desugared", opt_s(desugared.clone())),
            ("comparator_sets", json::opt(sets)),
            ("results", json::arr(results)),
            ("max_satisfying", opt_s(best.map(|(s, _)| s.to_string()))),
            ("engine", json::s("semverreq: node-semver 7.8.6 semantics (default options, includePrerelease=false)")),
            ("notes", json::strs(notes)),
        ]),
    )
}

// ===========================================================================
// license_check
// ===========================================================================

const LICENSE_DESCRIPTION: &str = "\
Validate an SPDX license expression exactly as npm does (spdx-expression-parse 5.0.0 with \
spdx-license-ids 3.0.24, the validator behind package.json `license`), and check it against a \
list of approved licenses exactly as npm spdx-satisfies 6.0.1 does. Call this instead of guessing \
whether an id exists, how AND/OR/WITH group, or whether a dual-licensed dependency passes a \
policy. Returns validity, the parse tree (`ast`, S-expression), a canonical infix form, every \
license with deprecated ids flagged (GPL-3.0 -> GPL-3.0-only or GPL-3.0-or-later), unknown ids with \
a suggested spelling, and with `approved`: whether it is satisfied, by which licenses, and what \
each alternative is missing. Common mistakes it catches: ids are case-sensitive (`mit` is \
invalid), `Apache 2.0` is not an id, AND binds tighter than OR, `GPL-2.0+` must have no space \
before `+`, and `GPL-2.0-or-later` approved covers GPL-3.0.";

const LICENSE_INPUT: &str = r#"{
  "type": "object",
  "properties": {
    "expression": {"type": "string", "maxLength": 4096, "description": "SPDX license expression, e.g. MIT, (MIT OR Apache-2.0) AND BSD-3-Clause, GPL-2.0-only WITH Classpath-exception-2.0"},
    "approved": {"type": "array", "maxItems": 500, "items": {"type": "string", "minLength": 1, "maxLength": 300},
      "description": "Optional policy: licenses that are allowed, each a single license (GPL-2.0-or-later, MIT, Apache-2.0 WITH LLVM-exception); no AND/OR."}
  },
  "required": ["expression"],
  "additionalProperties": false
}"#;

const LICENSE_OUTPUT: &str = r#"{
  "type": "object",
  "properties": {
    "expression": {"type": "string"},
    "valid": {"type": "boolean"},
    "ast": {"type": ["string", "null"]},
    "normalized": {"type": ["string", "null"]},
    "licenses": {"type": "array", "items": {"type": "object", "properties": {
      "id": {"type": "string"}, "plus": {"type": "boolean"}, "exception": {"type": ["string", "null"]},
      "kind": {"type": "string", "enum": ["license", "license_ref"]},
      "deprecated": {"type": "boolean"}, "replacement": {"type": ["string", "null"]}},
      "required": ["id", "plus", "exception", "kind", "deprecated", "replacement"], "additionalProperties": false}},
    "problems": {"type": "array", "items": {"type": "object", "properties": {
      "token": {"type": "string"}, "problem": {"type": "string"}, "suggestion": {"type": ["string", "null"]}},
      "required": ["token", "problem", "suggestion"], "additionalProperties": false}},
    "satisfies": {"type": ["boolean", "null"]},
    "satisfied_by": {"type": ["array", "null"], "items": {"type": "string"}},
    "alternatives": {"type": ["array", "null"], "items": {"type": "object", "properties": {
      "licenses": {"type": "array", "items": {"type": "string"}}, "approved": {"type": "boolean"},
      "missing": {"type": "array", "items": {"type": "string"}}},
      "required": ["licenses", "approved", "missing"], "additionalProperties": false}},
    "engine": {"type": "string"},
    "notes": {"type": "array", "items": {"type": "string"}}
  },
  "required": ["expression", "valid", "ast", "normalized", "licenses", "problems", "satisfies", "satisfied_by",
    "alternatives", "engine", "notes"],
  "additionalProperties": false
}"#;

fn license_tool() -> Tool {
    Tool::new("license_check", "Is this license expression valid and approved", LICENSE_DESCRIPTION, LICENSE_INPUT, license_check)
        .output_schema(LICENSE_OUTPUT)
        .read_only()
        .idempotent()
}

/// What the SPDX license list says to use instead of a deprecated id.
fn deprecated_replacement(id: &str, plus: bool) -> Option<String> {
    let family = ["AGPL-1.0", "AGPL-3.0", "GFDL-1.1", "GFDL-1.2", "GFDL-1.3", "GPL-1.0", "GPL-2.0", "GPL-3.0", "LGPL-2.0", "LGPL-2.1", "LGPL-3.0"];
    if family.contains(&id) {
        return Some(if plus { format!("{id}-or-later") } else { format!("{id}-only or {id}-or-later") });
    }
    let with = |base: &str, exc: &str| Some(format!("{base} WITH {exc}"));
    match id {
        "GPL-2.0-with-GCC-exception" => with("GPL-2.0-only", "GCC-exception-2.0"),
        "GPL-2.0-with-autoconf-exception" => with("GPL-2.0-only", "Autoconf-exception-2.0"),
        "GPL-2.0-with-bison-exception" => with("GPL-2.0-only", "Bison-exception-2.2"),
        "GPL-2.0-with-classpath-exception" => with("GPL-2.0-only", "Classpath-exception-2.0"),
        "GPL-2.0-with-font-exception" => with("GPL-2.0-only", "Font-exception-2.0"),
        "GPL-3.0-with-GCC-exception" => with("GPL-3.0-only", "GCC-exception-3.1"),
        "GPL-3.0-with-autoconf-exception" => with("GPL-3.0-only", "Autoconf-exception-3.0"),
        _ => None,
    }
}

fn is_ref(id: &str) -> bool {
    id.starts_with("LicenseRef-") || (id.starts_with("DocumentRef-") && id.contains(":LicenseRef-"))
}

/// Case-insensitive lookup in the license and exception id tables.
fn lookup_ci(t: &str) -> Option<String> {
    let l = t.to_ascii_lowercase();
    spdx::license_ids().iter().chain(spdx::exception_ids()).find(|x| x.to_ascii_lowercase() == l).map(|x| x.to_string())
}

/// Case-insensitive lookup in the id tables, then a few common spellings.
fn suggest(token: &str) -> Option<String> {
    let find = lookup_ci;
    if let Some(s) = find(token) {
        return Some(s);
    }
    let l = token.to_ascii_lowercase();
    // GPLv3, GPL3, GPL-3, LGPLv2.1, AGPL3 ...
    for fam in ["agpl", "lgpl", "gpl"] {
        if let Some(rest) = l.strip_prefix(fam) {
            let ver = rest.trim_start_matches(['-', 'v']);
            let (ver, plus) = match ver.strip_suffix('+') {
                Some(v) => (v, true),
                None => (ver, false),
            };
            if !ver.is_empty() && ver.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                let ver = if ver.contains('.') { ver.to_string() } else { format!("{ver}.0") };
                let id = format!("{}-{ver}-{}", fam.to_ascii_uppercase(), if plus { "or-later" } else { "only" });
                if spdx::is_known_license(&id) {
                    return Some(id);
                }
            }
        }
    }
    let try_ver = |base: &str| -> Option<String> {
        for cand in [format!("{base}.0"), format!("{base}-2.0"), format!("{base}-1.0")] {
            if let Some(s) = find(&cand) {
                return Some(s);
            }
        }
        None
    };
    match l.as_str() {
        "apache" | "apache2" | "apache-2" | "asl2" | "asl-2.0" => Some("Apache-2.0".into()),
        "bsd" => Some("BSD-2-Clause or BSD-3-Clause (read the license text)".into()),
        "mit-license" => Some("MIT".into()),
        _ => try_ver(token),
    }
}

/// Tokens of an expression that npm rejects, with what is wrong.
fn diagnose(expr: &str) -> Vec<(String, String, Option<String>)> {
    let mut out = Vec::new();
    let spaced = expr.replace('(', " ( ").replace(')', " ) ");
    let toks: Vec<&str> = spaced.split_whitespace().collect();
    let mut prev_with = false;
    let mut skip_next = false;
    for (i, &t) in toks.iter().enumerate() {
        if std::mem::take(&mut skip_next) {
            continue;
        }
        if t == "(" || t == ")" {
            prev_with = false;
            continue;
        }
        let up = t.to_ascii_uppercase();
        if up == "AND" || up == "OR" || up == "WITH" {
            prev_with = up == "WITH";
            continue;
        }
        if t == "+" {
            out.push((t.into(), "a `+` must follow the license id with no space (GPL-2.0+)".into(), None));
            continue;
        }
        let id = t.strip_suffix('+').unwrap_or(t);
        let next = toks.get(i + 1).copied().filter(|n| !matches!(*n, "(" | ")") && !matches!(n.to_ascii_uppercase().as_str(), "AND" | "OR" | "WITH"));
        if prev_with {
            if !spdx::is_known_exception(id) {
                let problem = if spdx::is_known_license(id) {
                    "WITH must be followed by a license exception id, not a license"
                } else {
                    "unknown license exception id (ids are case-sensitive)"
                };
                out.push((t.into(), problem.into(), suggest(id).filter(|s| spdx::is_known_exception(s))));
            }
        } else if is_ref(id) {
            if !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b':')) {
                out.push((t.into(), "LicenseRef-/DocumentRef- ids may contain only letters, digits, `-` and `.`".into(), None));
            }
        } else if spdx::is_known_exception(id) {
            out.push((t.into(), "a license exception can only follow WITH".into(), None));
        } else if !spdx::is_known_license(id) {
            // `Apache 2.0` -> `Apache-2.0`: the two tokens are one id with a space
            match next.and_then(|n| lookup_ci(&format!("{id}-{n}")).map(|s| (n, s))) {
                Some((n, s)) => {
                    out.push((format!("{t} {n}"), "not a license id: SPDX ids contain no spaces".into(), Some(s)));
                    skip_next = true;
                }
                None => out.push((t.into(), "unknown license id (ids are case-sensitive)".into(), suggest(id))),
            }
        }
        prev_with = false;
    }
    out
}

fn collect_simple(e: &spdx::Expr, out: &mut Vec<(String, bool, Option<String>)>) {
    match e {
        spdx::Expr::Simple { id, plus, exception } => out.push((id.clone(), *plus, exception.clone())),
        spdx::Expr::And(l, r) | spdx::Expr::Or(l, r) => {
            collect_simple(l, out);
            collect_simple(r, out);
        }
    }
}

fn simple_text(id: &str, plus: bool, exception: &Option<String>) -> String {
    let mut s = id.to_string();
    if plus {
        s.push('+');
    }
    if let Some(e) = exception {
        s.push_str(" WITH ");
        s.push_str(e);
    }
    s
}

/// Disjunctive normal form (alternatives of AND-groups), or None past `cap`.
fn dnf(e: &spdx::Expr, cap: usize) -> Option<Vec<Vec<String>>> {
    match e {
        spdx::Expr::Simple { id, plus, exception } => Some(vec![vec![simple_text(id, *plus, exception)]]),
        spdx::Expr::Or(l, r) => {
            let mut a = dnf(l, cap)?;
            a.extend(dnf(r, cap)?);
            (a.len() <= cap).then_some(a)
        }
        spdx::Expr::And(l, r) => {
            let (a, b) = (dnf(l, cap)?, dnf(r, cap)?);
            if a.len() * b.len() > cap {
                return None;
            }
            let mut out = Vec::new();
            for x in &a {
                for y in &b {
                    let mut g = x.clone();
                    for s in y {
                        if !g.contains(s) {
                            g.push(s.clone());
                        }
                    }
                    out.push(g);
                }
            }
            Some(out)
        }
    }
}

fn license_check(args: &Json) -> ToolResult {
    let expr = arg_str(args, "expression").unwrap_or("");
    let approved_given = json::get(args, "approved").is_some();
    let approved = arg_strs(args, "approved");

    // The policy must itself be valid: report bad entries so the caller can fix them.
    let mut bad: Vec<String> = Vec::new();
    for a in &approved {
        match spdx::parse(a) {
            Ok(spdx::Expr::Simple { .. }) if spdx::satisfies(a, &[a]).is_err() => {
                bad.push(format!("{a:?} needs upper-case WITH and no WITH after a LicenseRef (spdx-satisfies parses with the older spdx-expression-parse 3.0.1)"))
            }
            Ok(spdx::Expr::Simple { .. }) => {}
            Ok(_) => bad.push(format!("{a:?} is an AND/OR expression; list each license separately")),
            Err(_) => {
                let hint = diagnose(a).into_iter().find_map(|(_, _, s)| s).map(|s| format!(" (did you mean {s}?)")).unwrap_or_default();
                bad.push(format!("{a:?} is not a valid SPDX license{hint}"));
            }
        }
    }
    if !bad.is_empty() {
        return ToolResult::error(format!(
            "`approved` must list single SPDX licenses (spdx-satisfies throws otherwise): {}",
            bad.join("; ")
        ));
    }

    let mut notes: Vec<String> = Vec::new();
    let trimmed = expr.trim();
    let upper = trimmed.to_ascii_uppercase();
    if upper == "UNLICENSED" || upper == "UNLICENCED" || upper.starts_with("SEE LICENSE IN ") || upper.starts_with("SEE LICENCE IN ") {
        notes.push("npm accepts `UNLICENSED` and `SEE LICENSE IN <file>` in package.json as special values (proprietary or custom license); they are not SPDX expressions, so tools that read SPDX (SBOMs, license scanners) reject them.".into());
    }

    let parsed = spdx::parse(expr);
    let (valid, ast, normalized, licenses, problems, satisfies, satisfied_by, alternatives);
    match &parsed {
        Ok(e) => {
            valid = true;
            ast = Some(e.canonical());
            normalized = Some(e.infix());
            let mut simple = Vec::new();
            collect_simple(e, &mut simple);
            let mut seen: Vec<String> = Vec::new();
            licenses = simple
                .iter()
                .filter(|(id, plus, ex)| {
                    let k = simple_text(id, *plus, ex);
                    let new = !seen.contains(&k);
                    seen.push(k);
                    new
                })
                .map(|(id, plus, ex)| {
                    let dep = spdx::is_deprecated_license(id);
                    json::obj(vec![
                        ("id", json::s(id.clone())),
                        ("plus", json::b(*plus)),
                        ("exception", opt_s(ex.clone())),
                        ("kind", json::s(if is_ref(id) { "license_ref" } else { "license" })),
                        ("deprecated", json::b(dep)),
                        ("replacement", opt_s(if dep { deprecated_replacement(id, *plus) } else { None })),
                    ])
                })
                .collect::<Vec<_>>();
            let deps: Vec<String> = simple.iter().filter(|(id, ..)| spdx::is_deprecated_license(id)).map(|(id, ..)| id.clone()).collect();
            if !deps.is_empty() {
                notes.push(format!(
                    "{} {} deprecated in the SPDX license list: npm still accepts {}, but SBOM and compliance tools may flag {}; use the replacement shown per license.",
                    and_list(&deps),
                    if deps.len() == 1 { "is" } else { "are" },
                    if deps.len() == 1 { "it" } else { "them" },
                    if deps.len() == 1 { "it" } else { "them" }
                ));
            }
            if simple.iter().any(|(id, plus, _)| *plus && (id.ends_with("-only") || id.ends_with("-or-later"))) {
                notes.push("`+` after an id that already says -only or -or-later is accepted by npm but contradictory; write the -or-later id alone.".into());
            }
            problems = Vec::new();
            let verdict = if approved_given { Some(spdx::satisfies(expr, &approved)) } else { None };
            if let Some(Err(_)) = verdict {
                if spdx::satisfies(expr, &[]).is_err() {
                    notes.push(format!(
                        "npm's policy check (spdx-satisfies 6.0.1) parses with the older spdx-expression-parse 3.0.1, which requires upper-case AND/OR/WITH and allows no WITH after a LicenseRef, so it throws on this expression; write it as `{}`.",
                        normalized.as_deref().unwrap_or("")
                    ));
                } else {
                    let mut odd: Vec<String> = simple.iter().map(|(id, _, _)| id.clone()).collect();
                    odd.extend(approved.iter().map(|a| a.to_string()));
                    odd.retain(|id| id.ends_with("-invariants-or-later"));
                    odd.sort();
                    odd.dedup();
                    notes.push(format!(
                        "npm's policy check (spdx-satisfies 6.0.1) throws when it compares {} with a different license (spdx-compare cannot turn that id into a version range), so there is no npm verdict; decide this one by hand.",
                        if odd.is_empty() { "a GFDL-*-invariants-or-later license".to_string() } else { and_list(&odd) }
                    ));
                }
            }
            if let Some(Ok(ok)) = verdict {
                satisfies = Some(ok);
                match dnf(e, 64) {
                    Some(groups) => {
                        let mut alts = Vec::new();
                        let mut by = None;
                        for g in &groups {
                            let joined = g.join(" AND ");
                            let g_ok = spdx::satisfies(&joined, &approved).unwrap_or(false);
                            let missing: Vec<String> =
                                g.iter().filter(|x| !spdx::satisfies(x, &approved).unwrap_or(false)).cloned().collect();
                            if g_ok && by.is_none() {
                                by = Some(g.clone());
                            }
                            alts.push(json::obj(vec![
                                ("licenses", json::strs(g.iter().cloned())),
                                ("approved", json::b(g_ok)),
                                ("missing", json::strs(missing)),
                            ]));
                        }
                        satisfied_by = by.map(|v| json::strs(v));
                        alternatives = Some(json::arr(alts));
                    }
                    None => {
                        satisfied_by = None;
                        alternatives = None;
                        notes.push("The expression has more than 64 alternatives once expanded; only the overall verdict is given.".into());
                    }
                }
            } else {
                satisfies = None;
                satisfied_by = None;
                alternatives = None;
            }
        }
        Err(_) => {
            valid = false;
            ast = None;
            normalized = None;
            licenses = Vec::new();
            let mut p = diagnose(expr);
            if p.is_empty() {
                let problem = if expr.trim().is_empty() {
                    "empty expression"
                } else {
                    "syntax error: check parentheses and that AND/OR/WITH sit between two operands"
                };
                p.push((expr.to_string(), problem.into(), None));
            }
            problems = p
                .into_iter()
                .map(|(t, pr, s)| json::obj(vec![("token", json::s(t)), ("problem", json::s(pr)), ("suggestion", opt_s(s))]))
                .collect();
            satisfies = None; // npm's spdx-satisfies throws on an invalid expression
            satisfied_by = None;
            alternatives = None;
        }
    }

    let summary = if !valid {
        let listed: Vec<String> = problems
            .iter()
            .map(|p| {
                let tok = json::get(p, "token").and_then(json::as_str).unwrap_or("");
                let pr = json::get(p, "problem").and_then(json::as_str).unwrap_or("");
                let sug = json::get(p, "suggestion").and_then(json::as_str).map(|s| format!(" (did you mean {s}?)")).unwrap_or_default();
                format!("`{tok}`: {pr}{sug}")
            })
            .collect();
        format!("`{expr}` is not a valid SPDX expression for npm: {}.", listed.join("; "))
    } else {
        let mut s = format!("`{expr}` is valid; it parses as {}.", ast.as_deref().unwrap_or(""));
        match satisfies {
            Some(true) => {
                let by = satisfied_by.as_ref().and_then(json::as_array).map(|a| a.iter().filter_map(json::as_str).collect::<Vec<_>>().join(" AND "));
                s.push_str(&format!(" It satisfies the approved list{}.", by.map(|b| format!(" through {b}")).unwrap_or_default()));
            }
            Some(false) => s.push_str(" It does NOT satisfy the approved list (see alternatives for what each option is missing)."),
            None => {}
        }
        s
    };
    ToolResult::ok(
        summary,
        json::obj(vec![
            ("expression", json::s(expr)),
            ("valid", json::b(valid)),
            ("ast", opt_s(ast)),
            ("normalized", opt_s(normalized)),
            ("licenses", json::arr(licenses)),
            ("problems", json::arr(problems)),
            ("satisfies", satisfies.map(json::b).unwrap_or(Json::Null)),
            ("satisfied_by", json::opt(satisfied_by)),
            ("alternatives", json::opt(alternatives)),
            ("engine", json::s("spdx: npm spdx-expression-parse 5.0.0 (spdx-license-ids 3.0.24, spdx-exceptions 2.5.0), spdx-satisfies 6.0.1")),
            ("notes", json::strs(notes)),
        ]),
    )
}

// ===========================================================================
// k8s_quantity
// ===========================================================================

const K8S_DESCRIPTION: &str = "\
Kubernetes resource quantities (`cpu: 250m`, `memory: 1.5Gi`, `storage: 10e9`) exactly as the \
API server reads them (k8s.io/apimachinery resource.Quantity v0.37.3, bit for bit). Call this \
instead of converting units or comparing requests and limits yourself. Returns, per string, \
whether the API server accepts it, the canonical form it stores and prints (String()), the \
format, the exact value, Value() and MilliValue() (rounded up), warnings where the stored value \
or output surprises (rejected strings, `1000E` serializing as `1`, precision below 1n rounded \
up, input echoed verbatim), and the exact numeric order of all of them. Common mistakes it \
catches: `1Gi` (2^30) is larger than `1G` (10^9); `0.5` CPU equals `500m`; `1.5Gi` is stored as \
`1536Mi`; `1e3` and `1k` are equal; lower-case `k` is decimal and `Ki` binary; `1KB`, `1gb` and \
`1 Gi` are rejected.";

const K8S_INPUT: &str = r#"{
  "type": "object",
  "properties": {
    "quantities": {"type": "array", "minItems": 1, "maxItems": 100, "items": {"type": "string", "maxLength": 4096},
      "description": "Quantity strings as written in a manifest, e.g. [\"500m\", \"0.5\", \"1Gi\", \"1G\"]"},
    "compare": {"type": "boolean", "description": "Also return the exact ascending order of the valid quantities (default true)."}
  },
  "required": ["quantities"],
  "additionalProperties": false
}"#;

const K8S_OUTPUT: &str = r#"{
  "type": "object",
  "properties": {
    "quantities": {"type": "array", "items": {"type": "object", "properties": {
      "input": {"type": "string"}, "valid": {"type": "boolean"}, "error": {"type": ["string", "null"]},
      "canonical": {"type": ["string", "null"]},
      "format": {"type": ["string", "null"], "enum": ["DecimalSI", "BinarySI", "DecimalExponent", null]},
      "exact": {"type": ["string", "null"]}, "value": {"type": ["string", "null"]}, "milli_value": {"type": ["string", "null"]},
      "findings": {"type": "array", "items": {"type": "object", "properties": {
        "code": {"type": "string"}, "severity": {"type": "string", "enum": ["info", "warning", "error"]}, "message": {"type": "string"}},
        "required": ["code", "severity", "message"], "additionalProperties": false}}},
      "required": ["input", "valid", "error", "canonical", "format", "exact", "value", "milli_value", "findings"],
      "additionalProperties": false}},
    "order": {"type": ["array", "null"], "items": {"type": "array", "items": {"type": "string"}}},
    "engine": {"type": "string"}
  },
  "required": ["quantities", "order", "engine"],
  "additionalProperties": false
}"#;

fn k8s_tool() -> Tool {
    Tool::new("k8s_quantity", "What Kubernetes stores for a quantity", K8S_DESCRIPTION, K8S_INPUT, k8s_quantity)
        .output_schema(K8S_OUTPUT)
        .read_only()
        .idempotent()
}

/// `±digits·10^exp` as a plain decimal when it is short, else scientific.
fn exact_decimal(neg: bool, digits: &str, exp: i64) -> String {
    let sign = if neg { "-" } else { "" };
    if digits == "0" {
        return "0".into();
    }
    let len = digits.len() as i64;
    if (0..=30).contains(&exp) {
        return format!("{sign}{digits}{}", "0".repeat(exp as usize));
    }
    if exp < 0 && -exp <= 30 {
        let point = len + exp;
        return if point > 0 {
            format!("{sign}{}.{}", &digits[..point as usize], &digits[point as usize..])
        } else {
            format!("{sign}0.{}{digits}", "0".repeat((-point) as usize))
        };
    }
    let e = exp + len - 1;
    if len == 1 { format!("{sign}{digits}e{e}") } else { format!("{sign}{}.{}e{e}", &digits[..1], &digits[1..]) }
}

fn format_name(f: Format) -> Option<&'static str> {
    match f {
        Format::DecimalSI => Some("DecimalSI"),
        Format::BinarySI => Some("BinarySI"),
        Format::DecimalExponent => Some("DecimalExponent"),
        Format::Empty => None,
    }
}

fn k8s_quantity(args: &Json) -> ToolResult {
    let inputs = arg_strs(args, "quantities");
    let compare = json::get(args, "compare").and_then(json::as_bool).unwrap_or(true);
    let mut items = Vec::new();
    let mut valid: Vec<(&str, Quantity)> = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    for &input in &inputs {
        let findings: Vec<Json> = k8squantity::lint::check(input)
            .iter()
            .filter(|f| !matches!(f, k8squantity::lint::Finding::Rejected(_)))
            .map(|f| json::obj(vec![("code", json::s(f.code())), ("severity", json::s(f.severity().to_string())), ("message", json::s(f.to_string()))]))
            .collect();
        match Quantity::parse(input) {
            Ok(q) => {
                let (neg, digits, exp) = q.decimal_parts();
                let canonical = q.to_string();
                let exact = exact_decimal(neg, &digits, exp);
                let summary_part = if canonical == input { format!("{input} = {exact}") } else { format!("{input} is stored as {canonical} (= {exact})") };
                parts.push(summary_part);
                items.push(json::obj(vec![
                    ("input", json::s(input)),
                    ("valid", json::b(true)),
                    ("error", Json::Null),
                    ("canonical", json::s(canonical)),
                    ("format", opt_s(format_name(q.format()).map(String::from))),
                    ("exact", json::s(exact)),
                    ("value", json::s(q.value().to_string())),
                    ("milli_value", json::s(q.milli_value().to_string())),
                    ("findings", json::arr(findings)),
                ]));
                valid.push((input, q));
            }
            Err(e) => {
                parts.push(format!("{input:?} is rejected ({e})"));
                items.push(json::obj(vec![
                    ("input", json::s(input)),
                    ("valid", json::b(false)),
                    ("error", json::s(format!("rejected by apimachinery: {e}"))),
                    ("canonical", Json::Null),
                    ("format", Json::Null),
                    ("exact", Json::Null),
                    ("value", Json::Null),
                    ("milli_value", Json::Null),
                    ("findings", json::arr(findings)),
                ]));
            }
        }
    }
    let order = if compare && !valid.is_empty() {
        let mut sorted: Vec<&(&str, Quantity)> = valid.iter().collect();
        sorted.sort_by(|a, b| a.1.cmp(&b.1));
        let mut groups: Vec<Vec<&str>> = Vec::new();
        let mut last: Option<&Quantity> = None;
        for (s, q) in sorted {
            if last.is_some_and(|l| l.cmp(q).is_eq()) {
                groups.last_mut().unwrap().push(s);
            } else {
                groups.push(vec![s]);
            }
            last = Some(q);
        }
        Some(groups)
    } else {
        None
    };
    let mut summary = parts.join("; ");
    if let Some(g) = &order {
        if valid.len() > 1 {
            let chain: Vec<String> = g.iter().map(|grp| grp.join(" = ")).collect();
            summary.push_str(&format!(". Order: {}", chain.join(" < ")));
        }
    }
    summary.push('.');
    ToolResult::ok(
        summary,
        json::obj(vec![
            ("quantities", json::arr(items)),
            ("order", json::opt(order.map(|g| json::arr(g.into_iter().map(json::strs).collect())))),
            ("engine", json::s(format!("k8squantity: apimachinery {} resource.Quantity", k8squantity::APIMACHINERY_VERSION))),
        ]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_lists() {
        assert_eq!(compact(0b111110, 0, 6, |i| WEEKDAYS[i as usize].to_string()), "Mon-Fri");
        assert_eq!(compact(1 | 1 << 15 | 1 << 30 | 1 << 45, 0, 59, |v| v.to_string()), "0,15,30,45");
        assert_eq!(compact(0b110, 0, 6, |v| v.to_string()), "1,2");
        assert_eq!(compact(u64::MAX, 0, 59, |v| v.to_string()), "*");
    }

    #[test]
    fn exact_decimals() {
        assert_eq!(exact_decimal(false, "15", 2), "1500");
        assert_eq!(exact_decimal(false, "15", -1), "1.5");
        assert_eq!(exact_decimal(false, "1", -3), "0.001");
        assert_eq!(exact_decimal(true, "25", -3), "-0.025");
        assert_eq!(exact_decimal(false, "1", 40), "1e40");
        assert_eq!(exact_decimal(false, "123", -40), "1.23e-38");
        assert_eq!(exact_decimal(false, "0", 0), "0");
    }

    #[test]
    fn specials() {
        assert_eq!(special_reading("day_of_week", "6#3").as_deref(), Some("the third Friday of the month"));
        assert_eq!(special_reading("day_of_week", "MON#1").as_deref(), Some("the first Monday of the month"));
        assert_eq!(special_reading("day_of_week", "6L").as_deref(), Some("the last Friday of the month"));
        assert_eq!(special_reading("day_of_month", "L-3").as_deref(), Some("3 days before the last day of the month"));
        assert_eq!(special_reading("day_of_month", "15W").as_deref(), Some("the weekday (Mon-Fri) nearest to day 15, within the same month"));
        assert_eq!(special_reading("day_of_month", "1-5"), None);
    }

    #[test]
    fn suggestions() {
        assert_eq!(suggest("mit").as_deref(), Some("MIT"));
        assert_eq!(suggest("GPLv3").as_deref(), Some("GPL-3.0-only"));
        assert_eq!(suggest("LGPLv2.1+").as_deref(), Some("LGPL-2.1-or-later"));
        assert_eq!(suggest("apache-2").as_deref(), Some("Apache-2.0"));
        assert_eq!(suggest("zzz-not-a-license"), None);
        let d = diagnose("Apache 2.0 OR mit");
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].0.as_str(), d[0].2.as_deref()), ("Apache 2.0", Some("Apache-2.0")));
        assert_eq!((d[1].0.as_str(), d[1].2.as_deref()), ("mit", Some("MIT")));
    }
}
