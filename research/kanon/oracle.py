"""Oracle for kanon: brute force over the whole generalization lattice, from
what each person really is (gen.py's truth.json), against the kanon CLI.

    python3 -I oracle.py KANON GATEDIR [quick|full]

GATEDIR holds records.csv and truth.json from gen.py (4 quasi-identifiers)
and GATEDIR/extra the same with --extra (8). The oracle never reads the
CSV's spellings: ages, days, 시군구 come from the generator, and the levels
are computed here with numpy (P34's grouping: one np.unique per node).

Checks, for every setting (k, l, suppression share, column limits): the CLI's
minimal passing nodes and, for each, its suppressed rows and classes left,
equal the brute force over every node of the lattice; and the CLI's risk at
the bottom node equals the brute force's.
  quick: 4 QIs 12 settings, 8 QIs (5,000 people) 2 settings
  full:  4 QIs 54 settings (k 2/5/10 x l -/2/3 x 0/1/5 % x limits or not),
         8 QIs (20,000 people) 4 settings
"""
import itertools
import json
import os
import subprocess
import sys

import numpy as np

AREA = {11: "수도권", 28: "수도권", 41: "수도권", 26: "영남권", 27: "영남권", 31: "영남권", 47: "영남권", 48: "영남권",
        12: "호남권", 52: "호남권", 30: "충청권", 36: "충청권", 43: "충청권", 44: "충청권", 51: "강원권", 50: "제주권"}
QI4 = "나이:age,성별:keep,주소:region,진료일:date"
QI8 = QI4 + ",직업:occupation,학력:custom,혼인:keep,우편번호:postcode"


def dense(values):
    """Any hashable values → dense int codes."""
    idx = {}
    return np.array([idx.setdefault(v, len(idx)) for v in values], dtype=np.int64)


