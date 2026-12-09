# P35: 면접·심사 위원 배정. 지원자(또는 작품)마다 위원 r명, 위원마다 맡을 수 있는 수(정원), 같은 소속·신고한 관계는 제척,
# 전문 분야가 맞을수록 점수(0~3). 최소 비용 흐름(b-매칭)으로 "점수 0 배정 최소 → 점수 합 최대"를 풀고, 흔한 수작업 방식(앞에서부터 점수 높은
# 위원 고르기)과 비교한다. 작은 사례는 satkit MaxSAT(독립 오라클)으로 최적값을 맞춘다
import sys, os, random, time, subprocess, heapq
KSAT = sys.argv[1]; WORK = sys.argv[2]; os.makedirs(WORK, exist_ok=True)
def inst(I, J, r, seed, fields=8, orgs=10):
    R = random.Random(seed); itf = [R.randrange(fields) for _ in range(I)]; ito = [R.randrange(orgs) for _ in range(I)]
    rvf = [R.sample(range(fields), R.choice([1, 2, 2, 3])) for _ in range(J)]; rvo = [R.randrange(orgs) for _ in range(J)]
    near = lambda a, b: min(abs(a - b), fields - abs(a - b)) == 1  # 이웃 분야
    score = [[(3 if itf[i] == rvf[j][0] else 2 if itf[i] in rvf[j] else 1 if any(near(itf[i], f) for f in rvf[j]) else 0) for j in range(J)] for i in range(I)]
    conflict = {(i, j) for i in range(I) for j in range(J) if ito[i] == rvo[j] or R.random() < .02}
    cap = [-(-I * r // J)] * J
    return score, conflict, cap
def costs(I, r): Z = 1; Y = 4 * I * r + 1; return lambda s: (Y if s == 0 else 0) + (3 - s) * Z  # 점수 0 배정 수 최소 → 점수 합 최대
def mcf(score, conflict, cap, r):  # 원천 → 지원자(r) → 위원(1, 제척 아님) → 싱크(정원)
    I, J = len(score), len(cap); S, T = I + J, I + J + 1; G = [[] for _ in range(I + J + 2)]; cf = costs(I, r)
    def add(a, b, c, w): G[a].append([b, c, w, len(G[b])]); G[b].append([a, 0, -w, len(G[a]) - 1])
    for i in range(I):
        add(S, i, r, 0)
        for j in range(J):
            if (i, j) not in conflict: add(i, I + j, 1, cf(score[i][j]))
    for j in range(J): add(I + j, T, cap[j], 0)
    pot = [0] * len(G); flow = cost = 0
    while True:
        dist = [float("inf")] * len(G); prev = [None] * len(G); dist[S] = 0; pq = [(0, S)]
        while pq:
            d, u = heapq.heappop(pq)
            if d > dist[u]: continue
            for k, (v, c, w, _) in enumerate(G[u]):
                nd = d + w + pot[u] - pot[v]
                if c > 0 and nd < dist[v]: dist[v] = nd; prev[v] = (u, k); heapq.heappush(pq, (nd, v))
        if dist[T] == float("inf"): break
        for v in range(len(G)):
            if dist[v] < float("inf"): pot[v] += dist[v]
        v = T
        while v != S:
            u, k = prev[v]; e = G[u][k]; e[1] -= 1; G[v][e[3]][1] += 1; cost += e[2]; v = u
        flow += 1
    asg = [[v - I for v, c, w, _ in G[i] if I <= v < I + J and c == 0] for i in range(I)]
    return asg, flow == I * r
def greedy(score, conflict, cap, r, seed=None):  # 흔한 수작업: 지원자 순서대로(또는 섞어서) 남은 위원 중 점수 높은 r명, 동점은 덜 맡은 사람
    I, J = len(score), len(cap); left = cap[:]; asg = []; order = list(range(I))
    if seed is not None: random.Random(seed).shuffle(order)
    out = [None] * I
    for i in order:
        c = sorted((j for j in range(J) if (i, j) not in conflict and left[j] > 0), key=lambda j: (-score[i][j], cap[j] - left[j]))[:r]
        for j in c: left[j] -= 1
        out[i] = c
    return out
def report(score, asg, r):
    miss = sum(r - len(a) for a in asg); z = sum(score[i][j] == 0 for i, a in enumerate(asg) for j in a); tot = sum(score[i][j] for i, a in enumerate(asg) for j in a)
    three = sum(score[i][j] == 3 for i, a in enumerate(asg) for j in a); return miss, z, tot, three
def wcnf(score, conflict, cap, r, path):  # 지원자마다 정확히 r명(순차 카운터 둘), 위원마다 많아야 정원
    I, J = len(score), len(cap); cf = costs(I, r); nv = [0]; hard = []; soft = []
    def var(): nv[0] += 1; return nv[0]
    x = {(i, j): var() for i in range(I) for j in range(J) if (i, j) not in conflict}
    def atmost(L, K):
        if len(L) <= K: return
        reg = [[var() for _ in range(K)] for _ in L]
        for a, l in enumerate(L):
            hard.append([-l, reg[a][0]])
            if a > 0:
                for b in range(K): hard.append([-reg[a - 1][b], reg[a][b]])
                for b in range(1, K): hard.append([-l, -reg[a - 1][b - 1], reg[a][b]])
                hard.append([-l, -reg[a - 1][K - 1]])
    def atleast(L, K): atmost([-l for l in L], len(L) - K)
    for i in range(I):
        L = [x[i, j] for j in range(J) if (i, j) in x]; atmost(L, r); atleast(L, r)
    for j in range(J): atmost([x[i, j] for i in range(I) if (i, j) in x], cap[j])
    for (i, j), v in x.items():
        w = cf(score[i][j])
        if w: soft.append((w, [-v]))
    with open(path, "w") as f:
        for h in hard: f.write("h " + " ".join(map(str, h)) + " 0\n")
        for w, c in soft: f.write(f"{w} " + " ".join(map(str, c)) + " 0\n")
def objective(score, asg, r): cf = costs(len(score), r); return sum(cf(score[i][j]) for i, a in enumerate(asg) for j in a)
if __name__ == "__main__":
    agree = 0
    for seed in range(8):
        score, conflict, cap = inst(16, 6, 2, seed); asg, full = mcf(score, conflict, cap, 2); opt = objective(score, asg, 2)
        p = f"{WORK}/p{seed}.wcnf"; wcnf(score, conflict, cap, 2, p); t0 = time.perf_counter()
        out = subprocess.run([KSAT, "maxsat", "--time", "60", p], capture_output=True, text=True).stdout
        o = [int(l.split()[1]) for l in out.splitlines() if l.startswith("o ")]; ok = "s OPTIMUM FOUND" in out and o and o[-1] == opt; agree += bool(ok)
        print(f"  작은 사례 {seed}: 흐름 {opt} (모두 배정 {full}), MaxSAT {'최적 ' + str(o[-1]) if 's OPTIMUM FOUND' in out else '미확정'} {time.perf_counter() - t0:.1f}s")
    print(f"작은 사례 8개(지원자 16, 위원 6, 2명씩): 흐름 = MaxSAT 최적 {agree}/8")
    for I, J, r in ((120, 24, 3), (400, 40, 3), (1000, 60, 2)):
        score, conflict, cap = inst(I, J, r, 7); t0 = time.perf_counter(); asg, full = mcf(score, conflict, cap, r); dt = time.perf_counter() - t0
        assert all(len(set(a)) == len(a) and all((i, j) not in conflict for j in a) for i, a in enumerate(asg)) and all(sum(j in a for a in asg) <= cap[j] for j in range(J))
        g = report(score, greedy(score, conflict, cap, r), r); gs = [report(score, greedy(score, conflict, cap, r, s), r) for s in range(10)]
        avg = lambda i: sum(x[i] for x in gs) / len(gs)
        print(f"지원자 {I}, 위원 {J}, {r}명씩, 제척 {len(conflict)}쌍: 최적 [못 채운 자리, 점수 0 배정, 점수 합, 딱 맞는 분야] {list(report(score, asg, r))} {dt * 1e3:.0f} ms | "
              f"앞에서부터 고르기 {list(g)} | 섞어서 고르기 평균 [{avg(0):.1f}, {avg(1):.1f}, {avg(2):.0f}, {avg(3):.0f}]")
