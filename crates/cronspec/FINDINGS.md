# Cron implementations that miss runs, crash, or read the same text differently

These came out of building cronspec's conformance suites. The expected runs
in `suite/` were recorded from the real cronie, robfig/cron and Quartz code
(`research/cronspec/oracles/`). Replaying the same 3,824 cronie cases through
four popular libraries and comparing them case by case turned up the
behaviour below. Every case was reduced by hand to a minimal reproducer.

**Disclosure status: none of these has been reported upstream.** This
repository is private. Whether and how to report them is the repository
owner's decision.

## How to check

```sh
make -C crates/cronspec verify-full                # includes the reproducer below
python3 research/cronspec/findings/findings.py     # 23 cases: library output and reference output
python3 research/cronspec/survey/survey.py         # the full survey (needs the libraries installed)
python3 research/cronspec/survey/classify.py       # attribute every survey mismatch to a cause
```

`findings.py` runs each case through the pinned library and checks the output
recorded in this file, then computes the reference answer with cronspec and
checks that too. `research/cronspec/README.md` says where each library comes
from.

| library | ecosystem | version | note |
|---|---|---|---|
| cronie | C, the cron daemon of Fedora/RHEL/Arch | master 57c2913 | the reference for 5-field crontab lines |
| robfig/cron | Go | v3.0.1 | latest tag (2020-01-04); its `ParseStandard` + `Next` run the Kubernetes CronJob controller |
| Quartz | Java | 2.5.2 | latest release |
| croniter | Python | 7.0.0 | latest on PyPI |
| cron-parser | JavaScript | 5.10.7 | latest on npm (2026-11-25) |
| croner | JavaScript | 11.1.0 | latest on npm; no finding |
| gronx | Go | 1.20.15 | latest (2026-12-04); no finding |

## Summary

| id | library | what happens | effect | cronspec |
|---|---|---|---|---|
| F1 | croniter 5.0 to 7.0.0 | a range whose bounds are equal (`3-3`, `6-6`, `JAN-JAN`) means the whole field, in every field | `0 0 3-3 * *` runs every day, `27 6-6 * * *` every hour | cronie dialect reads `N-N` as N, like cron |
| F2 | cron-parser 5.10.7 | at a 30-minute DST change (Lord Howe Island) `next()` throws `loop limit exceeded`, or skips 02:30, which exists | a scheduler loop dies on the change day, or a run is lost | correct runs; suite covers Lord Howe |
| F3 | robfig/cron v3.0.1 | `CRON_TZ=UTC` or `TZ=Asia/Seoul` with nothing after it panics inside `Parse` | a Go service that parses user schedules crashes unless it recovers | k8s dialect returns an `erratic` error |
| F4 | robfig/cron v3.0.1 | at a 30-minute DST change runs are lost: `0 2 * * *` does not run on 2026-04-05, `0 0 * * *` not on 2026-04-06 | a Kubernetes CronJob with `timeZone: Australia/Lord_Howe` skips a day | k8s dialect reproduces it exactly; `lint` reports `dst-differs` |
| F5 | Quartz 2.5.2 | `W` (nearest weekday) loses runs when the weekday is after the nominal day, and with `LW` | `0 0 9,17 15W * ?` skips 17:00 on 2026-02-16 | quartz dialect computes the documented days; `lint` reports `quartz-w` |
| F6 | Quartz 2.5.2 | malformed fields are accepted and read as something else: `5X` is 5, `1-5/0` is 1, `*/0` is every value, `9#2` and `0W` never run | typos turn into a different schedule or none | parsed like Quartz with `quartz-ignored-text` / `quartz-step-zero` warnings; `9#2`, `0W` refused as `erratic` |
| F7 | cron-parser 5.x | lists whose values overlap are rejected: `*/15,30` and `1-5,MON` since 5.0.0, `0,7` since 5.10.1 | valid crontab lines throw; `0 9 * * 0,7` worked until 5.10.0 | n/a (cronie accepts them) |

