#!/usr/bin/env python3
"""Check a downloaded result workbook with openpyxl, from the input tables alone.

  python3 -I research/panelassign/check_result.py panel RESULT.xlsx CASE_DIR EXPECTED.json KEY
  python3 -I research/panelassign/check_result.py slots RESULT.xlsx CASE_DIR EXPECTED.json

panel (a p35-* case): every applicant has `per` different reviewers, none of the same 소속,
none listed in 제척.xlsx, no reviewer over the even quota; the score total recomputed here
(3 main field, 2 other field, 1 neighbouring field from 이웃분야.xlsx) equals the P35 flow
optimum in expected.json, and no assignment scores 0.

slots (the slots-checkbox case): every assigned time is one the person ticked in 신청.csv,
no time over its 정원 in 시간.xlsx, and the number without a time equals the P31 flow.
"""
import csv, json, pathlib, sys

import openpyxl


def sheet_rows(path, name=None):
    wb = openpyxl.load_workbook(path, read_only=True, data_only=True)
    ws = wb[name] if name else wb.worksheets[0]
    return [["" if c is None else str(c) for c in r] for r in ws.iter_rows(values_only=True)]


def fail(msg):
    print("check_result: FAIL", msg)
    sys.exit(1)


def panel(result, case, exp, key):
    e = exp["p35"][key]
    per, cap = e["per"], e["cap"]
    apps = sheet_rows(case / "지원자.xlsx")[1:]
    org = {r[0]: r[1] for r in apps}
    field = {r[0]: r[2] for r in apps}
    revs = sheet_rows(case / "위원.xlsx")[1:]
    rorg = {r[0]: r[1] for r in revs}
    rfields = {r[0]: [f for f in r[2:5] if f] for r in revs}
    declared = {(r[0], r[1]) for r in sheet_rows(case / "제척.xlsx")[1:]}
    ring = [tuple(r[:2]) for r in sheet_rows(case / "이웃분야.xlsx")[1:]]
    near = lambda a, b: (a, b) in ring or (b, a) in ring
    rows = sheet_rows(result, "지원자별 위원")
    head = rows[0]
    cols = [head.index(f"위원{k}") for k in range(1, per + 1)]
    load, total, zero, seen = {}, 0, 0, 0
    for r in rows[1:]:
        a = r[0]
        if a not in org:
            fail(f"unknown applicant {a}")
        seen += 1
        panel = [r[c] for c in cols if r[c]]
        if len(panel) != per or len(set(panel)) != per:
            fail(f"{a}: panel {panel}")
        for v in panel:
            if rorg[v] == org[a]:
                fail(f"{a}: {v} of the same 소속")
            if (a, v) in declared:
                fail(f"{a}: {v} is listed in 제척")
            load[v] = load.get(v, 0) + 1
            f, rf = field[a], rfields[v]
            s = 3 if rf[0] == f else 2 if f in rf else 1 if any(near(f, g) for g in rf) else 0
            total += s
            zero += s == 0
    if seen != len(org):
        fail(f"{seen} applicants in the result, {len(org)} in the input")
    if max(load.values()) > cap:
        fail(f"a reviewer has {max(load.values())} > quota {cap}")
    if total != e["optimum"]["score_sum"] or zero != e["optimum"]["zero"]:
        fail(f"score total {total} (P35 flow {e['optimum']['score_sum']}), score 0: {zero}")
    print(f"check_result: panel p35-{key} ok: {seen} applicants x {per} different reviewers, no same 소속, "
          f"none of {len(declared)} listed pairs, loads {min(load.values())}-{max(load.values())} <= {cap}, "
          f"score total {total} = P35 flow, score 0: {zero}")


def slots(result, case, exp):
    e = exp["slots_checkbox"]
    with open(case / "신청.csv", encoding="utf-8-sig", newline="") as f:
        req = list(csv.reader(f))[1:]
    ticked = {r[1]: set(x.strip() for x in r[2].split(", ")) for r in req}
    cap = {r[0]: int(r[1]) for r in sheet_rows(case / "시간.xlsx")[1:]}
    rows = sheet_rows(result, "개인별")[1:]
    used, none = {}, 0
    for r in rows:
        name, slot = r[0], r[1]
        if not slot:
            none += 1
            continue
        if slot not in ticked[name]:
            fail(f"{name}: {slot} was not ticked")
        used[slot] = used.get(slot, 0) + 1
        if used[slot] > cap[slot]:
            fail(f"{slot} over its 정원")
    if len(rows) != len(ticked) or none != e["unassigned"]:
        fail(f"{none} without a time (P31 flow {e['unassigned']}), {len(rows)} rows")
    print(f"check_result: slots ok: {len(rows)} people, every time one they ticked, no time over 정원, "
          f"{none} without a time = P31 flow")


def main():
    kind, result, case, exp = sys.argv[1], pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]), json.load(open(sys.argv[4], encoding="utf-8"))
    if kind == "panel":
        panel(result, case, exp, sys.argv[5])
    else:
        slots(result, case, exp)


if __name__ == "__main__":
    main()
