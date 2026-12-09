#!/usr/bin/env python3
"""Independent roster rule checker, written from crates/rostermodel/README.md (not from the
Rust code), plus its own random model generator.

usage: oracle.py gen --cases N --seed S --out FILE.jsonl
           Random models (every rule kind, JSON shorthands: bare-string shifts and people,
           "work"/"off"/"all", day selections, labels, filters, history) with a random roster
           each, scored by this checker: one JSON object per line
           {"model": ..., "roster": ..., "hard": H, "cost": C}.
       oracle.py check FILE.jsonl
           Re-score every line with this checker and compare with the stored numbers
           (oracle drift).

The Rust side (crates/rostermodel/tests/oracle.rs) parses the same lines with Model::from_json
and Roster::from_json and asserts that rostermodel::score gives the same hard units and cost.
"""
import json
import random
import sys

WEEKDAYS = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]


class M:
    """A parsed model, by the README."""

    def __init__(self, j):
        self.days = j["days"]
        self.wd0 = WEEKDAYS.index(j.get("first_weekday") or "mon")
        self.holidays = set(j.get("holidays") or [])
        self.shifts = []  # (id, work)
        for s in j["shifts"]:
            if isinstance(s, str):
                self.shifts.append((s, True))
            else:
                self.shifts.append((s["id"], s.get("work", True) is not False))
        self.ids = [s[0] for s in self.shifts]
        self.people = []  # (name, grades, cannot set, history list)
        for p in j.get("people") or []:
            if isinstance(p, str):
                self.people.append((p, [], set(), []))
                continue
            g = p.get("grades") or []
            if isinstance(g, str):
                g = [g]
            cannot = self.set_of(p["cannot"]) if p.get("cannot") is not None else set()
            self.people.append((p["name"], g, cannot, [self.ids.index(h) for h in (p.get("history") or [])]))
        self.names = [p[0] for p in self.people]
        self.rules = j.get("rules") or []

    def set_of(self, v):
        if isinstance(v, list):
            out = set()
            for x in v:
                out |= self.set_of(x)
            return out
        if v in self.ids:
            return {self.ids.index(v)}
        work = {i for i, s in enumerate(self.shifts) if s[1]}
        return {"work": work, "off": set(range(len(self.shifts))) - work, "all": set(range(len(self.shifts)))}[v]

    def weekend(self, d):  # d from 0
        return (self.wd0 + d) % 7 >= 5

    def holiday(self, d):
        return (d + 1) in self.holidays

    def selected(self, sel, d):
        if sel is None or sel == "all":
            return True
        if isinstance(sel, list):
            return (d + 1) in sel
        return {
            "weekdays": not self.weekend(d) and not self.holiday(d),
            "weekend": self.weekend(d),
            "holidays": self.holiday(d),
            "weekend_or_holiday": self.weekend(d) or self.holiday(d),
        }[sel]

    def applies(self, r, p):
        if r.get("people") is not None and self.names[p] not in r["people"]:
            return False
        if r.get("grade") is not None and r["grade"] not in self.people[p][1]:
            return False
        return True