F1 is documented by croniter (README, "Note about Ranges") and is a
deliberate choice; it is listed because it silently changes what a crontab
line means and is the largest single cause of disagreement in the survey.
F7 may also be deliberate. The rest are defects.

## F1. croniter: an equal range means the whole field

```python
from datetime import datetime, timezone
from croniter import croniter
it = croniter("0 0 3-3 * *", datetime(2026, 1, 1, tzinfo=timezone.utc))
[it.get_next(datetime) for _ in range(3)]
# croniter 7.0.0: 2026-01-02, 2026-01-03, 2026-01-04   (every day)
# cronie:         2026-01-03, 2026-02-03, 2026-03-03
```

| case | expression | croniter 7.0.0 | cronie |
|---|---|---|---|
| F1a | `0 0 3-3 * *` | every day | the 3rd of each month |
| F1b | `27 6-6 * * *` | every hour at :27 | 06:27 daily |
| F1c | `0 9 * * 5-5` | every day | Fridays |
| F1d | `0 0 1 JAN-JAN *` | the 1st of every month | January 1 |

croniter 4.0.0 read `N-N` as N; 5.0.1, 6.0.0, 6.2.4 and 7.0.0 read it as the
whole field (checked by installing each version). The 7.0.0 README documents
it: "A range whose two bounds are equal is a further deviation: it means the
**whole cycle**, not the single value it names." It follows from croniter's
wrap-around ranges (`Sat-Sun`, `Apr-Jan`), where `Sat-Sat` going all the way
round is one reading. cronie, POSIX, robfig/cron, cron-parser, croner and
gronx all read `5-5` as 5.

Tools that generate crontab lines from a "from hour X to hour Y" form produce
`N-N` when X = Y, and a job copied from a crontab into a Python scheduler
built on croniter then runs 24 or 31 times as often. In the survey, 431 of
1,390 croniter mismatches come from this rule (405 alone, 26 together with
the day rule or a DST policy).

## F2. cron-parser: 30-minute DST changes

Lord Howe Island moves its clocks by 30 minutes: on 2026-04-05 at 02:00
(+11:00) back to 01:30 (+10:30), and on 2026-10-04 at 02:00 (+10:30) forward
to 02:30 (+11:00).

```js
const { CronExpressionParser } = require('cron-parser');
const it = CronExpressionParser.parse('0 2 * * *', {
  currentDate: new Date('2026-04-04T11:00:00Z'), tz: 'Australia/Lord_Howe' });
it.next();   // Error: Invalid expression, loop limit exceeded
```

| case | expression, start | cron-parser 5.10.7 | cronie |
|---|---|---|---|
| F2a | `0 2 * * *`, 2026-04-04T11:00Z | throws `Invalid expression, loop limit exceeded` on the first `next()` | 04-05 02:00 (+10:30), then daily |
| F2b | `0 * * * *`, 2026-04-04T11:00Z | 23:00, 00:00, 01:00, then throws | hourly through the change (02:00 is 15:30Z) |
| F2c | `30 * * * *`, 2026-10-03T13:30Z | 00:30, 01:30, then 03:30: 02:30 is skipped | 00:30, 01:30, 02:30 |

In F2a and F2b the iterator dies: a scheduler that calls `next()` to plan the
following run stops scheduling that job. In F2c, 02:30 (+11:00) is the first
minute after the jump and exists; every other implementation runs at it.
croniter, croner and gronx get all three cases right. The same error text
appears in older cron-parser issues about time zones; we did not find one
about 30-minute changes.

## F3. robfig/cron: a time-zone prefix without a space panics

```go
cron.ParseStandard("CRON_TZ=UTC")
// panic: runtime error: slice bounds out of range [:-1]
```

