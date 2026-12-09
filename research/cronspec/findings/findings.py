#!/usr/bin/env python3
"""Re-run every reproducer in crates/cronspec/FINDINGS.md.

    findings.py           run each case through the pinned library and through
                          cronspec, and require both outputs recorded below

For every case two things are checked:
  got  what the library prints today (its defect or deviation, recorded here)
  ref  what the reference prints, computed by cronspec with --dialect REF_DIALECT;
       for cronie the suite already ties cronspec to the real cronie source
Libraries come from the same places as the survey (../survey/survey.py):
croniter 7.0.0 ($PYLIB), cron-parser 5.10.7 ($NODE_MODULES), robfig/cron
v3.0.1 and Quartz 2.5.2 oracles ($ORACLE_BIN, built by ../oracles/*/build.sh).
"""
import datetime as dt
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
SURVEY = os.path.join(HERE, "..", "survey")
BIN = os.environ.get("ORACLE_BIN", "/tmp/r2/bin")
CRONSPEC = os.environ.get("CRONSPEC", os.path.join(ROOT, "target", "release", "cronspec"))
ENV = {"PYTHONPATH": os.environ.get("PYLIB", "/tmp/r2/py/lib"), "NODE_PATH": os.environ.get("NODE_MODULES", "/tmp/r2/node/node_modules")}
LIBS = {
    "croniter": [sys.executable, os.path.join(SURVEY, "croniter_adapter.py")],
    "cron-parser": ["node", os.path.join(SURVEY, "node_adapter.js"), "cron-parser"],
    "robfig": [os.path.join(BIN, "robfig_oracle")],
    "quartz": [os.path.join(BIN, "quartz_oracle")],
}
LH = "Australia/Lord_Howe"

# id, library, zone, expression, start, n, library output (recorded), reference dialect, reference output
CASES = [
    # F1 croniter: an equal range is the whole field
    ("F1a", "croniter", "UTC", "0 0 3-3 * *", "2026-01-01T00:00:00Z", 3,
     "2026-01-02T00:00:00Z 2026-01-03T00:00:00Z 2026-01-04T00:00:00Z",
     "cronie", "2026-01-03T00:00:00Z 2026-02-03T00:00:00Z 2026-03-03T00:00:00Z"),
    ("F1b", "croniter", "UTC", "27 6-6 * * *", "2026-01-01T00:00:00Z", 3,
     "2026-01-01T00:27:00Z 2026-01-01T01:27:00Z 2026-01-01T02:27:00Z",
     "cronie", "2026-01-01T06:27:00Z 2026-01-02T06:27:00Z 2026-01-03T06:27:00Z"),
    ("F1c", "croniter", "UTC", "0 9 * * 5-5", "2026-01-01T00:00:00Z", 3,
     "2026-01-01T09:00:00Z 2026-01-02T09:00:00Z 2026-01-03T09:00:00Z",
     "cronie", "2026-01-02T09:00:00Z 2026-01-09T09:00:00Z 2026-01-16T09:00:00Z"),
    ("F1d", "croniter", "UTC", "0 0 1 JAN-JAN *", "2026-01-01T00:00:00Z", 3,
     "2026-02-01T00:00:00Z 2026-03-01T00:00:00Z 2026-04-01T00:00:00Z",
     "cronie", "2027-01-01T00:00:00Z 2028-01-01T00:00:00Z 2029-01-01T00:00:00Z"),
    # F2 cron-parser: 30-minute DST transitions (Lord Howe Island)
    ("F2a", "cron-parser", LH, "0 2 * * *", "2026-04-04T11:00:00Z", 3,
     "!throw:Invalid_expression,_loop_limit_exceeded",
     "cronie", "2026-04-04T15:30:00Z 2026-04-05T15:30:00Z 2026-04-06T15:30:00Z"),
    ("F2b", "cron-parser", LH, "0 * * * *", "2026-04-04T11:00:00Z", 6,
     "2026-04-04T12:00:00Z 2026-04-04T13:00:00Z 2026-04-04T14:00:00Z !throw:Invalid_expression,_loop_limit_exceeded",
     "cronie", "2026-04-04T12:00:00Z 2026-04-04T13:00:00Z 2026-04-04T14:00:00Z 2026-04-04T15:30:00Z 2026-04-04T16:30:00Z 2026-04-04T17:30:00Z"),
    ("F2c", "cron-parser", LH, "30 * * * *", "2026-10-03T13:30:00Z", 3,
     "2026-10-03T14:00:00Z 2026-10-03T15:00:00Z 2026-10-03T16:30:00Z",
     "cronie", "2026-10-03T14:00:00Z 2026-10-03T15:00:00Z 2026-10-03T15:30:00Z"),
    # F7 cron-parser: valid lists rejected as "duplicate values"
    ("F7a", "cron-parser", "UTC", "0 9 * * 0,7", "2026-01-01T00:00:00Z", 2,
     "!error CronDayOfWeek Validation error, duplicate values found: 0",
     "cronie", "2026-01-04T09:00:00Z 2026-01-11T09:00:00Z"),
    ("F7b", "cron-parser", "UTC", "*/15,30 * * * *", "2026-01-01T00:00:00Z", 2,
     "!error CronMinute Validation error, duplicate values found: 30",
     "cronie", "2026-01-01T00:15:00Z 2026-01-01T00:30:00Z"),
    ("F7c", "cron-parser", "UTC", "0 9 * * 1-5,MON", "2026-01-01T00:00:00Z", 2,
     "!error CronDayOfWeek Validation error, duplicate values found: 1",
     "cronie", "2026-01-01T09:00:00Z 2026-01-02T09:00:00Z"),
    # F3 robfig/cron: TZ prefix without a space panics
    ("F3a", "robfig", "UTC", "CRON_TZ=UTC", "2026-01-01T00:00:00Z", 1, "!panic", "k8s", "!error"),
    ("F3b", "robfig", "UTC", "TZ=Asia/Seoul", "2026-01-01T00:00:00Z", 1, "!panic", "k8s", "!error"),
    # F4 robfig/cron: runs lost at 30-minute DST transitions
    ("F4a", "robfig", LH, "0 2 * * *", "2026-04-04T11:00:00Z", 2,
     "2026-04-05T15:30:00Z 2026-04-06T15:30:00Z",
     "cronie", "2026-04-04T15:30:00Z 2026-04-05T15:30:00Z"),
    ("F4b", "robfig", LH, "0 0 * * *", "2026-04-04T12:00:00Z", 3,
     "2026-04-04T13:00:00Z 2026-04-06T13:30:00Z 2026-04-07T13:30:00Z",
     "cronie", "2026-04-04T13:00:00Z 2026-04-05T13:30:00Z 2026-04-06T13:30:00Z"),
    ("F4c", "robfig", LH, "* 2 * * *", "2026-04-04T14:00:00Z", 2,
     "2026-04-04T16:00:00Z 2026-04-04T16:01:00Z",
     "cronie", "2026-04-04T15:30:00Z 2026-04-04T15:31:00Z"),
    # F5 Quartz: W (nearest weekday) loses runs
    ("F5a", "quartz", "UTC", "0 0 9,17 15W * ?", "2026-02-01T00:00:00Z", 3,
     "2026-02-16T09:00:00Z 2026-03-16T09:00:00Z 2026-04-15T09:00:00Z",
     "quartz", "2026-02-16T09:00:00Z 2026-02-16T17:00:00Z 2026-03-16T09:00:00Z"),
    ("F5b", "quartz", "UTC", "0 0 9 1W * ?", "2026-08-02T00:00:00Z", 2,
     "2026-09-01T09:00:00Z 2026-10-01T09:00:00Z",
     "quartz", "2026-08-03T09:00:00Z 2026-09-01T09:00:00Z"),
    ("F5c", "quartz", "UTC", "0 0 9,17 LW * ?", "2026-01-01T10:00:00Z", 3,
     "2026-01-30T17:00:00Z 2026-02-27T09:00:00Z 2026-02-27T17:00:00Z",
     "quartz", "2026-01-30T09:00:00Z 2026-01-30T17:00:00Z 2026-02-27T09:00:00Z"),
    # F6 Quartz: malformed fields accepted and read as something else
    ("F6a", "quartz", "UTC", "0 5X * * * ?", "2026-01-01T00:00:00Z", 2,
     "2026-01-01T00:05:00Z 2026-01-01T01:05:00Z", "quartz", "2026-01-01T00:05:00Z 2026-01-01T01:05:00Z"),
    ("F6b", "quartz", "UTC", "0 1-5/0 * * * ?", "2026-01-01T00:00:00Z", 2,
     "2026-01-01T00:01:00Z 2026-01-01T01:01:00Z", "quartz", "2026-01-01T00:01:00Z 2026-01-01T01:01:00Z"),
    ("F6c", "quartz", "UTC", "0 */0 * * * ?", "2026-01-01T00:00:00Z", 2,
     "2026-01-01T00:01:00Z 2026-01-01T00:02:00Z", "quartz", "2026-01-01T00:01:00Z 2026-01-01T00:02:00Z"),
    ("F6d", "quartz", "UTC", "0 0 0 ? * 9#2", "2026-01-01T00:00:00Z", 2, "", "quartz", "!error"),
    ("F6e", "quartz", "UTC", "0 0 0 0W * ?", "2026-01-01T00:00:00Z", 2, "", "quartz", "!error"),
]


