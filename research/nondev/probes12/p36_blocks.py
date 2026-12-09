# P36: 고교학점제 선택과목. 한 학년 280명이 선택군별로 7과목을 고른 합성 수강신청(공통 3과목은 시험에만)에서
# (A) 지필고사 시간표: 같은 학생의 시험은 같은 교시에 둘 수 없고, 학생마다 하루 L과목 이하. D일 × 하루 P교시에 놓을 수 있는가.
#     흔한 방식(큰 과목부터 첫 빈 교시, 교시 순서대로 날짜 채움), 지역 탐색, satkit SAT. 불가능이면 DRAT 증명을 satkit check로 검사하고,
#     기간을 못 늘릴 때를 위해 하루 상한을 넘는 (학생, 날) 수를 MaxSAT로 줄임. 모든 답은 day_overload로 따로 검산
# (B) 선택 블록 편성: 블록 B개에 분반을 놓아 학생마다 고른 과목을 서로 다른 블록에서 들을 수 있게. 과목째로 한 블록(흔한 방식) vs
#     분반을 블록에 나눠 놓고 지역 탐색. 학생별 가능 여부는 이분 매칭(쿤), 분반 정원은 학생별 매칭을 덜 찬 분반부터 채워 확인
# 실행: python3 -I p36_blocks.py <satkit 실행 파일> <작업 폴더>   (PART=A 또는 B로 한쪽만, MAXSAT_SECS=60 기본, 전체 약 8분)
import sys, os, random, time, subprocess, itertools
KSAT = sys.argv[1]; WORK = sys.argv[2]; os.makedirs(WORK, exist_ok=True); R = random.Random(36)
SOC = ["한국지리", "세계지리", "세계사", "동아시아사", "경제", "정치와법", "사회문화", "윤리와사상"]; SCI = ["물리학", "화학", "생명과학", "지구과학", "물리학Ⅱ", "화학Ⅱ"]
MATH = ["미적분", "확률과통계", "기하"]; LANG = ["일본어", "중국어", "독일어", "한문"]; ART = ["음악연주", "미술창작", "체육탐구"]
CAREER = ["심리학", "논리학", "생활과과학", "인공지능기초", "보건", "환경", "진로영어", "실용경제", "고전읽기", "융합과학탐구"]
COURSES = SOC + SCI + MATH + LANG + ART + CAREER
def students(n):
    out = []
    for _ in range(n):
        nat = R.random() < .55; s = set()  # 한 학기 선택 7과목: 탐구 3(계열), 수학 1, 제2외국어·한문 1, 예술·체육 1, 진로 1
        pick = lambda L, k, w: R.sample(L, k) if w is None else [L[i] for i in sorted(set(R.choices(range(len(L)), weights=w, k=k * 3)))][:k]
        s |= set(R.sample(SCI[:4], 2) + R.sample(SCI[4:], 1) if nat else R.sample(SOC, 3))
        s |= {R.choice(["미적분", "기하"]) if nat else "확률과통계"}
        s |= {R.choices(LANG, weights=[4, 4, 1, 2])[0]}; s |= {R.choice(ART)}; s |= {R.choices(CAREER, weights=[5, 2, 3, 6, 2, 2, 4, 3, 1, 2])[0]}
        out.append(sorted(COURSES.index(c) for c in s))
    return out
def graph(st):
    C = len(COURSES); adj = [set() for _ in range(C)]; enr = [0] * C
    for s in st:
        for c in s: enr[c] += 1
        for a, b in itertools.combinations(s, 2): adj[a].add(b); adj[b].add(a)
    return adj, enr
def first_fit(adj, enr):  # 흔한 방식: 수강생 많은 과목부터, 겹치는 과목이 없는 첫 칸에
    col = {}
    for c in sorted(range(len(adj)), key=lambda c: -enr[c]):
        if enr[c] == 0: continue
        k = 0
        while any(col.get(d) == k for d in adj[c]): k += 1
        col[c] = k
    return col
def dsatur(adj, enr):
    col = {}; todo = {c for c in range(len(adj)) if enr[c]}
    while todo:
        c = max(todo, key=lambda c: (len({col[d] for d in adj[c] if d in col}), len(adj[c]), enr[c])); k = 0
        while any(col.get(d) == k for d in adj[c]): k += 1
        col[c] = k; todo.remove(c)
    return col
