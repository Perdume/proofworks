#!/usr/bin/env python3
"""Attribute every survey mismatch (results/<lib>.tsv) to a cause, by finding a
named hypothesis that reproduces the library's output exactly.

    classify.py [lib ...]      prints a cause table, writes results/<lib>.causes.tsv

Hypotheses are evaluated with the cronspec binary (CRONSPEC, default
target/release/cronspec): field sets come from `cronspec explain -d cronie` of a
rewritten expression, DST variants from `cronspec next --dst <policy>`.
A mismatch no hypothesis reproduces is reported as `unexplained`.
"""
import datetime as dt
import functools
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
CRONSPEC = os.environ.get("CRONSPEC", os.path.join(ROOT, "target", "release", "cronspec"))
DOW = {n: i for i, n in enumerate(["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"])}
FULL = {"minute": range(60), "hour": range(24), "month": range(1, 13), "dom": range(1, 32), "dow": range(7)}
POLICIES = [f"{g}/{f}" for g in ("skip", "transition", "shift") for f in ("early", "late", "twice")] + ["robfig"]


@functools.lru_cache(maxsize=None)
def explain(expr):
    p = subprocess.run([CRONSPEC, "explain", "-d", "cronie", expr], capture_output=True, text=True)
    if p.returncode:
        return None
    sets = {}
    for line in p.stdout.splitlines():
        k, _, v = line.partition(" ")
        v = v.strip()
        if k in FULL:
            sets[k] = set(FULL[k]) if v == "*" else {DOW[x] if k == "dow" else int(x) for x in v.split(",")}
    return sets


def parse_iso(s):
    return dt.datetime.strptime(s, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=dt.timezone.utc)


def runs_utc(sets, dayrule, start, n, years=30):
    """First n UTC runs strictly after start for explicit field sets and a day rule."""
    out = []
    day = start.date()
    end = day + dt.timedelta(days=366 * years)
    times = sorted((h, m) for h in sets["hour"] for m in sets["minute"])
    while day < end and len(out) < n:
        if day.month in sets["month"]:
            dom, dow = day.day in sets["dom"], (day.isoweekday() % 7) in sets["dow"]
            if dayrule(dom, dow):
                for h, m in times:
                    t = dt.datetime(day.year, day.month, day.day, h, m, tzinfo=dt.timezone.utc)
                    if t > start:
                        out.append(t.strftime("%Y-%m-%dT%H:%M:%SZ"))
                        if len(out) == n:
                            break
        day += dt.timedelta(days=1)
    return tuple(out)


def fields(expr):
    f = expr.split()
    return f if len(f) == 5 else None


MONTHS = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
DAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]


def value(field, tok):
    t = tok.lower()
    if field == 3 and t in MONTHS:
        return MONTHS.index(t) + 1
    if field == 4 and t in DAYS:
        return DAYS.index(t)
    return int(t) if t.isdigit() else t


# --- rewrites of the expression text --------------------------------------------------
def equal_range_is_star(expr):
    """croniter >= 5: a range whose bounds are equal (`5-5`, `JAN-JAN`) is the whole field."""
    f = fields(expr)
    if not f:
        return None
    out = []
    for i, x in enumerate(f):
        parts = []
        for el in x.split(","):
            m = re.fullmatch(r"(\w+)-(\w+)(/\d+)?", el)
            same = m and value(i, m.group(1)) == value(i, m.group(2))
            parts.append("*" + (m.group(3) or "") if same else el)
        out.append(",".join(parts))
    new = " ".join(out)
    return new if new != expr else None


# --- day rules, as functions of the raw DOM / DOW text ---------------------------------
def rule_cronie(dom_t, dow_t):
    """cronie: AND when either field's first character is `*`, else OR."""
    star = dom_t.startswith("*") or dow_t.startswith("*")
    return (lambda a, b: a and b) if star else (lambda a, b: a or b)


def rule_exact_star(dom_t, dow_t):
    """POSIX reading used by most libraries: a field is unrestricted only when it is exactly `*`."""
    if dom_t == "*" or dow_t == "*":
        return lambda a, b: a and b
    return lambda a, b: a or b


def rule_star_element(dom_t, dow_t):
    """robfig: AND when either field has a `*` or `?` element without a step > 1, else OR."""
    def star(t):
        return any(re.fullmatch(r"[*?](/1)?", el) for el in t.split(","))
    return (lambda a, b: a and b) if star(dom_t) or star(dow_t) else (lambda a, b: a or b)


def rule_and(dom_t, dow_t):
    return lambda a, b: a and b