`parser.go` (v3.0.1, lines 95-102) looks for the first space to end the zone
name and slices `spec[eq+1 : i]` with `i = -1` when there is none. Any of
`CRON_TZ=UTC`, `TZ=Asia/Seoul`, `CRON_TZ=` panics instead of returning an
error, through `Parse`, `ParseStandard` and `Cron.AddFunc`. A service that
accepts schedules from users has to wrap parsing in `recover()`.

## F4. robfig/cron: runs lost at 30-minute DST changes

robfig/cron steps through days and hours with Go's `time.Date`, and its
normalisation at a 30-minute fold moves the walk past valid runs:

| case | expression, start | robfig/cron v3.0.1 | cronie |
|---|---|---|---|
| F4a | `0 2 * * *`, 2026-04-04T11:00Z | 04-06 02:00, 04-07 02:00 | 04-05 02:00, 04-06 02:00 |
| F4b | `0 0 * * *`, 2026-04-04T12:00Z | 04-05 00:00, then 04-07 00:00 | 04-05, 04-06, 04-07 00:00 |
| F4c | `* 2 * * *`, 2026-04-04T14:00Z | starts at 02:30 (+10:30) | starts at 02:00 (+10:30) |

(dates and times local to Australia/Lord_Howe.) The Kubernetes CronJob
controller computes schedules with this code, so a CronJob with
`timeZone: Australia/Lord_Howe` and `schedule: "0 2 * * *"` does not run on
2026-04-05. With 60-minute changes robfig/cron behaves consistently (skip a
fixed-time run in a gap, run it twice in a fold), which cronspec models as
its own policy.

cronspec's k8s dialect is a port of robfig's walk and gives the same answers,
including these. `cronspec lint -z Australia/Lord_Howe -d cronie,k8s
'0 2 * * *'` prints the lost run as a `dst-differs` warning with the instant
each dialect picks.

## F5. Quartz: `W` loses runs

`15W` means the weekday nearest the 15th; Quartz's documentation says it
does not cross into another month.

| case | expression, start (UTC) | Quartz 2.5.2 | documented meaning |
|---|---|---|---|
| F5a | `0 0 9,17 15W * ?`, 2026-02-01 | 02-16 09:00, 03-16 09:00, 04-15 09:00 | 02-16 09:00, **02-16 17:00**, 03-16 09:00 |
| F5b | `0 0 9 1W * ?`, 2026-08-02 | 09-01 09:00 | **08-03 09:00** (Aug 1 is a Saturday, the nearest weekday in August is Monday the 3rd) |
| F5c | `0 0 9,17 LW * ?`, 2026-01-01T10:00 | 01-30 17:00 | **01-30 09:00**, 01-30 17:00 |

When `W` moves the day forward (the 15th is a Sunday, so the 16th),
`getTimeAfter` from that day finds the moved day already "used" and jumps a
month. With `LW` the first time of day on the target day is skipped when the
search starts earlier in the month. The 12 known deviations in
`suite/quartz/random.tsv` are all this bug; the suite test checks that each is
one (`quartz_w_defect` in `tests/suite.rs`).

## F6. Quartz: malformed fields accepted

| case | expression | Quartz 2.5.2 reads it as | other parsers |
|---|---|---|---|
| F6a | `0 5X * * * ?` | minute 5; `X` is ignored | error |
| F6b | `0 1-5/0 * * * ?` | minute 1 only | error (step 0) |
| F6c | `0 */0 * * * ?` | every minute | error (step 0) |
| F6d | `0 0 0 ? * 9#2` | accepted, never runs | error |
| F6e | `0 0 0 0W * ?` | accepted, never runs | error |

Also `0#2` acts as the second Saturday and `*/-2` as every minute. A typo
therefore changes the schedule or silences it without an error. cronspec
parses F6a-F6c as Quartz does, so its next-run answers match Quartz, and
`lint` warns (`quartz-ignored-text`, `quartz-step-zero`); it refuses F6d,
F6e, `0#2` and negative steps with an `erratic` error.

## F7. cron-parser: overlapping list values rejected

