# Cron dialects: fields, numbers, day rules, time zones

What each scheduler accepts and how it reads it. Everything in the console blocks is
executed by the repository's gate, so the outputs are what `cronspec` prints today. Facts
that only the schedulers' documentation can give link to it (checked 2026-12-09).

## Overview

| | cronie (crontab) | k8s (CronJob) | github (Actions) | quartz | aws (EventBridge Scheduler) | Spring `@Scheduled` |
|---|---|---|---|---|---|---|
| fields | min hour dom mon dow | same | same | **sec** min hour dom mon dow [year] | min hour dom mon dow **year**, in `cron(...)` | **sec** min hour dom mon dow |
| Sunday | 0 or 7 | 0 (7 rejected) | 0 (docs list 0-6) | **1** (1-7 = SUN-SAT) | **1** (1-7 = SUN-SAT) | 0 or 7 (crontab numbering) |
| macros | `@daily` etc. | `@daily` etc. | none | none | none | `@daily` etc. |
| `?` | no | same as `*` | no | required in dom or dow | required in dom or dow | same as `*` |
| `L` `W` `#` | no | no | no | yes | yes | yes |
| both day fields restricted | OR (a field starting with `*` counts as unrestricted) | OR (only exactly `*`, `?`, `*/1` count as unrestricted) | undocumented | not allowed | not allowed | not modelled by cronspec |
| skipped hour (spring) | fixed-time job runs once at the gap's end | skipped | runs at the gap's end (documented) | skipped | skipped (documented) | not modelled |
| repeated hour (fall) | fixed-time job once | **twice** | once (undocumented) | second pass | once, second pass (documented) | not modelled |
| zone | `CRON_TZ=` line, else system | `.spec.timeZone`, else controller-manager's | `timezone:` key, else UTC | trigger's zone, else JVM's | `ScheduleExpressionTimezone`, else UTC | `zone` attribute, else scheduler's |
| cronspec `-d` | `cronie` | `k8s` | `github` | `quartz` | `aws` | none |

cronspec's cronie, k8s and quartz dialects are checked case by case against the real
implementations (cronie source, robfig/cron v3.0.1 as used by the CronJob controller, Quartz
2.5.2); github and aws follow the vendors' documentation because their schedulers are not
public. Debian and Ubuntu ship Vixie cron with Debian patches rather than cronie: the field
syntax is the same family, but cronspec's results are verified against cronie only.

## Quartz

Seconds come first, one of the two day fields must be `?`, and weekday 1 is Sunday:

```console
$ proofkit cronspec explain -d quartz '0 0 12 ? * 2-6'
dialect   quartz (Quartz 2.5.2 org.quartz.CronExpression, checked against the library)
second    0
minute    0
hour      12
month     *
days      DowOnly
dom
dow       Mon,Tue,Wed,Thu,Fri
dst       skip/late (fixed-time job)
$ proofkit cronspec lint -d quartz --from 2026-01-01T00:00:00Z '0 0 9 * * 1'
0 0 9 * * 1
  error[rejected] quartz rejects it: exactly one of day-of-month and day-of-week must be '?'
```

Converting Quartz to crontab means dropping the seconds **and renumbering the weekdays**.
Copying `2-6` unchanged moves the job from Monday-Friday to Tuesday-Saturday (2026-01-01 is
a Thursday):

```console
$ proofkit cronspec next -d quartz --from 2026-01-01T00:00:00Z -n 3 '0 0 12 ? * 2-6'
2026-01-01T12:00:00Z  2026-01-01T12:00:00+00:00
2026-01-02T12:00:00Z  2026-01-02T12:00:00+00:00
2026-01-05T12:00:00Z  2026-01-05T12:00:00+00:00
$ proofkit cronspec next -d cronie --from 2026-01-01T00:00:00Z -n 3 '0 12 * * 2-6'
2026-01-01T12:00:00Z  2026-01-01T12:00:00+00:00
2026-01-02T12:00:00Z  2026-01-02T12:00:00+00:00
2026-01-03T12:00:00Z  2026-01-03T12:00:00+00:00
$ proofkit cronspec next -d cronie --from 2026-01-01T00:00:00Z -n 3 '0 12 * * MON-FRI'
2026-01-01T12:00:00Z  2026-01-01T12:00:00+00:00
2026-01-02T12:00:00Z  2026-01-02T12:00:00+00:00
2026-01-05T12:00:00Z  2026-01-05T12:00:00+00:00
```

