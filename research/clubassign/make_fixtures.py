#!/usr/bin/env python3
"""Write the clubassign test cases and their expected values (made once, committed).

  python3 -I research/clubassign/make_fixtures.py

The numbers come from oracles that share no code with the engine:
- research/nondev/probes10/p31_alloc.py (10th-round probe P31), loaded as a module: its
  generator `inst(600, 25, 99)` (the 600-student, 25-club case it reports) and its
  minimum-cost flow for both policies (`미배정 최소`, `1지망 최대`);
- `flow` below: the same successive-shortest-path flow, written out again with priority
  groups (grades), fixed places and last year's clubs, for the conditions case.

Files (crates/clubassign/tests/data/):
- p31-600: the P31 instance as three surveys, each with spelling slips (`코딩 반`,
  `로봇 공학부`, decomposed Hangul in the Excel file):
  희망-구글.csv  Google Forms export, UTF-8 with BOM, answers in arrival order (타임스탬프,
                 이메일 주소, 학번, 이름, grid question `희망 동아리를 순서대로 골라 주세요 [1지망]`..);
  희망.xlsx      a teacher's list in student-number order (학번 as numbers, 이름, 1지망..3지망);
  희망-cp949.csv Excel's "CSV" save (CP949, CR LF): 학년, 반, 번호, 이름, 1지망..3지망;
  정원.csv       동아리, 정원 (P31's capacities).
- cond-120: 120 students in grades 1~3 over 8 clubs, one student who answered twice
  (the later answer counts), 고정.csv (four 축구부 players), 작년.xlsx (last year's clubs
  of the 2nd and 3rd grade), 정원.xlsx; priority 3학년 → 2학년 → 1학년.
- expected.json: per case and policy, the counts the oracles give.
"""
import csv, importlib.util, io, json, pathlib, random, sys, tempfile, unicodedata
from heapq import heappop, heappush

import openpyxl

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "crates" / "clubassign" / "tests" / "data"

CLUBS = ["코딩반", "댄스부", "밴드부", "축구부", "로봇공학부", "농구부", "영상제작반", "요리반", "보드게임반", "배드민턴부",
         "사진반", "웹툰반", "방송부", "과학실험반", "독서토론반", "영어회화반", "미술반", "연극반", "합창반", "수학탐구반",
         "천문반", "환경동아리", "신문반", "탁구부", "창업동아리"]
SUR = "김이박최정강조윤장임한오서신권황안송류홍전고문양손배백허유남심노하곽성차주우구민"
GIVEN = ["민준", "서연", "도윤", "지우", "하준", "서윤", "은우", "지호", "예준", "수아", "시우", "하은", "주원", "채원",
         "유준", "지아", "준서", "다은", "건우", "예린", "현우", "소율", "지환", "윤서", "선우", "가은", "연우", "민서"]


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


p31 = load(ROOT / "research/nondev/probes10/p31_alloc.py", "p31")


def counts(prefs, asg, k=3):
    r = [0] * (k + 1)
    for p, a in zip(prefs, asg):
        r[p.index(a) if a is not None else k] += 1
    return r[:k], r[k]


def p31_optimum(prefs, cap, policy):
    p31.POLICY = policy
    asg, _ = p31.mcf(prefs, cap)
    return counts(prefs, asg)


