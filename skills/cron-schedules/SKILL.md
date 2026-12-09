---
name: cron-schedules
description: Computes and reviews cron schedules exactly as the scheduler that runs them reads them (GitHub Actions on.schedule, Kubernetes CronJob, crontab/cronie, Quartz, Spring @Scheduled, AWS EventBridge Scheduler), proving next-run dates, dialect differences and daylight-saving behaviour by running cronspec instead of guessing. Use when writing, converting, reviewing or debugging a cron expression, crontab line, workflow schedule or CronJob manifest, or when the user asks "when does this run", "next run", "every weekday at 9", "why didn't my cron job run", "why did it run twice", or about time zones and DST with cron. Also for Korean requests about 크론, 크론잡, 스케줄 실행 시각, 매일/평일 9시 실행.
---

# Cron schedules

The same five fields do not mean the same thing to every scheduler. `0 8 */3 * 1` is
"Mondays that fall on day 1, 4, 7, ..." to crontab and "days 1, 4, 7, ... and every Monday"
to a Kubernetes CronJob. `30 2 * * *` runs at 03:00 on the spring-forward day under cron and
not at all under Kubernetes. Quartz counts Sunday as 1, Spring and crontab count Monday as 1.

**Never compute run times, weekdays or DST effects in your head, and never trust a
generic "cron explainer" for them.** Run the tool, then report what it printed.

## Tools, in order of preference

1. **MCP tool `cron_schedule`** of the proofkit server (`proofkit mcp`; the plugin registers it), if it is connected: arguments `expression`,
   `dialect` (`cronie` | `k8s` | `quartz` | `github` | `aws`), `timezone`, `from`, `count`.
   It returns the runs, the field-by-field reading and the cross-dialect warnings below.
2. **`proofkit cronspec`** (same engine, on the command line). If `proofkit` is not on `PATH`
   and `cargo` is, install it (one binary with every tool of this workspace, no dependencies):

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   `proofkit cronspec next|prev [-d DIALECT] [-z ZONE] [--from TIME] [-n N] EXPR`,
   `proofkit cronspec lint [-d D1,D2] [-z ZONE] [--from TIME] [--years N] EXPR... | --crontab FILE`,
   `proofkit cronspec explain [-d DIALECT] EXPR`. Without `--from` it starts from now.
