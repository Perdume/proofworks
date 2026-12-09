# P34: 가명처리 적정성(k-익명성). 공공데이터 개방·연구 제공용 진료 기록 모양의 합성 자료(나이·성별·시군구·진료일 + 진단)에서
# (1) 원자료와 흔한 수작업 일반화(나이 10세·시도·월 등)가 남기는 "혼자인 사람" 수 (2) 일반화 격자에서 k를 맞추는 가장 덜 뭉갠 조합을
# 전수 탐색(정답)과 단조성 가지치기 탐색으로 찾고 평가한 마디 수·시간 (3) 고른 결과의 l-다양성을 잰다. 준식별자 8개로 늘린 격자도 잰다
import sys, time, itertools, random
import numpy as np
R = np.random.default_rng(34)
SIDO = [("서울", 9.4, 25, "수도권"), ("부산", 3.3, 16, "영남권"), ("대구", 2.4, 9, "영남권"), ("인천", 3.0, 10, "수도권"), ("광주", 1.4, 5, "호남권"), ("대전", 1.4, 5, "충청권"),
        ("울산", 1.1, 5, "영남권"), ("세종", .39, 1, "충청권"), ("경기", 13.6, 31, "수도권"), ("강원", 1.5, 18, "강원권"), ("충북", 1.6, 11, "충청권"), ("충남", 2.1, 15, "충청권"),
        ("전북", 1.75, 14, "호남권"), ("전남", 1.8, 22, "호남권"), ("경북", 2.6, 22, "영남권"), ("경남", 3.3, 18, "영남권"), ("제주", .67, 2, "제주권")]
GUN = []  # (시군구 번호, 시도 번호, 권역 번호, 인구 가중치)
KW = sorted({s[3] for s in SIDO})
for si, (n, pop, cnt, kw) in enumerate(SIDO):
    w = 1 / np.arange(1, cnt + 1) ** .9; w = w / w.sum() * pop
    for j in range(cnt): GUN.append((len(GUN), si, KW.index(kw), w[j]))
def data(n, extra=False):
    gw = np.array([g[3] for g in GUN]); g = R.choice(len(GUN), n, p=gw / gw.sum())
    age = np.clip(np.round(np.concatenate([R.normal(45, 20, n)])), 0, 99).astype(int)
    sex = R.integers(0, 2, n); day = R.integers(0, 365, n)
    dx = R.choice(30, n, p=(1 / np.arange(1, 31) ** 1.1) / (1 / np.arange(1, 31) ** 1.1).sum())
    cols = {"나이": age, "성별": sex, "지역": g, "진료일": day}
    if extra:
        cols["직업"] = R.choice(40, n, p=(1 / np.arange(1, 41) ** .8) / (1 / np.arange(1, 41) ** .8).sum())
        cols["학력"] = R.choice(6, n, p=[.05, .1, .35, .1, .3, .1]); cols["혼인"] = R.choice(4, n, p=[.35, .5, .08, .07])
        cols["우편번호"] = (g * 211 + R.integers(0, 200, n)) % 63000
    return cols, dx