def flow(prefs, cap, policy, tier=None, fixed=None, forbid=frozenset()):
    """Lexicographic optimum by min-cost flow: tiers (0 first), then the policy within each.
    Returns (by_rank, unassigned, fixed count, per-student assignment)."""
    n, m = len(prefs), len(cap)
    k = max((len(p) for p in prefs), default=1)
    tier = tier or [0] * n
    fixed = fixed or {}
    T = max(tier) + 1
    B = n + 1
    left = cap[:]
    for i, j in fixed.items():
        left[j] -= 1

    def miss(r):  # rank r (0-based, k = unassigned): levels missed
        if policy == "미배정 최소":
            return (B ** k if r == k else 0) + sum(B ** (k - q) for q in range(1, k) if r >= q)
        return sum(B ** (k - q) for q in range(1, k + 1) if r >= q)

    def cost(i, r):
        return miss(r) * B ** ((k + 1) * (T - 1 - tier[i]))

    S, Tn = n + m, n + m + 1
    G = [[] for _ in range(n + m + 2)]

    def add(a, b, cp, w):
        G[a].append([b, cp, w, len(G[b])])
        G[b].append([a, 0, -w, len(G[a]) - 1])

    for i in range(n):
        if i in fixed:
            continue
        add(S, i, 1, 0)
        add(i, Tn, 1, cost(i, k))
        for r, j in enumerate(prefs[i]):
            if (i, j) not in forbid:
                add(i, n + j, 1, cost(i, r))
    for j in range(m):
        add(n + j, Tn, max(left[j], 0), 0)
    pot = [0] * len(G)
    for _ in range(n - len(fixed)):
        dist = [None] * len(G)
        prev = [None] * len(G)
        dist[S] = 0
        pq = [(0, S)]
        while pq:
            d, u = heappop(pq)
            if d > dist[u]:
                continue
            for e_i, (v, cp, w, _) in enumerate(G[u]):
                if cp <= 0:
                    continue
                nd = d + w + pot[u] - pot[v]
                if dist[v] is None or nd < dist[v]:
                    dist[v] = nd
                    prev[v] = (u, e_i)
                    heappush(pq, (nd, v))
        for v in range(len(G)):
            if dist[v] is not None:
                pot[v] += dist[v]
        v = Tn
        while v != S:
            u, e_i = prev[v]
            e = G[u][e_i]
            e[1] -= 1
            G[v][e[3]][1] += 1
            v = u
    asg = [None] * n
    for i in range(n):
        if i in fixed:
            asg[i] = fixed[i]
            continue
        for v, cp, w, _ in G[i]:
            if n <= v < n + m and cp == 0 and w >= 0:
                asg[i] = v - n
    by = [0] * k
    un = 0
    for i in range(n):
        if i in fixed:
            continue
        if asg[i] is None:
            un += 1
        else:
            by[prefs[i].index(asg[i])] += 1
    return by, un, len(fixed), asg


def people(n, R):
    out = []
    for i in range(n):
        g, c, num = 1 + i * 3 // n, 1 + (i % (n // 3)) // 25, 1 + i % 25
        out.append((g, c, num, f"{g}{c:02}{num:02}", R.choice(SUR) + R.choice(GIVEN)))
    return out


def slip(name, R, nfd=False):
    """A spelling a person might type for `name`."""
    ways = [name[:-1] + " " + name[-1]]
    if len(name) >= 5:
        ways.append(name[:2] + " " + name[2:])
    if nfd:
        ways.append(unicodedata.normalize("NFD", name))
    return R.choice(ways)


def choices_text(prefs, R, rate, nfd=False):
    return [[slip(CLUBS[c], R, nfd) if R.random() < rate else CLUBS[c] for c in p] for p in prefs]


def write_csv(path, rows, encoding, bom=False):
    buf = io.StringIO()
    csv.writer(buf, lineterminator="\r\n").writerows(rows)
    data = buf.getvalue().encode(encoding)
    path.write_bytes((b"\xef\xbb\xbf" if bom else b"") + data)


def xlsx(path, rows, sheet="Sheet1"):
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = sheet
    for r in rows:
        ws.append(r)
    wb.save(path)


def p31_case(exp):
    prefs, cap = p31.inst(600, 25, 99, 1.0)
    d = OUT / "p31-600"
    d.mkdir(parents=True, exist_ok=True)
    R = random.Random(2026)
    who = people(600, R)
    # Google Forms: arrival order, timestamps, grid question by rank
    order = list(range(600))
    R.shuffle(order)
    q = "희망 동아리를 순서대로 골라 주세요"
    rows = [["타임스탬프", "이메일 주소", "학번", "이름", f"{q} [1지망]", f"{q} [2지망]", f"{q} [3지망]"]]
    text = choices_text(prefs, R, 0.05)
    for t, i in enumerate(order):
        mm, ss = divmod(t * 37, 60)
        hh, mm = divmod(mm, 60)
        stamp = f"2026. 3. {5 + hh // 10}. 오후 {1 + hh % 10}:{mm:02}:{ss:02}"
        rows.append([stamp, f"s{who[i][3]}@school.example", who[i][3], who[i][4]] + text[i])
    write_csv(d / "희망-구글.csv", rows, "utf-8", bom=True)
    # a teacher's Excel list: student-number order, numbers as numbers, NFD slips too
    text = choices_text(prefs, R, 0.05, nfd=True)
    xlsx(d / "희망.xlsx", [["학번", "이름", "1지망", "2지망", "3지망"]] + [[int(who[i][3]), who[i][4]] + text[i] for i in range(600)], "희망 조사")
    # Excel's CSV save: CP949, 학년 / 반 / 번호 instead of 학번
    text = choices_text(prefs, R, 0.05)
    write_csv(d / "희망-cp949.csv", [["학년", "반", "번호", "이름", "1지망", "2지망", "3지망"]] +
              [[who[i][0], who[i][1], who[i][2], who[i][4]] + text[i] for i in range(600)], "cp949")
    write_csv(d / "정원.csv", [["동아리", "정원"]] + [[CLUBS[j], cap[j]] for j in range(25)], "utf-8")
    e = {"students": 600, "clubs": 25, "seats": sum(cap), "spelling_groups": None}
    for policy, key in (("미배정 최소", "min-unassigned"), ("1지망 최대", "rank-maximal")):
        by, un = p31_optimum(prefs, cap, policy)
        by2, un2, _, _ = flow(prefs, cap, policy)
        assert (by, un) == (by2, un2), (policy, by, un, by2, un2)
        e[key] = {"by_rank": by, "unassigned": un}
    # per student, the club names (for the checker): student number -> [choices]
    e["first_counts"] = {CLUBS[j]: sum(1 for p in prefs if p[0] == j) for j in range(25)}
    exp["p31-600"] = e
    (d / "choices.json").write_text(json.dumps({who[i][3]: [CLUBS[c] for c in prefs[i]] for i in range(600)}, ensure_ascii=False, sort_keys=True) + "\n", encoding="utf-8")


