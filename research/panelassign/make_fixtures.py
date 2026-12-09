#!/usr/bin/env python3
"""Write the panelassign test cases and their expected values (made once, committed).

  python3 -I research/panelassign/make_fixtures.py

The expected values come from the 11th-round probes, run here as oracles:
- research/nondev/probes11/p35_panel.py: the panel instances (P35 generator, seed 7, the
  three sizes it reports), their minimum-cost-flow optimum and the front-to-back greedy;
- research/nondev/probes10/p31_alloc.py: the time-slot optimum (P31 flow) for 1~3지망
  answers (both policies) and for checkbox answers (every listed time equally good).

Files (crates/panelassign/tests/data/):
- p35-120, p35-400, p35-1000: 지원자.xlsx (수험번호, 소속, 분야), 위원.xlsx (이름, 소속,
  분야1..3, 정원 blank = even), 제척.xlsx (the probe's 2% declared relations; the same
  소속 exclusions the app finds itself), 이웃분야.xlsx (the probe's ring of 8 fields).
- unsolvable: a small CSV case where applicant B03 has only 2 reviewers left after
  exclusions (2 of the same 소속, 1 listed), r = 3; the reviewers file is in CP949.
- slots-checkbox: 60 Google Forms answers (타임스탬프, 이름, "가능한 상담 시간을 모두
  고르세요" with every suitable time in one cell) and 40 times of capacity 1 (.xlsx).
- slots-ranked: 60 answers with 1~3지망 (.xlsx) over 20 times (CSV) from the P31 generator.
- expected.json: what the oracles say for each case.
"""
import importlib.util, json, os, pathlib, random, sys, tempfile

import openpyxl

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "crates" / "panelassign" / "tests" / "data"


def load(path, name):
    argv = sys.argv
    sys.argv = ["x", "/nonexistent/satkit", tempfile.mkdtemp()]
    try:
        spec = importlib.util.spec_from_file_location(name, path)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
    finally:
        sys.argv = argv
    return mod


p35 = load(ROOT / "research/nondev/probes11/p35_panel.py", "p35")
p31 = load(ROOT / "research/nondev/probes10/p31_alloc.py", "p31")

FIELDS = ["국어", "영어", "수학", "사회", "과학", "음악", "미술", "체육"]  # a ring: 국어~영어~...~체육~국어
ORGS = ["가람고", "나래고", "다솜고", "라온고", "마루고", "바다고", "새솔고", "아라고", "자람고", "하늘고"]
SUR = "김이박최정강조윤장임한오서신권황안송류홍"
GIVEN = ["민준", "서연", "도윤", "지우", "하준", "서윤", "은우", "지호", "예준", "수아", "시우", "하은", "주원", "채원", "유준", "지아"]


def raw(I, J, r, seed, fields=8, orgs=10):
    """p35_panel.inst, keeping the fields and organisations it draws (same random calls)."""
    R = random.Random(seed)
    itf = [R.randrange(fields) for _ in range(I)]
    ito = [R.randrange(orgs) for _ in range(I)]
    rvf = [R.sample(range(fields), R.choice([1, 2, 2, 3])) for _ in range(J)]
    rvo = [R.randrange(orgs) for _ in range(J)]
    declared = set()
    for i in range(I):
        for j in range(J):
            # `ito[i] == rvo[j] or R.random() < .02`: the draw happens only across organisations
            if ito[i] != rvo[j] and R.random() < .02:
                declared.add((i, j))
    return itf, ito, rvf, rvo, declared