MONTH = np.cumsum([0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30])
H = {  # 일반화 단계: 0 = 원래 값, 마지막 = 전부 같음(*)
    "나이": [lambda a: a, lambda a: a // 5, lambda a: a // 10, lambda a: a // 20, lambda a: a * 0],
    "성별": [lambda a: a, lambda a: a * 0],
    "지역": [lambda a: a, lambda a: np.array([GUN[x][1] for x in range(len(GUN))])[a], lambda a: np.array([GUN[x][2] for x in range(len(GUN))])[a], lambda a: a * 0],
    "진료일": [lambda a: a, lambda a: np.searchsorted(MONTH, a, side="right"), lambda a: (np.searchsorted(MONTH, a, side="right") - 1) // 3, lambda a: a * 0],
    "직업": [lambda a: a, lambda a: a // 5, lambda a: a * 0],  # 표준직업분류 세분류 → 대분류 → *
    "학력": [lambda a: a, lambda a: np.minimum(a, 3) // 2, lambda a: a * 0],
    "혼인": [lambda a: a, lambda a: a * 0],
    "우편번호": [lambda a: a, lambda a: a // 10, lambda a: a // 100, lambda a: a * 0],
}
LV = {k: len(v) for k, v in H.items()}
def classes(cols, node):  # 일반화한 준식별자 조합마다 사람 수
    keys = list(cols); code = np.zeros(len(cols[keys[0]]), dtype=np.int64)
    for k, l in zip(keys, node):
        v = H[k][l](cols[k]); u, inv = np.unique(v, return_inverse=True); code = code * (len(u) + 1) + inv
    _, inv, cnt = np.unique(code, return_inverse=True, return_counts=True); return inv, cnt
def check(cols, node, k):  # k 미만 무리에 든 사람 수(지워야 할 행)
    inv, cnt = classes(cols, node); return int(cnt[inv][cnt[inv] < k].size), inv, cnt
def loss(node, keys): return sum(l / (LV[k] - 1) for k, l in zip(keys, node)) / len(keys)  # 덜 뭉갤수록 작음(정밀도 손실)
def bisect_order(lo, hi):  # 높이(뭉갠 정도 합)를 가운데부터 반씩 나눠 방문: 위아래 양쪽 단조성으로 많이 건너뛴다
    out, q = [], [(lo, hi)]
    while q:
        a, b = q.pop(0)
        if a > b: continue
        m = (a + b) // 2; out.append(m); q += [(a, m - 1), (m + 1, b)]
    return out
def search(cols, k, sup, prune=True):  # 통과한 마디보다 더 뭉갠 마디는 통과, 실패한 마디보다 덜 뭉갠 마디는 실패(단조성) → 평가 생략
    keys = list(cols); nodes = list(itertools.product(*[range(LV[x]) for x in keys])); lim = sup * len(cols[keys[0]])
    byh = {}
    for nd in nodes: byh.setdefault(sum(nd), []).append(nd)
    order = [nd for h in (bisect_order(0, max(byh)) if prune else sorted(byh)) for nd in byh[h]]
    ok, bad, ev, okset = [], [], 0, set()
    for nd in order:
        if prune and any(all(a >= b for a, b in zip(nd, o)) for o in ok): okset.add(nd); continue
        if prune and any(all(a <= b for a, b in zip(nd, o)) for o in bad): continue
        ev += 1; s, _, _ = check(cols, nd, k)
        if s <= lim: ok.append(nd); okset.add(nd)
        else: bad.append(nd)
    # 최소 통과 마디(더 덜 뭉갠 통과 마디가 없는 것) = 사용자가 고를 후보들
    minimal = [nd for nd in okset if not any(o != nd and all(a <= b for a, b in zip(o, nd)) for o in okset)]
    best = min(minimal, key=lambda nd: (loss(nd, keys), check(cols, nd, k)[0])) if minimal else None
    return best, ev, len(nodes), minimal
def ldiv(inv, cnt, dx, k, l):  # 지우지 않고 남는 무리 가운데 진단 종류가 l개 미만인 무리 수
    keep = cnt[inv] >= k; m = {}
    for c, d in zip(inv[keep], dx[keep]): m.setdefault(c, set()).add(d)
    return sum(len(s) < l for s in m.values()), len(m)
def name(node, keys):
    lab = {"나이": ["그대로", "5세", "10세", "20세", "*"], "성별": ["그대로", "*"], "지역": ["시군구", "시도", "권역", "*"], "진료일": ["일", "월", "분기", "*"],
           "직업": ["세분류", "대분류", "*"], "학력": ["그대로", "묶음", "*"], "혼인": ["그대로", "*"], "우편번호": ["5자리", "4자리", "3자리", "*"]}
    return ", ".join(f"{k} {lab[k][l]}" for k, l in zip(keys, node))
def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 10000; cols, dx = data(n); keys = list(cols)
    print(f"합성 진료 기록 {n:,}명, 준식별자 {keys}, 민감 정보 진단 30종")
    for lab, nd in (("원자료", (0, 0, 0, 0)), ("흔한 일반화 A(나이 5세·시군구·월)", (1, 0, 0, 1)), ("흔한 일반화 B(나이 10세·시도·월)", (2, 0, 1, 1)),
                    ("흔한 일반화 C(나이 10세·시도·분기)", (2, 0, 1, 2))):
        inv, cnt = classes(cols, nd); one = int((cnt == 1).sum()); s5 = int(cnt[inv][cnt[inv] < 5].size)
        print(f"  {lab:28s} 혼자인 사람 {one:6,} ({one / n * 100:5.1f}%), 5명 미만 무리에 든 사람 {s5:6,} ({s5 / n * 100:5.1f}%)")
    for k in (2, 5, 10):
        t0 = time.perf_counter(); b1, e1, tot, m1 = search(cols, k, .01, prune=False); t1 = time.perf_counter(); b2, e2, _, m2 = search(cols, k, .01); t2 = time.perf_counter()
        s, inv, cnt = check(cols, b2, k); l2, nc = ldiv(inv, cnt, dx, k, 2); l3, _ = ldiv(inv, cnt, dx, k, 3)
        print(f"k={k:2d} (지움 ≤1%): 가장 덜 뭉갠 조합 [{name(b2, keys)}] 지운 행 {s} | 전수와 같음 {b1 == b2 and set(m1) == set(m2)}, 최소 통과 조합 {len(m2)}개 | 평가한 마디 전수 {e1}/{tot} {t1 - t0:.2f}s, 가지치기 {e2} {t2 - t1:.2f}s | 무리 {nc}개 중 진단 1종뿐 {l2}, 3종 미만 {l3}")
    n2 = 20000; cols, dx = data(n2, extra=True); keys = list(cols)
    for k in (5,):
        t0 = time.perf_counter(); b2, e2, tot, m2 = search(cols, k, .01); t2 = time.perf_counter()
        print(f"준식별자 8개, {n2:,}명, k={k}: 격자 마디 {tot:,}개 중 평가 {e2:,}개, {t2 - t0:.1f}s, 최소 통과 조합 {len(m2)}개 → [{name(b2, keys)}] 지운 행 {check(cols, b2, k)[0]}")
main()
