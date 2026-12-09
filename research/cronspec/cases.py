"""Deterministic case generators for the cronspec conformance suites.

Every case is (zone, expression, start Unix seconds, n runs). The suites in
crates/cronspec/suite/ are these cases with the runs the reference
implementation produced (record.py).
"""
import datetime as dt
import random
from zoneinfo import ZoneInfo

START = int(dt.datetime(2026, 1, 1, tzinfo=dt.timezone.utc).timestamp())
ZONES = ["America/New_York", "Europe/Berlin", "Australia/Lord_Howe", "America/Santiago", "Australia/Sydney"]

# ---------------------------------------------------------------- Vixie grammar

VF = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)]
MON = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
DOW = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]


def _velem(R, i, lo, hi):
    k = R.random()
    if k < .12:
        return "*"
    if k < .25:
        return f"*/{R.randint(1, hi - lo + 2)}"
    a = R.randint(lo, hi)
    if k < .50:
        return _name(R, i, a)
    if k < .55:
        return f"{a}/{R.randint(1, hi - lo + 1)}"  # N/step: robfig and GitHub, not cronie
    b = R.randint(a, hi)
    if i == 4 and R.random() < .1:
        a, b = R.randint(1, 6), 0  # cronie's x-0 == x-7
    if k < .82:
        return f"{_name(R, i, a)}-{_name(R, i, b)}"
    return f"{a}-{b}/{R.randint(1, max(1, b - a + 1))}"


def _name(R, i, v):
    if i == 3 and R.random() < .2:
        return MON[v - 1].upper() if R.random() < .5 else MON[v - 1]
    if i == 4 and v < 7 and R.random() < .2:
        return DOW[v].upper() if R.random() < .5 else DOW[v]
    return str(v)


def vixie_random(n, seed):
    """Random expressions over the Vixie grammar, plus a share of mutants."""
    R = random.Random(seed)
    out = []
    for _ in range(n):
        f = []
        for i, (lo, hi) in enumerate(VF):
            if i in (0, 1) and R.random() < .5:
                f.append(str(R.randint(lo, hi)))
            else:
                f.append(",".join(_velem(R, i, lo, hi) for _ in range(R.choice([1, 1, 1, 2, 3]))))
        e = " ".join(f)
        if R.random() < .1:  # mutate: one character inserted, deleted or replaced
            p = R.randrange(len(e))
            c = R.choice("*/-,0123456789 L?#~xW")
            e = R.choice([e[:p] + c + e[p:], e[:p] + e[p + 1:], e[:p] + c + e[p + 1:]]).strip()
        out.append(e)
    return out


def vixie_realistic(n, seed):
    R = random.Random(seed)
    r = R.randint
    shapes = [
        lambda: f"{r(0,59)} {r(0,23)} * * *", lambda: f"*/{R.choice([5,10,15,20,30])} * * * *",
        lambda: f"{r(0,59)} {r(0,23)} * * {r(1,5)}-{r(5,6)}", lambda: f"{r(0,59)} {r(0,23)} * * {r(0,7)}",
        lambda: f"{r(0,59)} {r(0,23)} {r(1,28)} * *", lambda: f"{r(0,59)} */{R.choice([2,3,4,6,12])} * * *",
        lambda: f"{r(0,59)} {r(0,23)} */{R.choice([2,3,7,10])} * *", lambda: f"{r(0,59)} {r(0,23)} * * */{R.choice([2,3])}",
        lambda: f"{r(0,59)} {r(0,23)} {r(1,7)}-{r(8,14)} * {r(0,6)}", lambda: f"{r(0,59)} {r(0,23)} {r(1,28)} * {r(1,5)}",
        lambda: f"0 {r(0,11)},{r(12,23)} * * {r(1,5)}", lambda: f"{r(0,59)} {r(0,23)} {r(1,31)} {r(1,12)} *",
        lambda: f"{r(0,59)} {r(0,23)} * * 1-5", lambda: f"{r(0,59)} {r(0,23)} 1 */{R.choice([2,3,6])} *",
        lambda: f"{r(0,59)} {r(9,17)} * * 0,6", lambda: f"{r(0,59)} {r(0,23)} * * 5-7",
        lambda: f"{r(0,59)} {r(0,23)} * * {R.choice(['MON-FRI','mon-fri','SAT,SUN','sun'])}",
        lambda: f"{r(0,59)} {r(0,23)} 1 {R.choice(['JAN','apr','JUL,OCT'])} *",
        lambda: R.choice(["@daily", "@hourly", "@weekly", "@monthly", "@yearly", "@midnight", "@annually"]),
        lambda: f"{r(0,59)} {r(0,23)} */{R.choice([2,3])} * {r(1,5)}",
        lambda: f"{r(0,59)} {r(0,23)} * * {r(1,5)}-{r(1,5)}",
        lambda: f"*/{R.choice([7,9,11,13,25,45])} * * * *",
        lambda: f"{r(0,59)} {r(0,23)} {r(1,31)} * *",
        lambda: f"{r(0,59)} {r(0,23)}-{r(0,23)} * * *",
    ]
    return [shapes[i % len(shapes)]() for i in range(n)]


