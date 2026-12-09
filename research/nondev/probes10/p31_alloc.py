# P31: 동아리·방과후 희망 배정. 학생마다 1~3지망, 동아리마다 정원. 최소 비용 흐름으로 (미배정 최소 → 1지망 최대 → 2지망 최대)를
# 사전식으로 최적화하고, satkit MaxSAT(저장소 CLI, 독립 오라클)과 최적값을 맞춰 본다. 학교에서 흔한 방식(1지망 추첨 뒤 남은 자리에 2지망…)과 비교
import sys, os, random, time, subprocess, heapq
KSAT = sys.argv[1]; WORK = sys.argv[2]; os.makedirs(WORK, exist_ok=True)
def inst(n, m, seed, tight=1.0):
    R = random.Random(seed); pop = [1 / (k + 1) ** .8 for k in range(m)]; cap = [0] * m
    for k in range(int(n * tight)): cap[k % m] += 1
    prefs = []
    for _ in range(n):
        c = []
        while len(c) < 3:
            x = R.choices(range(m), weights=pop)[0]
            if x not in c: c.append(x)
        prefs.append(c)
    return prefs, cap
POLICY = os.environ.get("POLICY", "미배정 최소")
def costs(n):  # 1·2·3지망, 미배정의 비용. 사전식 우선순위를 자릿수가 다른 가중치로 만든다
    Z = 1; Y = n + 1; X = (n + 1) ** 2
    if POLICY == "1지망 최대": return [0, X, X + Y], X + Y + Z  # 1지망 수 → 1+2지망 수 → 배정 수 순서로 최대(rank-maximal)
    return [0, Y, Y + Z], X + Y + Z  # 미배정 최소 → 1지망 최대 → 2지망 최대
def mcf(prefs, cap):  # 최소 비용 흐름(최단 경로 반복, 포텐셜 + 다익스트라)
    n, m = len(prefs), len(cap); c, U = costs(n); S, T = n + m, n + m + 1; G = [[] for _ in range(n + m + 2)]
    def add(a, b, cp, w): G[a].append([b, cp, w, len(G[b])]); G[b].append([a, 0, -w, len(G[a]) - 1])
    for s in range(n):
        add(S, s, 1, 0); add(s, T, 1, U)
        for r, cl in enumerate(prefs[s]): add(s, n + cl, 1, c[r])
    for k in range(m): add(n + k, T, cap[k], 0)
    pot = [0] * len(G); total = 0
    for _ in range(n):
        dist = [float("inf")] * len(G); prev = [None] * len(G); dist[S] = 0; pq = [(0, S)]
        while pq:
            d, u = heapq.heappop(pq)
            if d > dist[u]: continue
            for i, (v, cp, w, _) in enumerate(G[u]):
                nd = d + w + pot[u] - pot[v]
                if cp > 0 and nd < dist[v]: dist[v] = nd; prev[v] = (u, i); heapq.heappush(pq, (nd, v))
        for v in range(len(G)):
            if dist[v] < float("inf"): pot[v] += dist[v]
        v = T
        while v != S:
            u, i = prev[v]; e = G[u][i]; e[1] -= 1; G[v][e[3]][1] += 1; total += e[2]; v = u
    asg = [None] * n
    for s in range(n):
        for v, cp, w, _ in G[s]:
            if v != T and n <= v < n + m and cp == 0: asg[s] = v - n
    return asg, total
def boston(prefs, cap, seed):  # 1지망끼리 추첨으로 정원 채우고, 남은 자리에 2지망, 3지망 순서(학교에서 흔한 방식)
    R = random.Random(seed); left = cap[:]; asg = [None] * len(prefs)
    for r in range(3):
        order = list(range(len(prefs))); R.shuffle(order)
        for s in order:
            if asg[s] is None and left[prefs[s][r]] > 0: asg[s] = prefs[s][r]; left[prefs[s][r]] -= 1
    return asg
def rsd(prefs, cap, seed):  # 추첨 순서대로 남은 것 중 가장 높은 지망(전략 안전)
    R = random.Random(seed); left = cap[:]; asg = [None] * len(prefs); order = list(range(len(prefs))); R.shuffle(order)
    for s in order:
        for c in prefs[s]:
            if left[c] > 0: asg[s] = c; left[c] -= 1; break
    return asg
def score(prefs, asg):
    r = [0, 0, 0, 0]
    for p, a in zip(prefs, asg): r[p.index(a) if a is not None else 3] += 1
    return r
def total_cost(prefs, asg): c, U = costs(len(prefs)); return sum(c[p.index(a)] if a is not None else U for p, a in zip(prefs, asg))
def hungarian(prefs, cap):  # 두 번째 독립 정답: 자리를 펼친 정사각 비용 행렬에 헝가리안(쿤-먼크레스) 알고리즘
    n = len(prefs); c, U = costs(n); seats = [k for k, q in enumerate(cap) for _ in range(q)] + [None] * n; BIG = U * 4
    a = [[0] * (len(seats) + 1)] + [[0] + [U if k is None else (c[prefs[s].index(k)] if k in prefs[s] else BIG) for k in seats] for s in range(n)]
    N, M = n, len(seats); INF = float("inf"); u = [0] * (N + 1); v = [0] * (M + 1); p = [0] * (M + 1); way = [0] * (M + 1)
    for i in range(1, N + 1):
        p[0] = i; j0 = 0; minv = [INF] * (M + 1); used = [False] * (M + 1)
        while True:
            used[j0] = True; i0 = p[j0]; delta = INF; j1 = 0
            for j in range(1, M + 1):
                if not used[j]:
                    cur = a[i0][j] - u[i0] - v[j]
                    if cur < minv[j]: minv[j] = cur; way[j] = j0
                    if minv[j] < delta: delta = minv[j]; j1 = j
            for j in range(M + 1):
                if used[j]: u[p[j]] += delta; v[j] -= delta
                else: minv[j] -= delta
            j0 = j1
            if p[j0] == 0: break
        while True:
            j1 = way[j0]; p[j0] = p[j1]; j0 = j1
            if j0 == 0: break
    return sum(a[p[j]][j] for j in range(1, M + 1) if p[j])