def unix(s):
    return int(dt.datetime.strptime(s, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=dt.timezone.utc).timestamp())


def iso(tok):
    if tok.startswith("!"):
        return tok
    return dt.datetime.fromtimestamp(int(float(tok)), dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def library(lib, cases):
    inp = "".join(f"{z}\t{e}\t{unix(s)}\t{n}\n" for _, _, z, e, s, n, *_ in cases)
    p = subprocess.run(LIBS[lib], input=inp, capture_output=True, text=True, env={**os.environ, **ENV}, timeout=300)
    outs = p.stdout.splitlines()
    assert len(outs) == len(cases), (lib, p.stderr[-400:])
    return [o if o.startswith("!error") else " ".join(iso(t) for t in o.split()) for o in outs]


def reference(dialect, zone, expr, start, n):
    p = subprocess.run([CRONSPEC, "next", "-d", dialect, "-z", zone, "--from", start, "-n", str(n), expr], capture_output=True, text=True)
    if p.returncode:
        return "!error"
    return " ".join(line.split()[0] for line in p.stdout.splitlines())


def main():
    bad = 0
    by_lib = {}
    for c in CASES:
        by_lib.setdefault(c[1], []).append(c)
    for lib, cases in by_lib.items():
        for c, got in zip(cases, library(lib, cases)):
            cid, _, zone, expr, start, n, want_got, ref_d, want_ref = c
            ref = reference(ref_d, zone, expr, start, n)
            ok_got, ok_ref = got == want_got, ref == want_ref
            bad += not (ok_got and ok_ref)
            print(f"{cid:4} {lib:11} {expr!r:22} {'reproduced' if ok_got else 'CHANGED'}; reference ({ref_d}) {'ok' if ok_ref else 'DIFFERS'}")
            if not ok_got:
                print(f"     library now: {got}\n     recorded:    {want_got}")
            if not ok_ref:
                print(f"     cronspec:    {ref}\n     recorded:    {want_ref}")
    print(f"findings: {len(CASES) - bad}/{len(CASES)} cases as recorded")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