3. **Neither is available**: say plainly that the run times are unverified, give the user the
   install command and the traps below that apply, and do not present hand-computed dates as
   fact. Libraries are not a substitute: croniter, cron-parser, croner, gronx and robfig/cron
   agree with real cron on only 64-88% of cronspec's recorded cronie cases
   ([FINDINGS](https://github.com/Perdume/proofworks/blob/main/crates/cronspec/FINDINGS.md)).

## Procedure

### 1. Find the schedule, its dialect and its time zone

```console
$ grep -rnE 'cron:|schedule:|timezone:|timeZone:|CRON_TZ=|@Scheduled|cron\(' . | sort
./.github/workflows/nightly.yml:3:  schedule:
./.github/workflows/nightly.yml:4:    - cron: '0 9 * * 1-5'
./crontab:2:CRON_TZ=America/New_York
./k8s/report-cronjob.yaml:6:  schedule: "30 2 * * *"
./k8s/report-cronjob.yaml:7:  timeZone: "America/New_York"
./src/Jobs.java:4:    @Scheduled(cron = "0 0 9 * * MON-FRI", zone = "Asia/Seoul")
```

Live crontabs are not in the repository: read them with `crontab -l`, `/etc/crontab` and
`/etc/cron.d/*`.

| Where the expression lives | `-d` | Time zone comes from |
|---|---|---|
| `.github/workflows/*.yml`, `on.schedule[].cron` | `github` | that entry's `timezone:` (IANA name); **UTC** when absent |
| `kind: CronJob`, `.spec.schedule` | `k8s` | `.spec.timeZone`; when absent, the kube-controller-manager's local zone |
| crontab, `/etc/cron.d/*` | `cronie` | a `CRON_TZ=` line in that crontab, else the system zone |
| Quartz `CronTrigger`, `CronScheduleBuilder`, Spring `CronTriggerFactoryBean` | `quartz` | the trigger's time zone, else the JVM default |
| Spring `@Scheduled(cron = ...)`, `CronExpression.parse` | none: see [dialects](reference/dialects.md#spring-scheduled-is-not-quartz) | `@Scheduled(zone = ...)`, else the scheduler's |
| AWS EventBridge Scheduler `cron(...)` | `aws` | `ScheduleExpressionTimezone`; UTC when absent |

If the context does not settle the dialect, do not ask: lint with every candidate (the
default for five fields is cronie, k8s and github) and show the user where they differ.
Six fields are Quartz (seconds first) or AWS (year last); seven are Quartz with a year.
Field tables, special characters and per-scheduler facts are in
[reference/dialects.md](reference/dialects.md).

### 2. Compute the runs

```console
$ proofkit cronspec next -d github -z Asia/Seoul --from 2026-01-01T00:00:00Z -n 3 '0 9 * * 1-5'
2026-01-02T00:00:00Z  2026-01-02T09:00:00+09:00
2026-01-05T00:00:00Z  2026-01-05T09:00:00+09:00
2026-01-06T00:00:00Z  2026-01-06T09:00:00+09:00
```

The first column is UTC, the second the wall clock in `-z`. Use the zone the scheduler
uses (step 1) for `-z`, and show the user the times in *their* zone as well. `prev` answers
"when should it last have run" when debugging a missed run:

```console
$ proofkit cronspec prev -d k8s -z America/New_York --from 2026-03-08T12:00:00Z -n 2 '30 2 * * *'
2026-03-07T07:30:00Z  2026-03-07T02:30:00-05:00
2026-03-06T07:30:00Z  2026-03-06T02:30:00-05:00
```

(No run on March 8: that is the spring-forward day, see below.)

### 3. Review with `lint`, also every expression you propose

`lint` parses the line as each dialect, compares their runs and walks the clock changes of
`-z`. Every claim that two schedulers differ comes with a witness: a start time and each
scheduler's next run from it. Exit status: 0 clean, 1 a warning or a dialect rejects it
(`--fail-on error` exits 1 only for a rejection), 2 a usage error.
Lint the expression you were given *and* the one you suggest instead.

### 4. Report

State the dialect and where its time zone comes from, the next 3-5 runs in the user's zone
(with UTC when the scheduler runs in UTC), every lint warning in plain words with its witness
date, and the fix. Quote the tool output when the user may want to check it.

## Traps, each shown by running it

### Day-of-month and day-of-week: OR, not AND

When both day fields are restricted, crontab and Kubernetes run on days that match
**either** field. "First Monday of the month" written as `0 8 1-7 * 1` runs on days 1-7
*and* on every Monday:

```console
$ proofkit cronspec next --from 2026-01-01T00:00:00Z -n 5 '0 8 1-7 * 1'
2026-01-01T08:00:00Z  2026-01-01T08:00:00+00:00
2026-01-02T08:00:00Z  2026-01-02T08:00:00+00:00
2026-01-03T08:00:00Z  2026-01-03T08:00:00+00:00
2026-01-04T08:00:00Z  2026-01-04T08:00:00+00:00
2026-01-05T08:00:00Z  2026-01-05T08:00:00+00:00
```

Fix: restrict one field and test the other in the command, e.g. crontab
`0 8 1-7 * * [ "$(date +\%u)" = 1 ] && /usr/local/bin/report` (`%` must be escaped in a
crontab line, it means newline there). In a CronJob or a workflow, do the same test in the
container command or a first step. Quartz `0 0 8 ? * 2#1` and AWS `cron(0 8 ? * MON#1 *)`
express "first Monday" directly.

Which field counts as "restricted" differs too: crontab treats any field starting with `*`
(such as `*/3`) as unrestricted and ANDs, robfig/cron (Kubernetes) does that only for
exactly `*`, `?` or `*/1`:

```console
$ proofkit cronspec lint --from 2026-01-01T00:00:00Z '0 8 */3 * 1'
0 8 */3 * 1
  warning[runs-differ] runs differently: [cronie, github] (day-of-month AND day-of-week) vs [k8s] (day-of-month OR day-of-week): cronie and GitHub treat a day field that starts with `*` (such as `*/2`) as unrestricted and AND the two day fields; robfig/cron does that only for exactly `*`, `?` or `*/1`, otherwise it ORs them
    after 2026-01-01T00:00:00+00:00 (UTC):
      cronie  next run 2026-01-19T08:00:00+00:00
      k8s     next run 2026-01-01T08:00:00+00:00
      github  next run 2026-01-19T08:00:00+00:00
  info[dom-or-dow] k8s: runs on the listed days of the month OR the listed weekdays (not only days that are both)
```

### Daylight saving time

A job in the skipped hour of a spring-forward day runs late under cron and GitHub, and not at
all under Kubernetes:

```console
$ proofkit cronspec lint -z America/New_York --from 2026-03-01T00:00:00Z --years 1 '30 2 * * *'
30 2 * * *
  warning[dst-differs] America/New_York 2026-03-08: wall-clock 02:00-03:00 is skipped; cronie: 1 match runs once when the gap ends (fixed-time job) -> 2026-03-08T03:00:00-04:00; k8s: 1 match skipped; github: 1 match runs when the gap ends -> 2026-03-08T03:00:00-04:00
    after 2026-03-07T20:00:00-05:00 (America/New_York):
      cronie  next run 2026-03-08T03:00:00-04:00
      k8s     next run 2026-03-09T02:30:00-04:00
      github  next run 2026-03-08T03:00:00-04:00
```

In the repeated hour of a fall-back day, Kubernetes runs a fixed-time job **twice**:

```console
$ proofkit cronspec lint -z America/New_York --from 2026-10-01T00:00:00Z --years 1 '30 1 * * *'
30 1 * * *
  warning[dst-differs] America/New_York 2026-11-01: wall-clock 01:00-02:00 is repeated; cronie: 1 match runs in the first pass only (fixed-time job) -> 2026-11-01T01:30:00-04:00; k8s: 1 match runs in both passes -> 2026-11-01T01:30:00-04:00, 2026-11-01T01:30:00-05:00; github: 1 match runs in the first pass only -> 2026-11-01T01:30:00-04:00
    after 2026-11-01T01:30:00-04:00 (America/New_York):
      cronie  next run 2026-11-02T01:30:00-05:00
      k8s     next run 2026-11-01T01:30:00-05:00
      github  next run 2026-11-02T01:30:00-05:00
```

Fix: in a zone with DST, keep jobs that must run exactly once a day out of the zone's
transition hours (lint lists them; in the US and Europe they fall between 01:00 and 04:00
local time), or schedule them in UTC. Jobs that run
every few minutes are handled differently again (cron skips them in the gap and runs them in
both passes); lint shows it.

### GitHub Actions: UTC unless `timezone:` is set, and never more than every 5 minutes

`0 9 * * 1-5` without `timezone:` runs at 09:00 **UTC** (18:00 in Seoul). Either convert to
UTC or set the zone on the entry
([GitHub docs](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#schedule)):

```yaml
on:
  schedule:
    - cron: '0 9 * * 1-5'
      timezone: 'Asia/Seoul'
```

```console
$ proofkit cronspec lint -d github --from 2026-01-01T00:00:00Z '*/2 * * * *'
*/2 * * * *
  warning[github-interval] github: runs more often than every 5 minutes; GitHub Actions runs schedules at most every 5 minutes
```

Also documented by GitHub, and worth telling the user when they debug "it didn't run": the
workflow must be on the **default branch** and runs its latest commit; runs are often delayed
under load, especially at the start of every hour (pick a minute such as `17`), and queued
runs can be dropped; in public repositories schedules are disabled after 60 days without
repository activity; `@daily`-style macros are not supported.

### Sunday is 0, and only sometimes 7

```console
$ proofkit cronspec lint --from 2026-01-01T00:00:00Z '0 9 * * 7'
0 9 * * 7
  warning[rejected] k8s rejects it: day-of-week field: `7`: weekdays are 0-6 or SUN-SAT (7 is not accepted)
  warning[rejected] github rejects it: day-of-week field: `7`: weekdays are 0-6 or SUN-SAT (7 is not accepted)
```

Write `0` or `SUN`. In Quartz and AWS, 1 is Sunday and 2 is Monday; prefer names (`MON-FRI`)
everywhere so the reader does not have to know.

### Kubernetes: the zone goes in `.spec.timeZone`, not in the schedule

```console
$ proofkit cronspec lint -d k8s 'CRON_TZ=Asia/Seoul 0 9 * * *'
CRON_TZ=Asia/Seoul 0 9 * * *
  warning[k8s-tz-prefix] k8s: Kubernetes rejects CRON_TZ=/TZ= in .spec.schedule; set .spec.timeZone instead
```

```yaml
spec:
  schedule: "0 9 * * *"
  timeZone: "Asia/Seoul"
```

Without `timeZone` the schedule follows the kube-controller-manager's zone, which the user
often cannot see. A CronJob can create a Job twice or not at all, so jobs must be idempotent
([Kubernetes docs](https://kubernetes.io/docs/concepts/workloads/controllers/cron-jobs/)).

### A whole crontab

`--crontab` lints each schedule line with its line number. cronspec does not read the
file's `CRON_TZ=` line: pass the same zone with `-z` (and `-z`, `-d` also turn on the
informational findings):

```console
$ proofkit cronspec lint -z America/New_York --from 2026-01-01T00:00:00Z --years 1 --crontab crontab
crontab:3: 30 2 * * *
  warning[dst-differs] America/New_York 2026-03-08: wall-clock 02:00-03:00 is skipped; cronie: 1 match runs once when the gap ends (fixed-time job) -> 2026-03-08T03:00:00-04:00; k8s: 1 match skipped; github: 1 match runs when the gap ends -> 2026-03-08T03:00:00-04:00
    after 2026-03-07T20:00:00-05:00 (America/New_York):
      cronie  next run 2026-03-08T03:00:00-04:00
      k8s     next run 2026-03-09T02:30:00-04:00
      github  next run 2026-03-08T03:00:00-04:00
crontab:4: 0 8 1-7 * 1
  info[dom-or-dow] cronie: runs on the listed days of the month OR the listed weekdays (not only days that are both)
  info[dom-or-dow] k8s: runs on the listed days of the month OR the listed weekdays (not only days that are both)
  info[dom-or-dow] github: runs on the listed days of the month OR the listed weekdays (not only days that are both)
  warning[github-undocumented] github: both day fields are restricted; GitHub does not document whether they combine with OR (crontab) or AND
crontab:5: 0 9 * * 7
  warning[rejected] k8s rejects it: day-of-week field: `7`: weekdays are 0-6 or SUN-SAT (7 is not accepted)
  warning[rejected] github rejects it: day-of-week field: `7`: weekdays are 0-6 or SUN-SAT (7 is not accepted)
```

The findings that only matter elsewhere (here: k8s and github rejecting `7`) tell you the line
is not portable; for a crontab that stays a crontab, the cronie lines are what count.

### Quartz, Spring and EventBridge

Six-field expressions are where copy-paste between systems goes wrong: Quartz puts seconds
first and counts Sunday as 1, AWS puts the year last and needs `?` in one day field, and
Spring `@Scheduled` looks like Quartz but numbers weekdays like crontab. Read
[reference/dialects.md](reference/dialects.md) before writing or converting one.