# ---------------------------------------------------------------- Quartz grammar

QF = [(0, 59), (0, 59), (0, 23), (1, 31), (1, 12), (1, 7)]
QDOW = [d.upper() for d in DOW]


def quartz_realistic(n, seed):
    R = random.Random(seed)
    r = R.randint
    def s():
        return "0" if R.random() < .8 else str(r(0, 59))
    shapes = [
        lambda: f"{s()} {r(0,59)} {r(0,23)} * * ?", lambda: f"{s()} {r(0,59)} {r(0,23)} ? * MON-FRI",
        lambda: f"{s()} 0/{R.choice([5,10,15,30])} * * * ?", lambda: f"{s()} {r(0,59)} {r(0,23)} L * ?",
        lambda: f"{s()} {r(0,59)} {r(0,23)} L-{r(1,5)} * ?", lambda: f"{s()} {r(0,59)} {r(0,23)} ? * {r(1,7)}L",
        lambda: f"{s()} {r(0,59)} {r(0,23)} ? * {r(1,7)}#{r(1,4)}", lambda: f"{s()} {r(0,59)} {r(0,23)} {r(1,28)}W * ?",
        lambda: f"{s()} {r(0,59)} {r(0,23)} LW * ?", lambda: f"{s()} {r(0,59)} {r(0,23)} {r(1,28)} * ?",
        lambda: f"{s()} {r(0,59)} {r(0,23)} 1/{R.choice([2,5,7,10])} * ?", lambda: f"{s()} {r(0,59)} {r(0,23)} ? * {r(1,7)}",
        lambda: f"{s()} {r(0,59)} {r(9,17)}-{r(18,23)} ? * {R.choice(QDOW)}", lambda: f"{s()} {r(0,59)} {r(0,23)} {r(1,28)} {r(1,12)} ?",
        lambda: f"{s()} {r(0,59)} {r(0,23)} * * ? {r(2026,2030)}", lambda: f"0/{R.choice([10,15,30])} * * * * ?",
        lambda: f"{s()} {r(0,59)} {r(0,23)} ? {R.choice(['JAN','MAR-MAY','JUN,DEC'])} {R.choice(QDOW)}",
        lambda: f"{s()} {r(0,59)} {r(20,23)}-{r(0,3)} ? * *",
        lambda: f"{s()} {r(0,59)} {r(0,23)} ? * {R.choice(QDOW)}-{R.choice(QDOW)}",
        lambda: f"{s()} {r(0,59)} */{R.choice([2,3,4,6])} * * ?",
    ]
    return [shapes[i % len(shapes)]() for i in range(n)]


def _qelem(R, i, lo, hi):
    k = R.random()
    if k < .1:
        return "*"
    if k < .2:
        return f"*/{R.randint(1, min(hi - lo + 1, 7 if i == 5 else 99))}"
    if k < .3:
        return f"{R.randint(lo, hi)}/{R.randint(1, min(hi - lo + 1, 7 if i == 5 else 99))}"
    a = R.randint(lo, hi)
    if k < .55:
        return str(a)
    b = R.randint(lo, hi)  # may wrap around
    if k < .8:
        return f"{a}-{b}"
    return f"{a}-{b}/{R.randint(1, hi - lo + 1)}"