def wcnf(prefs, cap, path):  # 학생마다 정확히 하나(3지망 중 하나 또는 미배정), 정원은 순차 카운터로 "많아야 cap"
    n, m = len(prefs), len(cap); c, U = costs(n); nv = [0]; hard = []; soft = []
    def var(): nv[0] += 1; return nv[0]
    x = [[var() for _ in range(3)] for _ in range(n)]; u = [var() for _ in range(n)]
    for s in range(n):
        lits = x[s] + [u[s]]; hard.append(lits)
        for i in range(len(lits)):
            for j in range(i + 1, len(lits)): hard.append([-lits[i], -lits[j]])
        for r in range(3):
            if c[r]: soft.append((c[r], [-x[s][r]]))
        soft.append((U, [-u[s]]))
    for k in range(m):
        L = [x[s][r] for s in range(n) for r in range(3) if prefs[s][r] == k]; K = cap[k]
        if len(L) <= K: continue
        reg = [[var() for _ in range(K)] for _ in L]  # Sinz 순차 카운터
        for i, l in enumerate(L):
            hard.append([-l, reg[i][0]])
            if i > 0:
                for j in range(K): hard.append([-reg[i - 1][j], reg[i][j]])
                for j in range(1, K): hard.append([-l, -reg[i - 1][j - 1], reg[i][j]])
                hard.append([-l, -reg[i - 1][K - 1]])
    with open(path, "w") as f:
        for h in hard: f.write("h " + " ".join(map(str, h)) + " 0\n")
        for w, cl in soft: f.write(f"{w} " + " ".join(map(str, cl)) + " 0\n")
if __name__ == "__main__":
    agree = hun = tried = 0
    for seed in range(12):  # 작은 사례: 헝가리안(독립 구현)과 MaxSAT(satkit) 두 오라클로 최적값 확인
        tight = [0.9, 1.0, 1.2][seed % 3]; prefs, cap = inst(40, 6, seed, tight); asg, cost = mcf(prefs, cap)
        assert all(sum(a == k for a in asg) <= cap[k] for k in range(len(cap))) and total_cost(prefs, asg) == cost
        h = hungarian(prefs, cap); hun += h == cost
        p = f"{WORK}/a{seed}.wcnf"; wcnf(prefs, cap, p); t0 = time.perf_counter()
        out = subprocess.run([KSAT, "maxsat", "--time", "60", p], capture_output=True, text=True).stdout
        o = [int(l.split()[1]) for l in out.splitlines() if l.startswith("o ")]; opt = "s OPTIMUM FOUND" in out; tried += 1
        lb = [int(l.split()[-1]) for l in out.splitlines() if "lower bound" in l]
        agree += bool(opt and o and o[-1] == cost)
        print(f"  사례 {seed} (정원 {tight*100:.0f}%): 흐름 {cost}, 헝가리안 {h}, MaxSAT {'최적 ' + str(o[-1]) if opt else f'미확정(상한 {o[-1] if o else None}, 하한 {lb[-1] if lb else None})'} {time.perf_counter()-t0:.1f}s")
    print(f"작은 사례 12개(학생 40, 동아리 6): 흐름 = 헝가리안 {hun}/12, 흐름 = MaxSAT 최적 {agree}/{tried}(나머지는 60초 안에 최적 증명 못 함)")
    print(f"정책: {POLICY}")
    for n, m, tight in ((300, 15, 1.0), (600, 25, 1.0), (1200, 40, 1.1)):  # 큰 사례: 학교 방식과 비교
        prefs, cap = inst(n, m, 99, tight); t0 = time.perf_counter(); asg, cost = mcf(prefs, cap); dt = time.perf_counter() - t0
        b = [score(prefs, boston(prefs, cap, s)) for s in range(20)]; r = [score(prefs, rsd(prefs, cap, s)) for s in range(20)]
        avg = lambda L, i: sum(x[i] for x in L) / len(L)
        print(f"학생 {n}, 동아리 {m}, 정원 {tight*100:.0f}%: 최적(흐름) 1·2·3지망·미배정 {score(prefs, asg)} {dt*1e3:.0f} ms | "
              f"1지망 추첨 후 남은 자리 평균 [{avg(b,0):.0f}, {avg(b,1):.0f}, {avg(b,2):.0f}, {avg(b,3):.0f}] | 추첨 순서 고르기 평균 [{avg(r,0):.0f}, {avg(r,1):.0f}, {avg(r,2):.0f}, {avg(r,3):.0f}]")