def score(j, roster_j):
    m = M(j)
    cell = {}
    for row in roster_j["people"]:
        p = m.names.index(row["name"])
        for d, s in enumerate(row["shifts"]):
            cell[p, d] = m.ids.index(s)

    def at(p, d):
        if d < 0:
            h = m.people[p][3]
            return h[len(h) + d]
        return cell[p, d]

    hard = 0
    cost = 0
    for p in range(len(m.people)):
        for d in range(m.days):
            if at(p, d) in m.people[p][2]:
                hard += 1
    for r in m.rules:
        w = r.get("weight")
        if w == 0:
            continue
        units = 0
        t = r["type"]
        persons = [p for p in range(len(m.people)) if m.applies(r, p)]
        if t in ("cover", "count"):
            s = m.set_of(r["shift"])
            lo = r.get("min") or 0
            hi = r.get("max")
            groups = []
            if t == "cover":
                for d in range(m.days):
                    if m.selected(r.get("days"), d):
                        groups.append(sum(1 for p in persons if at(p, d) in s))
            else:
                for p in persons:
                    groups.append(sum(1 for d in range(m.days) if m.selected(r.get("days"), d) and at(p, d) in s))
            for c in groups:
                units += max(0, lo - c) + (max(0, c - hi) if hi is not None else 0)
        elif t == "forbid":
            pat = [m.set_of(x) for x in r["pattern"]]
            L = len(pat)
            for p in persons:
                for start in range(-len(m.people[p][3]), m.days - L + 1):
                    if start + L - 1 >= 0 and all(at(p, start + i) in pat[i] for i in range(L)):
                        units += 1
        elif t == "max_run":
            s = m.set_of(r["shift"])
            k = r["max"]
            for p in persons:
                for start in range(-len(m.people[p][3]), m.days - k):
                    end = start + k
                    if end >= 0 and all(at(p, start + i) in s for i in range(k + 1)):
                        units += 1
        elif t == "rest_after":
            s = m.set_of(r["shift"])
            rest = m.set_of(r["rest"]) if r.get("rest") is not None else m.set_of("off")
            for p in persons:
                for d in range(-len(m.people[p][3]), m.days - 1):
                    if at(p, d) in s and at(p, d + 1) not in s:
                        for i in range(1, r["rest_days"] + 1):
                            e = d + i
                            if 0 <= e < m.days and at(p, e) not in rest:
                                units += 1
        elif t == "request":
            p = m.names.index(r["who"])
            want = r.get("want", True) is not False
            units = 1 if (at(p, r["day"] - 1) in m.set_of(r["shift"])) != want else 0
        elif t == "fair":
            s = m.set_of(r["shift"])
            counts = [sum(1 for d in range(m.days) if m.selected(r.get("days"), d) and at(p, d) in s) for p in persons]
            units = max(counts) - min(counts) if counts else 0
        else:
            raise ValueError(t)
        if w is None:
            hard += units
        else:
            cost += w * units
    return hard, cost