def names(J):
    out = []
    for k in range(J):
        out.append(SUR[k % len(SUR)] + GIVEN[(k // len(SUR) + k) % len(GIVEN)])
    assert len(set(out)) == J
    return out


def xlsx(path, rows, sheet="Sheet1"):
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = sheet
    for r in rows:
        ws.append(r)
    wb.save(path)


def panel_case(I, J, r):
    seed = 7
    score, conflict, cap = p35.inst(I, J, r, seed)
    itf, ito, rvf, rvo, declared = raw(I, J, r, seed)
    # the tables say the same as the probe
    same = {(i, j) for i in range(I) for j in range(J) if ito[i] == rvo[j]}
    assert same | declared == conflict, "generator drifted from p35_panel.inst"
    d = OUT / f"p35-{I}"
    d.mkdir(parents=True, exist_ok=True)
    ids = [f"A{i + 1:04d}" for i in range(I)]
    rv = names(J)
    xlsx(d / "지원자.xlsx", [["수험번호", "소속", "분야"]] + [[ids[i], ORGS[ito[i]], FIELDS[itf[i]]] for i in range(I)], "지원자")
    xlsx(d / "위원.xlsx", [["이름", "소속", "분야1", "분야2", "분야3", "정원"]]
         + [[rv[j], ORGS[rvo[j]]] + [FIELDS[f] for f in rvf[j]] + [None] * (3 - len(rvf[j])) + [None] for j in range(J)], "위원")
    xlsx(d / "제척.xlsx", [["지원자 번호", "위원 이름", "사유"]] + [[ids[i], rv[j], "신고한 관계"] for i, j in sorted(declared)], "제척")
    xlsx(d / "이웃분야.xlsx", [["분야", "이웃 분야"]] + [[FIELDS[k], FIELDS[(k + 1) % 8]] for k in range(8)], "이웃")
    asg, full = p35.mcf(score, conflict, cap, r)
    best = p35.report(score, asg, r)
    greedy = p35.report(score, p35.greedy(score, conflict, cap, r), r)
    loads = [sum(j in a for a in asg) for j in range(J)]
    return {
        "applicants": I, "reviewers": J, "per": r, "cap": cap[0], "excluded_pairs": len(conflict), "declared": len(declared),
        "optimum": dict(zip(["missing", "zero", "score_sum", "three"], best)),
        "greedy": dict(zip(["missing", "zero", "score_sum", "three"], greedy)),
        "p35_loads": [min(loads), max(loads)],
    }


def unsolvable():
    d = OUT / "unsolvable"
    d.mkdir(parents=True, exist_ok=True)
    apps = [("B01", "가람고", "국어"), ("B02", "나래고", "수학"), ("B03", "다솜고", "영어"), ("B04", "라온고", "과학"),
            ("B05", "가람고", "사회"), ("B06", "나래고", "국어"), ("B07", "라온고", "영어"), ("B08", "다솜고", "수학")]
    revs = [("김민준", "다솜고", "영어", "", 6), ("이서연", "다솜고", "국어", "영어", 6), ("박지호", "가람고", "수학", "", 6),
            ("최유나", "나래고", "영어", "사회", 6), ("정도윤", "마루고", "과학", "수학", 6)]
    (d / "지원자.csv").write_text("번호,소속,분야\n" + "".join(f"{a},{b},{c}\n" for a, b, c in apps), encoding="utf-8")
    (d / "위원.csv").write_bytes(("이름,소속,분야1,분야2,정원\r\n" + "".join(f"{a},{b},{c},{e},{f}\r\n" for a, b, c, e, f in revs)).encode("cp949"))
    (d / "제척.csv").write_text("지원자,위원\nB03,최유나\n", encoding="utf-8")
    # B03 (다솜고): 김민준, 이서연 same 소속, 최유나 listed -> 박지호, 정도윤 left: 2 < 3
    return {"per": 3, "unfilled": [{"id": "B03", "missing": 1, "same_org": 2, "declared": 1, "eligible": 2}]}


TIMES = [f"11월 {d}일({w}) {h}" for d, w in ((20, "목"), (21, "금"), (24, "월"), (25, "화"))
         for h in ("오후 1:00", "오후 1:30", "오후 2:00", "오후 2:30", "오후 3:00", "오후 3:30", "오후 4:00", "오후 4:30", "오후 5:00", "오후 5:30")]


def slots_checkbox():
    d = OUT / "slots-checkbox"
    d.mkdir(parents=True, exist_ok=True)
    R = random.Random(31)
    n, m = 60, 40
    pop = [1 / (k % 10 + 1) ** .8 * (1.4 if k < 10 else 1.0) for k in range(m)]
    prefs = []
    for _ in range(n):
        c = []
        want = R.choice([1, 2, 2, 3, 3, 4])
        while len(c) < want:
            x = R.choices(range(m), weights=pop)[0]
            if x not in c:
                c.append(x)
        prefs.append(c)
    people = [SUR[k % len(SUR)] + GIVEN[(k * 7) % len(GIVEN)] + ("" if k < 40 else str(k)) for k in range(n)]
    lines = ['타임스탬프,이름,"가능한 상담 시간을 모두 고르세요"']
    for k in range(n):
        cell = ", ".join(TIMES[x] for x in sorted(prefs[k]))  # Google Forms lists ticks in option order
        lines.append(f"2026/11/{10 + k % 5} 오후 {1 + k % 9}:{k % 60:02d}:00 GMT+9,{people[k]},\"{cell}\"")
    (d / "신청.csv").write_text("\r\n".join(lines) + "\r\n", encoding="utf-8-sig")
    xlsx(d / "시간.xlsx", [["시간", "정원"]] + [[t, 1] for t in TIMES], "시간")
    # P31 flow with every listed time equally good (one cost per rank position, all zero)
    p31.costs = lambda n_: ([0] * m, 1)
    asg, total = p31.mcf([sorted(p) for p in prefs], [1] * m)
    left = [1] * m
    fc = 0
    for p in prefs:
        s = next((x for x in sorted(p) if left[x] > 0), None)
        if s is None:
            fc += 1
        else:
            left[s] -= 1
    return {"people": n, "times": m, "unassigned": sum(a is None for a in asg), "first_come_unassigned": fc}


def slots_ranked():
    d = OUT / "slots-ranked"
    d.mkdir(parents=True, exist_ok=True)
    n, m = 60, 20
    prefs, cap = p31.inst(n, m, 5, tight=0.9)
    people = [SUR[(k * 3) % len(SUR)] + GIVEN[k % len(GIVEN)] + str(k + 1) for k in range(n)]
    times = TIMES[:m]
    xlsx(d / "신청.xlsx", [["이름", "1지망", "2지망", "3지망"]] + [[people[k]] + [times[x] for x in prefs[k]] for k in range(n)], "신청")
    (d / "시간.csv").write_text("시간,정원\n" + "".join(f"{times[k]},{cap[k]}\n" for k in range(m)), encoding="utf-8")
    out = {"people": n, "times": m}
    for policy, key in (("미배정 최소", "min-unassigned"), ("1지망 최대", "rank-maximal")):
        p31.POLICY = policy
        p31.costs = COSTS31
        asg, _ = p31.mcf(prefs, cap)
        r = p31.score(prefs, asg)
        out[key] = {"by_rank": r[:3], "unassigned": r[3]}
    return out


COSTS31 = p31.costs


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    exp = {"p35": {}, "note": "made by research/panelassign/make_fixtures.py from p35_panel.py and p31_alloc.py"}
    for I, J, r in ((120, 24, 3), (400, 40, 3), (1000, 60, 2)):
        exp["p35"][str(I)] = panel_case(I, J, r)
        print(f"p35-{I}:", exp["p35"][str(I)])
    exp["unsolvable"] = unsolvable()
    exp["slots_ranked"] = slots_ranked()
    print("slots-ranked:", exp["slots_ranked"])
    exp["slots_checkbox"] = slots_checkbox()
    print("slots-checkbox:", exp["slots_checkbox"])
    (OUT / "expected.json").write_text(json.dumps(exp, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
