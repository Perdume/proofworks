# cronspec

Cron expressions as the schedulers that run them read them: cronie (the
Linux cron daemon), Kubernetes CronJob (robfig/cron), Quartz, GitHub Actions
and AWS EventBridge. Each dialect has its own parser, its own day-of-month /
day-of-week rule and its own daylight-saving policy, and `lint` shows where
the same text means different things, with a date that proves it.

The same five fields do not mean the same thing everywhere. `0 8 */3 * 1` is
"Mondays that are day 1, 4, 7, ..." to cron and "days 1, 4, 7, ... and every
Monday" to Kubernetes. `30 2 * * *` runs at 03:00 on the spring-forward day
under cron and not at all under a Kubernetes CronJob. `0 9 * * 7` is Sunday
to cron and an error to Kubernetes. And the libraries people use to compute
"next run" agree with cron on only 64-88% of cronspec's cronie conformance
cases (see
[FINDINGS.md](FINDINGS.md), which also lists seven defects and deviations in
croniter, cron-parser, robfig/cron and Quartz).

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.
- Time zones from TZif files (`/usr/share/zoneinfo`, feature `std`) or POSIX
  TZ rules; Unix seconds in and out.
- The cronie, Kubernetes and Quartz dialects are checked case by case against
  the real implementations (11,052 recorded cases, 0 mismatches).

## Use

```rust
use cronspec::{parse, Dialect, Zone, civil::parse_datetime};

let ny = Zone::load("America/New_York")?;                 // or Zone::posix(name, "EST5EDT,M3.2.0,M11.1.0")
let t = parse_datetime("2026-03-07T12:00:00Z").unwrap().0;
let cron = parse(Dialect::Cronie, "30 2 * * *")?;
cron.next_after(t, &ny);   // Some(2026-03-08T07:00:00Z): 03:00 EDT, when the skipped hour ends
let k8s = parse(Dialect::K8s, "30 2 * * *")?;
k8s.next_after(t, &ny);    // Some(2026-03-09T06:30:00Z): the CronJob skips March 8
for run in cron.iter_after(t, &ny).take(5) { /* ... */ }
```

`prev_before` goes backwards. `next_after_with(t, zone, policy)` applies
another DST policy (`DstPolicy::Fixed { gap, fold }` with `Gap::Skip |
Transition | Shift` and `Fold::Early | Late | Twice`). `parse` errors say why
the scheduler would refuse the line:

```
cronie: step in minute field: `5/step` is not cronie syntax: a step needs `*` or a range (`5-59/step`)
k8s: range in day-of-week field: `7`: weekdays are 0-6 or SUN-SAT (7 is not accepted)
```

`lint(expr)` / `lint_with(expr, &LintOptions { .. })` return findings, each
with a code, a severity and, where dialects disagree, a witness: a start
time and every dialect's next run from it.

CLI:

```
cronspec next    [-d DIALECT] [-z ZONE] [--from TIME] [-n N] [--dst POLICY] EXPR
cronspec prev    ...
cronspec lint    [-d D1,D2,..] [-z ZONE] [--from TIME] [--years N] EXPR...
cronspec lint    [-z ZONE] --crontab FILE
cronspec explain [-d DIALECT] EXPR
```

```
$ cronspec lint --from 2026-01-01T00:00:00Z '0 8 */3 * 1'
0 8 */3 * 1
  warning[runs-differ] runs differently: [cronie, github] (day-of-month AND day-of-week) vs [k8s] (day-of-month OR day-of-week): ...
    after 2026-01-01T00:00:00+00:00 (UTC):
      cronie  next run 2026-01-19T08:00:00+00:00
      k8s     next run 2026-01-01T08:00:00+00:00
      github  next run 2026-01-19T08:00:00+00:00
```

`lint --crontab` skips comments and variable lines and reports each schedule
with its line number. Exit status: 0 clean, 1 an expression that does not
parse or a finding at or above `--fail-on` (`warning` by default; `error` lets
warnings pass, `never` only reports), 2 usage or I/O error.

## Dialects

| dialect | fields | reference | DST policy |
|---|---|---|---|
| `cronie` | min hour dom mon dow, `@daily` etc. | cronie master 57c2913: `entry.c` transcribed state by state, crond's minute loop in `cron.c` | crond's: a fixed-time job in a skipped hour runs once when the gap ends, in a repeated hour once; a wildcard job is skipped / runs in both passes |
| `k8s` | as robfig `ParseStandard`, `CRON_TZ=` prefix | robfig/cron v3.0.1, its `Next` walk ported step by step including Go's `time.Date` normalisation | robfig's, exactly (skips gap runs, repeats fold runs, loses some at 30-minute changes: FINDINGS F4) |
| `quartz` | sec min hour dom mon dow [year], `L W # ?` | Quartz 2.5.2 `CronExpression` | skip gap runs, second pass of a fold (measured) |
| `github` | five fields, documented subset (no macros, dow 0-6) | docs.github.com, schedule event | gap runs at the gap's end (documented); fold once (undocumented) |
| `aws` | `cron(min hour dom mon dow year)` | EventBridge Scheduler documentation | skip gap runs, second pass of a fold (documented) |