def quartz_random(n, seed):
    R = random.Random(seed)
    out = []
    for _ in range(n):
        f = []
        for i, (lo, hi) in enumerate(QF):
            if i in (0, 1, 2) and R.random() < .5:
                f.append(str(R.randint(lo, hi)))
            elif i in (3, 5):
                f.append(None)
            else:
                f.append(",".join(_qelem(R, i, lo, hi) for _ in range(R.choice([1, 1, 2, 3]))))
        # day fields: one is '?'
        k = R.random()
        if k < .5:
            f[5] = "?"
            if R.random() < .3:
                f[3] = R.choice(["L", f"L-{R.randint(0,5)}", "LW", f"{R.randint(1,31)}W", f"L-{R.randint(1,3)}W"])
            else:
                f[3] = ",".join(_qelem(R, 3, 1, 31) for _ in range(R.choice([1, 1, 2])))
        else:
            f[3] = "?"
            if R.random() < .3:
                f[5] = R.choice([f"{R.randint(1,7)}L", f"{R.randint(1,7)}#{R.randint(1,5)}", "L"])
            else:
                f[5] = ",".join(_qelem(R, 5, 1, 7) for _ in range(R.choice([1, 1, 2])))
        if R.random() < .2:
            f.append(str(R.randint(2026, 2032)) if R.random() < .5 else f"{R.randint(2026,2028)}-{R.randint(2028,2035)}")
        e = " ".join(f)
        if R.random() < .1:
            p = R.randrange(len(e))
            c = R.choice("*/-,0123456789 L?#WX")
            e = R.choice([e[:p] + c + e[p:], e[:p] + e[p + 1:], e[:p] + c + e[p + 1:]]).strip()
        out.append(e)
    return out


# ---------------------------------------------------------------- DST scenarios

def transitions_2026(zone):
    """(kind, utc instant, local wall time just before, local just after) for 2026."""
    z = ZoneInfo(zone)
    out = []
    t = dt.datetime(2026, 1, 1, tzinfo=dt.timezone.utc)
    prev = t.astimezone(z).utcoffset()
    while t.year < 2027:
        t2 = t + dt.timedelta(minutes=30)
        off = t2.astimezone(z).utcoffset()
        if off != prev:
            # refine to the minute
            a = t
            while (a + dt.timedelta(minutes=1)).astimezone(z).utcoffset() == prev:
                a += dt.timedelta(minutes=1)
            at = a + dt.timedelta(minutes=1)
            out.append(("spring" if off > prev else "fall", int(at.timestamp()), at.astimezone(z).replace(tzinfo=None) - (off - prev), (off - prev)))
            prev = off
        t = t2
    return out


def dst_cases(dialect):
    """Expressions aimed at the skipped/repeated hour of 10 real transitions."""
    out = []
    for zone in ZONES:
        for kind, at, before, delta in transitions_2026(zone):
            # wall-clock hour in which the gap/fold starts
            h = before.hour if kind == "spring" else (before + delta).hour
            m0 = before.minute if kind == "spring" else (before + delta).minute
            H = lambda k: (h + k) % 24
            ex = [f"{m} {h} * * *" for m in sorted({0, 15, 30, 45, 59, m0, (m0 + 15) % 60})]
            ex += [f"{m} {H(-1)} * * *" for m in (0, 30)] + [f"{m} {H(1)} * * *" for m in (0, 30)]
            ex += [f"*/15 {h} * * *", f"* {h} * * *", "0 * * * *", "30 * * * *", "*/30 * * * *",
                   f"0,30 {h} * * *", f"5,35 {h},{H(1)} * * *", f"0 {h}-{H(1) if H(1) > h else 23} * * *",
                   "0 0 * * *", "0 23 * * *", f"{m0} {h} * * 0-6", f"15 {h} 1-31 * *"]
            if dialect in ("cronie", "k8s"):
                ex += ["@hourly", "@daily"]
            start = at - 4 * 3600
            for e in dict.fromkeys(ex):
                out.append((zone, e, start, 6))
    return out


def to_quartz(e):
    """Vixie 5-field -> Quartz 6-field (seconds 0, '?' day-of-week)."""
    if e.startswith("@"):
        return None
    m, h, dom, mon, dow = e.split()
    if dow in ("*",):
        return f"0 {m} {h} {dom} {mon} ?"
    if dom == "*":
        q = []
        for part in dow.split(","):
            q.append("-".join(str(int(x) + 1) if x.isdigit() else x for x in part.split("-")))
        return f"0 {m} {h} ? {mon} {','.join(q)}"
    return None


def to_aws(e):
    q = to_quartz(e)
    return None if q is None else " ".join(q.split()[1:]) + " *"