def levels_of(truth):
    rows = truth["rows"]
    n = len(rows)
    zero = np.zeros(n, dtype=np.int64)
    age = np.array([r["age"] for r in rows])
    sex = np.array([r["sex"] for r in rows])

    def reg(level):
        """시군구 → 시도 → 권역; an unreadable value keeps its text up to the
        level where its 시도 (if any) is known."""
        out = []
        for r in rows:
            t = r["region"]
            if t[0] >= 0:
                c = t[0]
                out.append(("u", c) if level == 0 else ("s", c // 1000) if level == 1 else ("a", AREA[c // 1000]))
            elif level > 0 and t[1]:
                out.append(("s", t[1]) if level == 1 else ("a", AREA[t[1]]))
            else:
                out.append(("raw", r["raw"]))
        return dense(out)

    day = np.array([r["day"] for r in rows])
    d = np.datetime64("2025-01-01") + day.astype("timedelta64[D]")
    month = d.astype("datetime64[M]").astype(int)
    quarter = month // 3
    lv = [
        [age, age // 5, age // 10, age // 20, zero],
        [sex, zero],
        [reg(0), reg(1), reg(2), zero],
        [day, month, quarter, zero, zero],
    ]
    if "job" in rows[0]:
        job = np.array([r["job"] for r in rows])
        edu = np.array([r["edu"] for r in rows])
        mar = np.array([r["mar"] for r in rows])
        post = np.array([r["post"] for r in rows])
        lv += [[job, job // 5, zero], [edu, (edu >= 2).astype(np.int64), zero], [mar, zero], [post, post // 10, post // 100, zero]]
    dx = np.array([r["dx"] for r in rows])
    return [[dense(x.tolist()) if x.dtype != np.int64 or x.min() < 0 else x for x in col] for col in lv], dx


def node_classes(levels, node):
    code = np.zeros(len(levels[0][0]), dtype=np.int64)
    for q, v in enumerate(node):
        x = levels[q][v]
        code = code * (int(x.max()) + 1) + x
    _, inv, cnt = np.unique(code, return_inverse=True, return_counts=True)
    return inv, cnt


def distinct(inv, dx, ncls):
    pairs = np.unique(inv.astype(np.int64) * 64 + dx)
    return np.bincount(pairs // 64, minlength=ncls)


def brute(levels, dx, cfgs):
    """All settings at once: per node one grouping, then every setting."""
    tops_all = [len(c) - 1 for c in levels]
    n = len(dx)
    passing = [dict() for _ in cfgs]
    for node in itertools.product(*[range(t + 1) for t in tops_all]):
        inv, cnt = node_classes(levels, node)
        dist = None
        for i, (k, l, sup, lim) in enumerate(cfgs):
            if any(node[q] > lim.get(q, 99) for q in range(len(node))):
                continue
            bad = cnt < k
            if l:
                if dist is None:
                    dist = distinct(inv, dx, len(cnt))
                bad = bad | (dist < l)
            s = int(cnt[bad].sum())
            if s <= int(np.floor(sup * n + 1e-9)):
                passing[i][node] = (s, int((~bad).sum()))
    out = []
    for p in passing:
        out.append({nd: v for nd, v in p.items() if not any(o != nd and all(a <= b for a, b in zip(o, nd)) for o in p)})
    return out


def cli(binary, gate, qi, k, l, sup, lim, names, extra_args=()):
    a = [binary, os.path.join(gate, "records.csv"), "--qi", qi, "--sensitive", "진단", "--id", "번호", "--k", str(k),
         "--suppress", str(sup), "--json"] + list(extra_args)
    if l:
        a += ["--l", str(l)]
    if lim:
        a += ["--max", ",".join(f"{names[q]}={v}" for q, v in lim.items())]
    p = subprocess.run(a, capture_output=True, text=True)
    if p.returncode not in (0, 1):
        sys.exit(f"kanon failed ({p.returncode}): {p.stderr}")
    return json.loads(p.stdout)


def run(binary, gate, qi, names, cfgs, extra_args=()):
    truth = json.load(open(os.path.join(gate, "truth.json"), encoding="utf-8"))
    # unreadable region texts, per kind, as the generator wrote them
    import csv
    texts = [r[3] for r in list(csv.reader(open(os.path.join(gate, "records.csv"), encoding="utf-8")))[1:]]
    for r, t in zip(truth["rows"], texts):
        if r["region"][0] < 0:
            r["raw"] = t
    levels, dx = levels_of(truth)
    want = brute(levels, dx, cfgs)
    fails = 0
    total = 0
    evaluated = []
    for (k, l, sup, lim), w in zip(cfgs, want):
        got = cli(binary, gate, qi, k, l, sup, lim, names, extra_args)
        have = {tuple(c["node"]): (c["suppressed"], c["classes"]) for c in got["search"]["candidates"]}
        total += len(w)
        evaluated.append((got["search"]["evaluated"], got["search"]["nodes"]))
        if have != w:
            fails += 1
            print(f"FAIL k={k} l={l} sup={sup} lim={lim}: kanon {sorted(have.items())[:6]} != brute {sorted(w.items())[:6]}")
        inv, cnt = node_classes(levels, [0] * len(levels))
        r = got["risk"]
        if (r["classes"], r["unique"], r["below_k_rows"]) != (len(cnt), int((cnt == 1).sum()), int(cnt[cnt < k].sum())):
            fails += 1
            print(f"FAIL risk k={k}: {r} != classes {len(cnt)}, unique {int((cnt == 1).sum())}, below k {int(cnt[cnt < k].sum())}")
    return fails, total, evaluated, len(dx)


def main():
    binary, gate = sys.argv[1], sys.argv[2]
    full = len(sys.argv) > 3 and sys.argv[3] == "full"
    names4 = ["나이", "성별", "주소", "진료일"]
    lim1 = {0: 2, 2: 1}  # 나이 up to 10세, 주소 up to 시도
    if full:
        cfgs = [(k, l, s, lim) for k in (2, 5, 10) for l in (None, 2, 3) for s in (0, 0.01, 0.05) for lim in ({}, lim1)]
    else:
        cfgs = [(2, None, 0.01, {}), (5, None, 0, {}), (5, None, 0.01, {}), (10, None, 0.05, {}), (5, 2, 0.01, {}), (5, 3, 0.05, {}),
                (10, 2, 0, {}), (2, 3, 0.01, {}), (5, None, 0.01, lim1), (5, 2, 0.01, lim1), (10, 3, 0.05, lim1), (2, None, 0, lim1)]
    fails, total, ev, n = run(binary, gate, QI4, names4, cfgs)
    spent = ", ".join(f"{e}" for e, _ in ev[:6])
    print(f"kanon oracle: 4 quasi-identifiers, {n:,} people, {len(cfgs)} settings (k, l, suppression, column limits): "
          f"{total} minimal nodes, each with its suppressed rows and classes, = brute force over all {ev[0][1]} nodes "
          f"(kanon counted {spent}, ... nodes)")
    names8 = names4 + ["직업", "학력", "혼인", "우편번호"]
    cfg8 = [(5, None, 0.01, {}), (5, 2, 0.01, {})] + ([(2, None, 0, {}), (10, 3, 0.05, {})] if full else [])
    f8, t8, ev8, n8 = run(binary, os.path.join(gate, "extra"), QI8, names8, cfg8,
                          ["--map", "학력=" + os.path.join(gate, "extra", "edu_map.csv")])
    print(f"kanon oracle: 8 quasi-identifiers, {n8:,} people, {len(cfg8)} settings: {t8} minimal nodes = brute force over all "
          f"{ev8[0][1]:,} nodes (kanon counted {', '.join(str(e) for e, _ in ev8)})")
    if fails + f8:
        sys.exit(f"kanon oracle: {fails + f8} failures")


if __name__ == "__main__":
    main()