Where a reference implementation contradicts its own documentation, cronspec
follows the implementation and says so: Quartz's lost `W` runs (FINDINGS
F5) are the one exception, where cronspec computes the documented days and
`lint` warns `quartz-w`. Expressions whose behaviour is not a schedule
(cronie's random `~`, `@reboot`, robfig's `@every`, Quartz's `0W`) are
refused with `Unsupported` or `Erratic`.

## Lint codes

| code | meaning |
|---|---|
| `rejected`, `unsupported`, `erratic` | a dialect refuses the line, cannot predict it, or accepts it and then misbehaves |
| `runs-differ` | dialects accept the line but run it at different times (witness attached) |
| `dst-differs`, `dst` | at a clock change in the zone the dialects' runs differ (witness attached), or a match falls in a gap/fold |
| `dom-or-dow` | day-of-month and day-of-week are ORed |
| `never` | the schedule never runs (e.g. `0 0 30 2 *`) |
| `short-months`, `uneven-step` | only days 29-31 listed, so some months have no run; `*/7` in minutes restarts at 0 each hour, so the gaps are uneven |
| `field-shift`, `sunday-is-1`, `k8s-tz-prefix`, `github-interval`, `github-undocumented` | portability traps between dialects |
| `quartz-w`, `quartz-ignored-text`, `quartz-step-zero` | Quartz 2.5.2 behaviour from FINDINGS F5, F6 |

Every `runs-differ` and `dst-differs` claim is checked: `tests/lint.rs`
replays 947 expressions from 1,244 start times through the real cronie and
robfig/cron and requires each witness to be exactly their first runs, and
every start where the two disagree to be flagged.

## Results

| check | result |
|---|---|
| conformance: `suite/{cronie,k8s,quartz}/{realistic,random,dst}.tsv`, recorded from cronie, robfig/cron and Quartz (DST cases in New York, Berlin, Sydney, Santiago, Lord Howe) | 11,052 cases, 0 mismatches; 12 Quartz cases are its `W` bug and are checked to be exactly that |
| next/prev against brute-force enumeration, 5 dialects | 10,000 expressions in `verify`, 100,000 (2.96 M runs) in `verify-full`, all equal |
| lint witnesses against the real cronie and robfig/cron | 183 claims confirmed, 177 oracle disagreements all flagged |
| library survey: croniter, cron-parser, croner, gronx, robfig/cron on the 3,824 cronie cases | 64-88% agreement; 4,972 of 5,001 mismatches attributed to a named cause ([FINDINGS.md](FINDINGS.md)) |
| defects and deviations found | 7 (croniter, cron-parser, robfig/cron, Quartz), 23 reproducing cases |
| speed (`cargo run --release --example throughput`, 1 core) | parse 3-4 M lines/s (Quartz 0.3 M); next run 4.3 M/s cronie, 7.4 M/s k8s, 1.8 M/s Quartz in UTC; 3.0 M/s cronie in New York |

## Gate

```
make verify.cronspec          # from the repository root; or `make verify` here
make -C crates/cronspec verify-full
```

`verify` (about 15 s warm on 4 vCPU) needs no network and no oracles: the
suites, the brute-force check and the lint evidence are replayed from the
committed records. `verify-full` (under a minute once the toolchains are
installed) builds the three oracles, re-runs them over every recorded case
and requires byte-identical records, runs the brute-force check at 10x size,
installs the surveyed libraries at their pinned versions, re-reproduces every
finding and re-runs the survey.

## Layout

- `src/` `parse.rs` (one parser per dialect), `schedule.rs` (field sets, day
  rules, `L W #`), `next.rs` (field-skipping search and DST policies),
  `robfig.rs` (robfig/cron's walk), `tz.rs` (TZif and POSIX rules),
  `civil.rs` (calendar arithmetic), `lint.rs`, `bin/cronspec.rs`
- `suite/` the conformance cases; `tests/` the gate; `tests/data/` lint evidence
- `../../research/cronspec/` the oracles (`oracles/`), case generator and
  recorders (`cases.py`, `record.py`, `lint_record.py`), the library survey
  (`survey/`) and the finding reproducers (`findings/`)