After a conversion, compare `next` of the old and new expression over the same start, as
above. `L` (last day), `W` (nearest weekday) and `#` (nth weekday) have no crontab
equivalent: `0 0 8 ? * 2#1` is the first Monday of the month.

```console
$ proofkit cronspec next -d quartz --from 2026-01-01T00:00:00Z -n 2 '0 0 8 ? * 2#1'
2026-01-05T08:00:00Z  2026-01-05T08:00:00+00:00
2026-02-02T08:00:00Z  2026-02-02T08:00:00+00:00
```

Quartz 2.5.2 loses some `W` runs that its documentation promises (cronspec FINDINGS F5):
cronspec computes the documented days and `lint` warns `quartz-w`. Sources:
[Quartz CronTrigger tutorial](https://www.quartz-scheduler.org/documentation/quartz-2.5.x/tutorials/tutorial-lesson-06.html),
[cronspec FINDINGS](https://github.com/Perdume/proofworks/blob/main/crates/cronspec/FINDINGS.md).

## Spring `@Scheduled` is not Quartz

`@Scheduled(cron = "...")` and `CronExpression.parse` use Spring's own parser: six fields
(seconds first, no year), weekdays `0-7` where **0 and 7 are Sunday** and 1 is Monday, `?`
allowed as `*` in the day fields, Quartz-style `L`, `W` and `#`, and `@daily`-style macros.
Spring's documentation says so directly: "Quartz deviates from the day-of-week convention in
cron through 1-7 for SUN-SAT whereas Spring strictly follows cron"
([CronExpression javadoc](https://docs.spring.io/spring/docs/current/javadoc-api/org/springframework/scheduling/support/CronExpression.html)).
The same text `0 0 9 ? * 1` is **Sunday** in Quartz and **Monday** in Spring.

cronspec has no Spring dialect. Do this instead:

- Write weekday **names** (`MON-FRI`), which both read the same way, and say which parser
  you assumed.
- Put the zone in the annotation: `@Scheduled(cron = "0 0 9 * * MON-FRI", zone = "Asia/Seoul")`.
- To prove the runs, use Spring's own parser in a unit test rather than computing them:

  ```java
  var cron = org.springframework.scheduling.support.CronExpression.parse("0 0 9 * * MON-FRI");
  var t = java.time.ZonedDateTime.parse("2026-01-01T00:00:00+09:00[Asia/Seoul]");
  for (int i = 0; i < 3; i++) { t = cron.next(t); System.out.println(t); }
  ```

- A Spring application that schedules through Quartz (`CronTriggerFactoryBean`,
  `SchedulerFactoryBean`) uses **Quartz** syntax and numbering: use `-d quartz`.

## AWS EventBridge Scheduler

Six fields, minutes first and **year last**, `cron(...)` around them in the API, and exactly
one of the two day fields must be `?`:

```console
$ proofkit cronspec next -d aws --from 2026-01-01T00:00:00Z -n 2 'cron(0 9 ? * MON-FRI *)'
2026-01-01T09:00:00Z  2026-01-01T09:00:00+00:00
2026-01-02T09:00:00Z  2026-01-02T09:00:00+00:00
$ proofkit cronspec lint -d aws --from 2026-01-01T00:00:00Z 'cron(0 9 * * 2 *)'
cron(0 9 * * 2 *)
  error[rejected] aws rejects it: exactly one of day-of-month and day-of-week must be '?'
```

A six-field line is ambiguous between Quartz and AWS; lint says how each reads it:

```console
$ proofkit cronspec lint -d quartz,aws --from 2026-01-01T00:00:00Z '0 9 ? * MON-FRI *'
0 9 ? * MON-FRI *
  warning[rejected] quartz rejects it: hour field: '?' only in day-of-month or day-of-week
  warning[field-shift] 6 fields: Quartz reads `seconds minutes hours day month weekday`, AWS reads `minutes hours day month weekday year`
```

Daylight saving, as documented: a run in the skipped hour is skipped, and a run in the
repeated hour runs once, in the second pass. In Los Angeles in 2026:

```console
$ proofkit cronspec next -d aws -z America/Los_Angeles --from 2026-03-07T00:00:00Z -n 2 'cron(30 2 * * ? *)'
2026-03-07T10:30:00Z  2026-03-07T02:30:00-08:00
2026-03-09T09:30:00Z  2026-03-09T02:30:00-07:00
$ proofkit cronspec next -d aws -z America/Los_Angeles --from 2026-11-01T00:00:00Z -n 2 'cron(30 1 * * ? *)'
2026-11-01T09:30:00Z  2026-11-01T01:30:00-08:00
2026-11-02T09:30:00Z  2026-11-02T01:30:00-08:00
```

The time zone is the schedule's `ScheduleExpressionTimezone` (CLI
`--schedule-expression-timezone`), UTC by default. Weekday numbers are 1-7 for SUN-SAT in
cronspec, as in Quartz; AWS's page lists "1-7 or SUN-SAT" without naming day 1, so write
names. The older EventBridge scheduled *rules* document no time zone option (their examples
are all UTC) and AWS recommends Scheduler instead; expressions faster than once a minute are
not supported. Sources:
[Scheduler schedule types](https://docs.aws.amazon.com/scheduler/latest/UserGuide/schedule-types.html),
[scheduled rules](https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-scheduled-rule-pattern.html).

## GitHub Actions

From the [schedule event documentation](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#schedule):
five POSIX fields with `*`, `,`, `-`, `/`; weekdays listed as 0-6 or SUN-SAT; no `@daily`
macros; shortest interval 5 minutes; the workflow file must be on the default branch and the
run uses its latest commit; runs can be delayed under high load, especially at the start of
every hour, and queued jobs can be dropped; public repositories' schedules are disabled after
60 days without activity. An entry may set `timezone:` to an IANA name (UTC otherwise); in a
DST zone, runs in a skipped hour "advance to the next valid time" (2:30 becomes 3:00). The
repeated hour is not documented: cronspec assumes one run. Whether both restricted day
fields combine with OR or AND is not documented either (`lint` warns `github-undocumented`).

## Kubernetes CronJob

From the [CronJob documentation](https://kubernetes.io/docs/concepts/workloads/controllers/cron-jobs/):
`.spec.timeZone` takes an IANA name (stable since v1.27); without it the
kube-controller-manager's local zone applies, and `CRON_TZ=`/`TZ=` inside `.spec.schedule`
fails validation. `?` means `*`; `@yearly`, `@monthly`, `@weekly`, `@daily`, `@hourly` are
accepted. `.spec.startingDeadlineSeconds` skips a run that cannot start within that many
seconds; after more than 100 missed schedules only the most recent one is started; a Job may
be created twice or not at all, so Jobs must be idempotent. The DST behaviour (skip the gap,
run fixed-time jobs in both passes of the repeated hour) is robfig/cron's, measured by
cronspec rather than documented by Kubernetes.

## cronie (crontab)

From [crontab(5)](https://man7.org/linux/man-pages/man5/crontab.5.html) and
[cron(8)](https://man7.org/linux/man-pages/man8/cron.8.html): weekdays 0-7 (0 or 7 is
Sunday) or names; when both day fields are restricted the job runs when either matches; a
`CRON_TZ=` line sets the zone for that crontab; an unescaped `%` in the command becomes a
newline. Clock changes under three hours get special handling for jobs that run at a specific
time or less often than hourly: jobs in a skipped interval run immediately afterwards, and a
repeated interval does not run them twice; more frequent jobs are scheduled normally.
