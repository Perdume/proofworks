# devfacts

STAND-IN README for the schedule/version/license tools until the devfacts
skeleton (B2) lands; the section below moves after B2's sections on rebase.

## Schedule, version and license tools (engines: cronspec, semverreq, spdx, k8squantity)

| tool | answers |
|---|---|
| `cron_schedule` | when a cron line really runs in cronie, Kubernetes, Quartz, GitHub Actions or AWS, in which time zone, across DST, and where the five schedulers disagree |
| `semver_check` | which versions an npm range accepts, what the range desugars to, and which version npm would install |
| `license_check` | whether a package.json `license` is a valid SPDX expression for npm, and whether it satisfies an approved list exactly as npm spdx-satisfies decides |
| `k8s_quantity` | whether the Kubernetes API server accepts a quantity, what it is stored as, its exact value, and how quantities order |

**What AI gets wrong.** These four formats look obvious and are not. A cron
line with both day fields set runs on either day, not on days that match both;
the same line runs, skips or doubles at a DST change depending on the
scheduler. `^0.2.3` stops before 0.3.0 and never picks a prerelease unless the
range names one on the same version. `Apache 2.0` and `mit` are not SPDX ids.
`0.5` CPU is stored as `500m`, and `1G` is smaller than `1Gi`.

```console
$ devfacts call --summary cron_schedule '{"expression":"0 0 1 * MON","dialect":"cronie","from":"2026-12-09T00:00:00Z","count":4}'
`0 0 1 * MON` as cronie in UTC: next runs 2026-12-14T00:00:00+00:00, 2026-12-21T00:00:00+00:00, 2026-12-28T00:00:00+00:00 and more. Day rule: a day runs when EITHER its day of the month OR its weekday matches, not only days that match both. Warnings: github-undocumented (github: both day fields are restricted; GitHub does not document whether they combine with OR (crontab) or AND).
$ devfacts call --summary semver_check '{"range":"^0.2.3","versions":["0.2.9","0.3.0","0.2.4-beta.1"]}'
`^0.2.3` means `>=0.2.3 <0.3.0-0` in npm. 1 of 3 versions satisfies it; max satisfying: 0.2.9. 0.2.4-beta.1 excluded only by npm's prerelease rule.
$ devfacts call --summary license_check '{"expression":"Apache 2.0 OR mit"}'
`Apache 2.0 OR mit` is not a valid SPDX expression for npm: `Apache 2.0`: not a license id: SPDX ids contain no spaces (did you mean Apache-2.0?); `mit`: unknown license id (ids are case-sensitive) (did you mean MIT?).
$ devfacts call --summary k8s_quantity '{"quantities":["500m","0.5","1Gi","1G","1e3","0.1m"],"compare":true}'
500m = 0.5; 0.5 is stored as 500m (= 0.5); 1Gi = 1073741824; 1G = 1000000000; 1e3 = 1000; 0.1m is stored as 100u (= 0.0001). Order: 0.1m < 500m = 0.5 < 1e3 < 1G < 1Gi.
```

A DST change is where schedulers part ways. On 2027-03-14 in New York the
clock jumps from 02:00 to 03:00: cronie and GitHub run a 02:30 job at 03:00,
Kubernetes skips it.

```console
$ devfacts call --summary cron_schedule '{"expression":"30 2 * * *","dialect":"k8s","timezone":"America/New_York","from":"2027-03-13T00:00:00Z","count":3}'
`30 2 * * *` as k8s in America/New_York: next runs 2027-03-13T02:30:00-05:00, 2027-03-15T02:30:00-04:00, 2027-03-16T02:30:00-04:00. Warnings: dst-differs (America/New_York 2027-03-14: wall-clock 02:00-03:00 is skipped; cronie: 1 match runs once when the gap ends (fixed-time job) -> 2027-03-14T03:00:00-04:00; k8s: 1 match skipped; github: 1 match runs when the gap ends -> 2027-03-14T03:00:00-04:00); dst-differs (America/New_York 2028-03-12: wall-clock 02:00-03:00 is skipped; cronie: 1 match runs once when the gap ends (fixed-time job) -> 2028-03-12T03:00:00-04:00; k8s: 1 match skipped; github: 1 match runs when the gap ends -> 2028-03-12T03:00:00-04:00).
```

Every answer comes from an engine in this workspace that is checked against
the real program on each build, and `make verify.devfacts` replays those
recordings through the tools:

| tool | checked against |
|---|---|
| `cron_schedule` | 11,052 runs recorded from cronie (3,824), robfig/cron v3.0.1 as used by Kubernetes CronJob (3,824) and Quartz 2.5.2 (3,404), including DST changes in five zones; GitHub Actions and AWS EventBridge readings follow their documentation |
| `semver_check` | node-semver 7.8.6: 9,274 satisfies cases, 3,088 desugared ranges, 2,983 maxSatisfying pools |
| `license_check` | npm spdx-expression-parse 5.0.0 on 11,471 expressions and spdx-satisfies 6.0.1 on 8,047 policy cases |
| `k8s_quantity` | k8s.io/apimachinery v0.37.3 `resource.Quantity` on 40,713 strings (accepted or not, String(), Value(), MilliValue()) and `Cmp` on 7,183 pairs |

Two live checks go beyond the recordings (`make verify-full.devfacts`):
`research/devfacts/schedule/live.js` drives `devfacts mcp` over stdio with
random ranges, expressions and policies and compares every answer with the
real npm packages, and `research/devfacts/schedule/live-k8s.sh` labels fresh
quantities and pairs with the pinned apimachinery oracle (Go) and replays them
through `k8s_quantity`.

Known deliberate differences: Quartz's `W` next to a month end (cronspec
FINDINGS F5) is reported with a `quartz-w` warning instead of copied, and
cronie's `~` random field is not expanded.