def cond_case(exp):
    R = random.Random(120)
    clubs = CLUBS[:8]
    n, m = 120, 8
    pop = [1 / (k + 1) ** 0.8 for k in range(m)]
    prefs = []
    for _ in range(n):
        c = []
        while len(c) < 3:
            x = R.choices(range(m), weights=pop)[0]
            if x not in c:
                c.append(x)
        prefs.append(c)
    cap = [14, 16, 16, 14, 16, 16, 14, 14]  # 120 seats
    who = people(n, R)
    grade = [w[0] for w in who]
    # four 축구부 players fixed (whatever they asked for)
    fixed = {i: 3 for i in (5, 47, 88, 101)}
    # last year's clubs for grades 2 and 3: their club of last year is often this year's 1st choice
    last = {}
    for i in range(n):
        if grade[i] >= 2:
            last[i] = prefs[i][0] if R.random() < 0.3 else R.randrange(m)
    forbid = frozenset((i, j) for i, j in last.items() if i not in fixed)
    tier = [{3: 0, 2: 1, 1: 2}[g] for g in grade]
    d = OUT / "cond-120"
    d.mkdir(parents=True, exist_ok=True)
    rows = [["학번", "이름", "학년", "1지망", "2지망", "3지망"]]
    for i in range(n):
        rows.append([who[i][3], who[i][4], who[i][0]] + [clubs[c] for c in prefs[i]])
    # student 7 answered twice: the first answer (a different list) comes earlier and is dropped
    first = [who[7][3], who[7][4], who[7][0]] + [clubs[c] for c in reversed(prefs[7])]
    rows.insert(3, first)
    xlsx(d / "희망.xlsx", rows, "희망")
    xlsx(d / "정원.xlsx", [["동아리", "정원"]] + [[clubs[j], cap[j]] for j in range(m)], "정원")
    write_csv(d / "고정.csv", [["학번", "이름", "동아리"]] + [[who[i][3], who[i][4], clubs[j]] for i, j in sorted(fixed.items())], "utf-8")
    xlsx(d / "작년.xlsx", [["학번", "이름", "동아리"]] + [[who[i][3], who[i][4], clubs[j]] for i, j in sorted(last.items())], "작년 명단")
    e = {"students": n, "clubs": m, "seats": sum(cap), "fixed": len(fixed), "forbid": len(forbid), "priority": [3, 2, 1]}
    for policy, key in (("미배정 최소", "min-unassigned"), ("1지망 최대", "rank-maximal")):
        by, un, fx, asg = flow(prefs, cap, policy, tier, fixed, forbid)
        per = {}
        for g in (3, 2, 1):
            idx = [i for i in range(n) if grade[i] == g and i not in fixed]
            b = [0, 0, 0]
            u = 0
            for i in idx:
                if asg[i] is None:
                    u += 1
                else:
                    b[prefs[i].index(asg[i])] += 1
            per[str(g)] = {"by_rank": b, "unassigned": u}
        e[key] = {"by_rank": by, "unassigned": un, "fixed": fx, "by_grade": per}
    exp["cond-120"] = e
    (d / "choices.json").write_text(json.dumps({who[i][3]: [clubs[c] for c in prefs[i]] for i in range(n)}, ensure_ascii=False, sort_keys=True) + "\n", encoding="utf-8")


def main():
    exp = {}
    p31_case(exp)
    cond_case(exp)
    (OUT / "expected.json").write_text(json.dumps(exp, ensure_ascii=False, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    for case, e in exp.items():
        print(case, {k: v for k, v in e.items() if k in ("min-unassigned", "rank-maximal")})


if __name__ == "__main__":
    main()