```js
CronExpressionParser.parse('0 9 * * 0,7');
// Error: CronDayOfWeek Validation error, duplicate values found: 0
```

| case | expression | cron-parser 5.10.7 | cronie |
|---|---|---|---|
| F7a | `0 9 * * 0,7` | throws (`duplicate values found: 0`) | Sundays 09:00 |
| F7b | `*/15,30 * * * *` | throws (`duplicate values found: 30`) | every 15 minutes |
| F7c | `0 9 * * 1-5,MON` | throws (`duplicate values found: 1`) | weekdays 09:00 |

`CronField.validate` has rejected repeated values since 5.0.0 (4.9.0
accepted `*/15,30` and `1-5,MON`). Up to 5.10.0 the test was
`if (duplicate)`, so a repeated **0** slipped through; 5.10.1 (2026-09-12)
changed it to `if (duplicate !== undefined)`, and from then on `0,7` (Sunday
written both ways, 7 being folded into 0) and any other list that repeats 0
throw as well. In the survey this check rejects 765 of the 3,824 cronie
cases.

## Survey: five libraries against cronie

`survey.py` replays the three cronie suites (1,600 realistic lines, 2,000
random lines, 224 DST cases in five zones) through each library, in the
zone of the case. Columns: cases where the library agrees with cronie,
rejects a line cronie accepts, accepts a line cronie rejects, gives
different runs, or stops (throws) early.

| library | agrees | rejects | accepts | different runs | stops |
|---|---|---|---|---|---|
| croner 11.1.0 | 3,374 (88%) | 158 | 0 | 292 | 0 |
| gronx 1.20.15 | 3,085 (81%) | 102 | 506 | 131 | 0 |
| robfig/cron v3.0.1 | 2,620 (69%) | 483 | 348 | 373 | 0 |
| cron-parser 5.10.7 | 2,606 (68%) | 870 | 139 | 201 | 8 |
| croniter 7.0.0 | 2,434 (64%) | 0 | 602 | 788 | 0 |

On the 1,600 realistic lines alone: gronx 1,592, croner 1,534, cron-parser
1,523, robfig/cron 1,455, croniter 1,440.

`classify.py` attributes every mismatch to a cause by finding a named
hypothesis that reproduces the library's output exactly (field sets from
cronspec's cronie parser, alternative day rules, `N-N` as the whole field,
each of cronspec's DST policies). All but 29 of 5,001 mismatches are
attributed; the 29 are croniter and cron-parser cases with exotic lists and
the F2 throws. The full table is `research/cronspec/survey/results/causes.txt`.
The causes that are not defects:

- **The day rule.** cronie ANDs day-of-month and day-of-week when either
  field *starts with* `*`, so `0 8 */3 * 1` runs on Mondays that fall on day
  1, 4, 7, ...; every library ORs them unless a field is exactly `*` (robfig:
  contains a bare `*` element), so they run on days 1, 4, 7, ... *and* every
  Monday. 66 of the 1,600 realistic lines differ for this reason alone in
  croner, cron-parser and robfig/cron. `cronspec lint` reports it as
  `dom-or-dow` with a date where the readings part.
- **`N/step`** (`5/15`): cronie rejects it; the libraries read it as
  `N-max/step`. **Day-of-week 7** and wrapping ranges such as `5-0`: cronie
  accepts them, robfig/cron, croner and gronx reject some.
- **DST.** No library has cronie's policy (a fixed-time job in a skipped hour
  runs once when the gap ends; one in a repeated hour runs once; a wildcard
  job runs through both). Of the 224 DST cases, croner agrees with cronie in
  201, croniter 170, cron-parser 166, gronx 131 and robfig/cron 126. The
  matching cronspec policy differs by library and sometimes by case: croniter
  runs fixed-time jobs twice in a fold; cron-parser shifts gap runs forward;
  gronx skips them, and in a fold runs some jobs once and others twice. cronspec makes the
  policy explicit (`--dst`, `DstPolicy`).