def sat_colorable(adj, enr, k, proof=None):  # 과목 × 칸 변수, 과목마다 칸 하나 이상, 겹치는 과목은 같은 칸 불가, 대칭 깨기(가장 큰 무리 고정은 생략, 첫 과목만 칸 0)
    cs = [c for c in range(len(adj)) if enr[c]]; v = {(c, j): i + 1 for i, (c, j) in enumerate(itertools.product(cs, range(k)))}; cl = []
    for c in cs: cl.append([v[c, j] for j in range(k)])
    for c in cs:
        for d in adj[c]:
            if c < d:
                for j in range(k): cl.append([-v[c, j], -v[d, j]])
    clique = clique_greedy(adj, enr)  # 서로 다 겹치는 과목 묶음은 칸을 미리 정해 대칭을 깬다
    for j, c in enumerate(clique[:k]): cl.append([v[c, j]])
    p = f"{WORK}/col{k}.cnf"
    with open(p, "w") as f:
        f.write(f"p cnf {len(v)} {len(cl)}\n" + "".join(" ".join(map(str, x)) + " 0\n" for x in cl))
    args = [KSAT, "solve", "--time", "60"] + (["--proof", proof] if proof else []) + [p]
    r = subprocess.run(args, capture_output=True, text=True); return r.returncode, p
def clique_greedy(adj, enr):
    best = []
    for s in sorted(range(len(adj)), key=lambda c: -len(adj[c]))[:10]:
        q = [s]
        for c in sorted(adj[s], key=lambda c: -len(adj[c])):
            if all(c in adj[d] for d in q): q.append(c)
        best = max(best, q, key=len)
    return best
def match(courses, blocks_of):  # 학생 한 명: 고른 과목을 서로 다른 블록에 (쿤 알고리즘)
    owner = {}
    def aug(c, seen):
        for b in blocks_of[c]:
            if b in seen: continue
            seen.add(b)
            if b not in owner or aug(owner[b], seen): owner[b] = c; return True
        return False
    return sum(aug(c, set()) for c in courses) == len(courses)
def bad_students(st, place):  # place: 과목 → 분반 블록 목록
    blocks_of = {c: set(place[c]) for c in place}; return sum(not match(s, blocks_of) for s in st)
def course_level(st, adj, enr, B):  # 흔한 방식: 과목을 통째로 블록 B개에 색칠(겹치는 학생 수가 적은 블록으로), 분반은 같은 블록 안에
    w = {}
    for s in st:
        for a, b in itertools.combinations(s, 2): w[a, b] = w.get((a, b), 0) + 1; w[b, a] = w.get((b, a), 0) + 1
    col = {}
    for c in sorted(range(len(adj)), key=lambda c: -enr[c]):
        col[c] = min(range(B), key=lambda j: sum(w.get((c, d), 0) for d in col if col[d] == j))
    return {c: [col[c]] * sec(enr[c]) for c in col}