def gen_case(rng):
    ns = rng.randint(2, 5)
    ids = ["D", "E", "N", "O", "V"][:ns]
    work = [True] * ns
    work[ns - 1] = rng.random() < 0.2
    if ns > 3 and rng.random() < 0.3:
        work[ns - 2] = False
    shifts = []
    for i, sid in enumerate(ids):
        if work[i] and rng.random() < 0.4:
            shifts.append(sid)
        else:
            o = {"id": sid}
            if rng.random() < 0.5:
                o["name"] = f"근무 {sid}"
            if not work[i] or rng.random() < 0.3:
                o["work"] = work[i]
            shifts.append(o)
    days = rng.randint(1, 14)
    np = rng.randint(1, 6)
    names = [f"{c}{i}" for i, c in zip(range(np), "김이박최정강조윤")]
    grades = ["경력", "신규", "책임"]
    people = []
    for name in names:
        if rng.random() < 0.3:
            people.append(name)
            continue
        p = {"name": name}
        g = [x for x in grades if rng.random() < 0.4]
        if g:
            p["grades"] = g[0] if len(g) == 1 and rng.random() < 0.5 else g
        if rng.random() < 0.15:
            p["cannot"] = rng.choice(ids[1:])
        if rng.random() < 0.6:
            p["history"] = [rng.choice(ids) for _ in range(rng.randint(0, 5))]
        people.append(p)
    has_work = any(work)
    has_off = not all(work)

    def a_set():
        r = rng.random()
        if r < 0.1 and has_work:
            return "work"
        if r < 0.2 and has_off:
            return "off"
        if r < 0.25:
            return "all"
        if r < 0.6:
            return rng.choice(ids)
        pick = [x for x in ids if rng.random() < 0.5] or [rng.choice(ids)]
        return pick

    def a_days():
        r = rng.random()
        if r < 0.5:
            return None
        if r < 0.85:
            return rng.choice(["all", "weekdays", "weekend", "holidays", "weekend_or_holiday"])
        return sorted({rng.randint(1, days) for _ in range(rng.randint(0, 4))})

    rules = []
    for _ in range(rng.randint(1, 10)):
        t = rng.choice(["cover", "forbid", "max_run", "rest_after", "count", "request", "fair"])
        r = {"type": t}
        if t == "cover":
            r["shift"] = a_set()
            r["min"] = rng.randint(0, np)
            if rng.random() < 0.5:
                r["max"] = r["min"] + rng.randint(0, 2)
            dd = a_days()
            if dd is not None:
                r["days"] = dd
        elif t == "forbid":
            r["pattern"] = [a_set() for _ in range(rng.randint(1, 3))]
        elif t == "max_run":
            r["shift"] = a_set()
            r["max"] = rng.randint(0, 4)
        elif t == "rest_after":
            r["shift"] = a_set()
            r["rest_days"] = rng.randint(1, 3)
            if rng.random() < 0.5 or not has_off:
                r["rest"] = a_set()
        elif t == "count":
            r["shift"] = a_set()
            if rng.random() < 0.7:
                r["min"] = rng.randint(0, days)
            if rng.random() < 0.7:
                r["max"] = r.get("min", 0) + rng.randint(0, 3)
            dd = a_days()
            if dd is not None:
                r["days"] = dd
        elif t == "request":
            r["who"] = rng.choice(names)
            r["day"] = rng.randint(1, days)
            r["shift"] = a_set()
            if rng.random() < 0.3:
                r["want"] = False
        else:
            r["shift"] = a_set()
            dd = a_days()
            if dd is not None:
                r["days"] = dd
        x = rng.random()
        if x < 0.35:
            pass
        elif x < 0.4:
            r["weight"] = None
        elif x < 0.45:
            r["weight"] = 0
        else:
            r["weight"] = rng.randint(1, 50)
        if rng.random() < 0.2:
            r["label"] = f"규칙 {len(rules)}"
        if t != "request" and rng.random() < 0.2:
            r["people"] = [n for n in names if rng.random() < 0.5]
        if t != "request" and rng.random() < 0.2:
            r["grade"] = rng.choice(grades)
        rules.append(r)
    model = {"days": days, "shifts": shifts, "people": people, "rules": rules}
    if rng.random() < 0.7:
        model["first_weekday"] = rng.choice(WEEKDAYS)
    if rng.random() < 0.5:
        model["holidays"] = sorted({rng.randint(1, days) for _ in range(rng.randint(0, 3))})
    roster = {"people": [{"name": n, "shifts": [rng.choice(ids) for _ in range(days)]} for n in rng.sample(names, len(names))]}
    return model, roster


def main():
    args = sys.argv[1:]
    if not args or args[0] not in ("gen", "check"):
        sys.exit(__doc__)
    if args[0] == "gen":
        opts = dict(zip(args[1::2], args[2::2]))
        n, seed, out = int(opts["--cases"]), int(opts["--seed"]), opts["--out"]
        rng = random.Random(seed)
        with open(out, "w", encoding="utf-8") as f:
            for _ in range(n):
                model, roster = gen_case(rng)
                hard, cost = score(model, roster)
                f.write(json.dumps({"model": model, "roster": roster, "hard": hard, "cost": cost}, ensure_ascii=False) + "\n")
        print(f"oracle: wrote {n} cases to {out}")
    else:
        bad = 0
        lines = open(args[1], encoding="utf-8").read().splitlines()
        for i, line in enumerate(lines):
            c = json.loads(line)
            got = score(c["model"], c["roster"])
            if got != (c["hard"], c["cost"]):
                bad += 1
                print(f"line {i + 1}: stored {(c['hard'], c['cost'])}, oracle {got}")
        print(f"oracle: {len(lines)} cases re-scored, {bad} differ")
        sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