DAY_RULES = {"cronie": rule_cronie, "exact-star": rule_exact_star, "star-element": rule_star_element, "always-and": rule_and}

# (cause, rewrite or None, day rule name)
HYPOTHESES = [
    ("day-rule: unrestricted means exactly `*` (cronie: first character `*`)", None, "exact-star"),
    ("day-rule: unrestricted means a `*` element without step (robfig starBit)", None, "star-element"),
    ("day-rule: DOM and DOW always ANDed", None, "always-and"),
    ("N-N range read as the whole field", equal_range_is_star, "cronie"),
    ("N-N range read as the whole field + day-rule exactly `*`", equal_range_is_star, "exact-star"),
]


def classify_runs(zone, expr, start, n, got):
    if zone != "UTC":
        return None
    f = fields(expr)
    if not f:
        return None
    for cause, rewrite, rule in HYPOTHESES:
        e2 = rewrite(expr) if rewrite else expr
        if e2 is None:
            continue
        sets = explain(e2)
        f2 = fields(e2)
        if sets is None or not f2:
            continue
        if runs_utc(sets, DAY_RULES[rule](f[2], f[4]), parse_iso(start), n) == got:
            return cause
    return None


def classify_dst(zone, expr, start, n, got):
    for e2, prefix in ((expr, ""), (equal_range_is_star(expr), "N-N range read as the whole field + ")):
        if e2:
            hit = classify_dst1(zone, e2, start, n, got)
            if hit:
                return prefix + hit
    return None


def classify_dst1(zone, expr, start, n, got):
    hits = []
    for pol in POLICIES:
        p = subprocess.run([CRONSPEC, "next", "-d", "cronie", "-z", zone, "--from", start, "-n", str(n), "--dst", pol, expr],
                           capture_output=True, text=True)
        runs = tuple(line.split()[0] for line in p.stdout.splitlines())
        if runs == got:
            hits.append(pol)
    return "DST policy " + " = ".join(hits) if hits else None


def reason(dialect, expr):
    """Why `dialect` rejects expr, from cronspec's transcription of its parser."""
    p = subprocess.run([CRONSPEC, "explain", "-d", dialect, expr], capture_output=True, text=True)
    msg = p.stderr.strip().removeprefix(f"cronspec: {dialect}: ")
    return generalize(msg.split(": ", 1)[-1] if ": " in msg else msg)


def generalize(msg):
    msg = re.sub(r"`[^`]*`", "`X`", msg)
    msg = re.sub(r"\d+", "N", msg)
    return msg[:90]


def classify_accept(lib, kind, expr, got):
    if kind == "accepts":
        return "accepts what cronie rejects: " + reason("cronie", expr)
    if lib == "robfig":  # the oracle prints no message; cronspec's k8s parser is a transcription
        return "rejects what cronie accepts: " + reason("k8s", expr)
    return "rejects what cronie accepts: " + generalize(got.removeprefix("!error").strip() or "(no message)")


def main():
    libs = sys.argv[1:] or ["croniter", "cron-parser", "croner", "gronx", "robfig"]
    report = []
    for lib in libs:
        path = os.path.join(HERE, "results", f"{lib}.tsv")
        tally = {}
        out = []
        for line in open(path):
            if line.startswith("#"):
                continue
            suite, kind, zone, expr, start, exp, got = line.rstrip("\n").split("\t")
            n = len(exp.split()) if exp != "!error" else 8
            cause = None
            if kind in ("rejects", "accepts"):
                cause = classify_accept(lib, kind, expr, got)
            else:
                gruns = tuple(got.split())
                cause = classify_runs(zone, expr, start, len(exp.split()), gruns)
                if cause is None and zone != "UTC":
                    cause = classify_dst(zone, expr, start, len(exp.split()), gruns)
                cause = cause or f"{kind}: unexplained"
            tally[cause] = tally.get(cause, 0) + 1
            out.append(f"{cause}\t{line.rstrip()}")
        with open(os.path.join(HERE, "results", f"{lib}.causes.tsv"), "w") as fh:
            fh.write("# cause\tsuite\tkind\tzone\texpression\tstart\texpected (cronie)\tgot\n" + "\n".join(sorted(out)) + "\n")
        lines = [f"== {lib}: {sum(tally.values())} mismatches"]
        lines += [f"  {k:5}  {c}" for c, k in sorted(tally.items(), key=lambda kv: (-kv[1], kv[0]))]
        print("\n".join(lines))
        report.extend(lines)
    if not sys.argv[1:]:
        with open(os.path.join(HERE, "results", "causes.txt"), "w") as fh:
            fh.write("\n".join(report) + "\n")


if __name__ == "__main__":
    main()