def sec(n, cap=28): return max(1, -(-n // cap))
def score(st, place, cap=28):  # (못 듣는 학생, 정원 넘는 자리): 둘 다 0이어야 실제로 쓸 수 있는 블록표
    over, _ = seat_check(st, place, cap); return bad_students(st, place), over
def local_search(st, place, B, iters, seed, cap=True):  # 분반 하나를 다른 블록으로 옮겨 (못 듣는 학생 × 100 + 정원 초과)가 줄면 받아들임(같으면 반반)
    Rl = random.Random(seed); f = (lambda p: (lambda b, o: b * 100 + o)(*score(st, p))) if cap else (lambda p: bad_students(st, p)); cur = f(place)
    for _ in range(iters):
        if cur == 0: break
        c = Rl.choice(list(place)); i = Rl.randrange(len(place[c])); old = place[c][i]; place[c][i] = Rl.randrange(B)
        new = f(place)
        if new < cur or (new == cur and Rl.random() < .5): cur = new
        else: place[c][i] = old
    return place, score(st, place)
def seat_check(st, place, cap=28):  # 학생 → (과목, 블록) 분반 배정을 학생별 매칭으로 정한 뒤, 분반 인원이 정원을 넘는지
    load = {}
    for s in st:
        blocks_of = {c: set(place[c]) for c in s}; owner = {}
        def aug(c, seen):
            for b in sorted(blocks_of[c], key=lambda b: load.get((c, b), 0)):
                if b in seen: continue
                seen.add(b)
                if b not in owner or aug(owner[b], seen): owner[b] = c; return True
            return False
        for c in s: aug(c, set())
        for b, c in owner.items(): load[c, b] = load.get((c, b), 0) + 1
    over = 0
    for (c, b), n in load.items(): over += max(0, n - cap * place[c].count(b))
    return over, max(n / place[c].count(b) for (c, b), n in load.items())

COMMON = ["문학", "영어Ⅰ", "수학Ⅰ"]  # 지필고사는 공통과목도 같은 기간에 본다(학년 전원 응시)
def exam_sat(st, n, D, P, limit, proof=None, fix=True):  # 과목 n개를 D일 × 하루 P교시에. 겹치는 과목은 같은 교시 불가, 학생마다 하루 limit과목 이하
    S = D * P; x = lambda c, t: c * S + t + 1; y = lambda c, d: n * S + c * D + d + 1; cl = []
    for c in range(n):
        cl.append([x(c, t) for t in range(S)])
        for t in range(S): cl.append([-x(c, t), y(c, t // P)])
    pairs = {tuple(p) for s in st for p in itertools.combinations(s, 2)}
    for a, b in pairs:
        for t in range(S): cl.append([-x(a, t), -x(b, t)])
    tup = {tuple(q) for s in st for q in itertools.combinations(s, limit + 1)}
    for q in tup:
        for d in range(D): cl.append([-y(c, d) for c in q])
    if fix: cl.append([x(n - 3, 0)])  # 대칭 깨기: 날짜·교시는 서로 바꿔도 같으므로 공통과목 하나는 첫날 1교시
    p = f"{WORK}/exam_{D}x{P}_{limit}.cnf"
    with open(p, "w") as f: f.write(f"p cnf {n * S + n * D} {len(cl)}\n" + "".join(" ".join(map(str, z)) + " 0\n" for z in cl))
    t0 = time.perf_counter(); r = subprocess.run([KSAT, "solve", "--time", "120"] + (["--proof", proof] if proof else []) + [p], capture_output=True, text=True)
    sol = None
    if r.returncode == 10:
        lits = {int(v) for line in r.stdout.splitlines() if line.startswith("v") for v in line.split()[1:]}
        sol = {c: next(t for t in range(S) if x(c, t) in lits) for c in range(n)}
    return r.returncode, p, time.perf_counter() - t0, sol, len(cl)
def day_overload(st, slot, P, limit):  # 하루 limit과목을 넘는 (학생, 날) 수
    return sum(1 for s in st for d in {slot[c] // P for c in s} if sum(slot[c] // P == d for c in s) > limit)
def exam_local(st, adj, slot, S, P, L, iters, seed):  # 비교용 휴리스틱: 과목 하나를 겹치지 않는 다른 교시로 옮겨 하루 초과가 줄면(같으면 반반) 받아들임
    Rl = random.Random(seed); slot = dict(slot); cur = day_overload(st, slot, P, L)
    for _ in range(iters):
        if cur == 0: break
        c = Rl.choice(list(slot)); t = Rl.randrange(S)
        if any(slot[d] == t for d in adj[c]): continue
        old = slot[c]; slot[c] = t; new = day_overload(st, slot, P, L)
        if new < cur or (new == cur and Rl.random() < .5): cur = new
        else: slot[c] = old
    return cur
def exam_maxsat(st, n, D, P, L, secs=120):  # 기간을 못 늘릴 때: 하루 L과목 넘는 (학생, 날)을 최소로(가중 MaxSAT, 같은 과목 조합 학생은 묶어 가중치로)
    S = D * P; x = lambda c, t: c * S + t + 1; y = lambda c, d: n * S + c * D + d + 1; hard = []; soft = []
    groups = {}
    for s in st: groups[tuple(s)] = groups.get(tuple(s), 0) + 1
    nv = n * S + n * D
    for c in range(n):
        hard.append([x(c, t) for t in range(S)])
        for t in range(S): hard.append([-x(c, t), y(c, t // P)])
    for a, b in {tuple(p) for s in st for p in itertools.combinations(s, 2)}:
        for t in range(S): hard.append([-x(a, t), -x(b, t)])
    hard.append([x(n - 3, 0)])
    for g, w in groups.items():
        for d in range(D):
            nv += 1; o = nv; soft.append((w, [-o]))
            for q in itertools.combinations(g, L + 1): hard.append([-y(c, d) for c in q] + [o])
    top = sum(w for w, _ in soft) + 1; pth = f"{WORK}/exam_{D}x{P}_{L}.wcnf"
    with open(pth, "w") as f:
        f.write(f"p wcnf {nv} {len(hard) + len(soft)} {top}\n" + "".join(f"{top} " + " ".join(map(str, z)) + " 0\n" for z in hard) + "".join(f"{w} {z[0]} 0\n" for w, z in soft))
    t0 = time.perf_counter(); r = subprocess.run([KSAT, "maxsat", "--time", str(secs), pth], capture_output=True, text=True); dt = time.perf_counter() - t0
    bits = "".join(line[2:].strip() for line in r.stdout.splitlines() if line.startswith("v "))
    slot = {c: next(t for t in range(S) if bits[x(c, t) - 1] == "1") for c in range(n)} if bits else None
    lb = next((line.split()[-1] for line in r.stdout.splitlines() if "lower bound" in line), None)
    return r.returncode, slot, dt, lb, len(hard) + len(soft)
def exam_part():
    n0 = len(COURSES); n = n0 + len(COMMON); st = [s + list(range(n0, n)) for s in students(280)]
    adj = [set() for _ in range(n)]; enr = [0] * n
    for s in st:
        for c in s: enr[c] += 1
        for a, b in itertools.combinations(s, 2): adj[a].add(b); adj[b].add(a)
    col = first_fit(adj, enr); k = max(col.values()) + 1
    print(f"(A) 지필고사: 공통 3 + 선택 7 = 1인당 {len(st[0])}과목, 과목 {n}개. 큰 과목부터 첫 빈칸 {k}교시 = 서로 다 겹치는 묶음 {len(clique_greedy(adj, enr))}개(하한)")
    print("    [날 × 교시, 하루 상한]: 흔한 방식(교시 순서대로) 초과 (학생, 날) | 지역 탐색 2만 회 | SAT")
    for D, P, L in ((6, 3, 2), (7, 3, 2), (4, 4, 3), (4, 5, 3), (5, 4, 3), (3, 5, 4), (3, 6, 4)):
        g = day_overload(st, col, P, L); t0 = time.perf_counter(); h = min(exam_local(st, adj, col, D * P, P, L, 20000, sd) for sd in range(2)); th = time.perf_counter() - t0
        pf = f"{WORK}/exam_{D}x{P}_{L}.drat"; rc, p, dt, sol, ncl = exam_sat(st, n, D, P, L, proof=pf)
        msg = {10: f"찾음(검산 초과 {day_overload(st, sol, P, L) if sol else '-'}건)", 20: "불가능", 0: "시간 초과"}.get(rc, f"rc={rc}")
        if rc == 20:
            t1 = time.perf_counter(); chk = subprocess.run([KSAT, "check", p, pf], capture_output=True, text=True)
            msg += f" DRAT {os.path.getsize(pf) / 1e6:.1f} MB, satkit check {'통과' if chk.returncode == 0 else '실패'} {time.perf_counter() - t1:.1f}s"
        print(f"    [{D}일 × {P}교시, 하루 {L}과목 이하] {g}건 | {h}건 ({th:.1f}s) | {msg} ({ncl}절, {dt:.1f}s)", flush=True)
        if rc == 20:  # 기간을 못 늘리면: 하루 상한 넘는 (학생, 날)을 최소로
            mrc, ms, mdt, lb, mcl = exam_maxsat(st, n, D, P, L, int(os.environ.get("MAXSAT_SECS", "60")))
            print(f"      └ 같은 기간 MaxSAT: 초과 {day_overload(st, ms, P, L) if ms else '-'}건({'최적' if mrc == 30 else '시간 제한까지 찾은 값'}, 하한 1 = 위 불가능 증명) ({mcl}절, {mdt:.0f}s)", flush=True)
def main():
    if os.environ.get("PART", "AB") != "B": exam_part()
    if os.environ.get("PART", "AB") == "A": return
    R.seed(36); st = students(280); adj, enr = graph(st); C = sum(1 for e in enr if e)
    print(f"(B) 선택 블록 편성: 학생 280명, 선택 과목  {C}개, 1인당 선택 {sum(map(len, st)) / len(st):.1f}과목, 겹치는 과목 쌍 {sum(map(len, adj)) // 2}")
    for B in (7, 8, 9, 10):
        cl = course_level(st, adj, enr, B); b0 = score(st, cl)
        _, nocap = local_search(st, {c: list(v) for c, v in cl.items()}, B, 3000, 0, cap=False)
        t0 = time.perf_counter(); best = None
        for seed in range(3):
            pl, sc = local_search(st, {c: list(v) for c, v in cl.items()}, B, 4000, seed)
            if best is None or sc < best[1]: best = (pl, sc)
        _, mx = seat_check(st, best[0])
        print(f"(B) 블록 {B}개 [못 듣는 학생, 정원 넘는 자리]: 과목째 한 블록 {list(b0)} | 분반 나눔·정원 무시 {list(nocap)} | 분반 나눔·정원 반영 {list(best[1])} ({time.perf_counter() - t0:.1f}s, 분반 최대 {mx:.0f}명)")
main()
