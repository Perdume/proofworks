# P27: PDF 표 → 칸. P26이 꺼낸 글자 위치와 선으로 표를 되살린다: 선이 있으면 선 격자(lattice), 없으면 글자 사이 빈 세로띠(stream)
import sys, json, os, time, unicodedata
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from p26_pdftext import extract
def clus(vals, tol):
    out = []
    for v in sorted(vals):
        if out and v - out[-1][-1] <= tol: out[-1].append(v)
        else: out.append([v])
    return [sum(c) / len(c) for c in out]
def chunks(glyphs, gapk):  # 기준선별 줄 → 틈(글자 크기 × gapk)으로 덩어리. 겹쳐 찍은 같은 글자는 하나만
    rows = []
    for g in sorted(glyphs, key=lambda g: (-round(g[1], 1), g[0])):
        if rows and abs(rows[-1][0] - g[1]) < g[4] * .4: rows[-1][1].append(g)
        else: rows.append([g[1], [g]])
    out = []
    for y, gl in rows:
        gl.sort(key=lambda g: g[0]); cs = []
        for g in gl:
            if cs and any(p[2] == g[2] and abs(p[0] - g[0]) < g[4] * .1 for p in cs[-1][3][-4:]): continue
            if cs and g[0] - cs[-1][1] <= g[4] * gapk: cs[-1][1] = max(cs[-1][1], g[0] + g[3]); cs[-1][2] += g[2]; cs[-1][3].append(g)
            else: cs.append([g[0], g[0] + g[3], g[2], [g]])
        out.append((y, [(a, b, t.strip()) for a, b, t, _ in cs if t.strip()], [g for c in cs for g in c[3]]))
    return out
def lattice(glyphs, segs):
    H = [(min(a[0], b[0]), max(a[0], b[0]), a[1]) for a, b, _ in segs if abs(a[1] - b[1]) < .5 and abs(a[0] - b[0]) > 3]
    V = [(min(a[1], b[1]), max(a[1], b[1]), a[0]) for a, b, _ in segs if abs(a[0] - b[0]) < .5 and abs(a[1] - b[1]) > 3]
    if len(H) < 3 or len(V) < 3: return None
    ys = sorted(clus([h[2] for h in H], 1.5), reverse=True); xs = clus([v[2] for v in V], 1.5)
    grid = [["" for _ in xs[:-1]] for _ in ys[:-1]]
    for y, cs, _ in chunks(glyphs, .6):
        r = next((i for i in range(len(ys) - 1) if ys[i + 1] < y < ys[i]), None)
        for a, b, t in cs:
            c = next((j for j in range(len(xs) - 1) if xs[j] <= (a + b) / 2 < xs[j + 1]), None)
            if r is not None and c is not None: grid[r][c] = (grid[r][c] + " " + t).strip()
    return [row for row in grid if any(row)]
def stream(glyphs):  # 선 없는 표: 여러 줄에서 반복되는 왼쪽·오른쪽 정렬선(닻)으로 열을 정한다
    rows = [r for r in chunks(glyphs, .8) if len(r[1]) >= 2]; n = len(rows)
    if not n: return []
    W = []
    for _, _, gl in rows:  # 낱말: 글자 크기 0.25배보다 큰 틈에서 끊음
        ws = []
        for g in sorted(gl, key=lambda g: g[0]):
            if ws and g[0] - ws[-1][1] <= g[4] * .25: ws[-1][1] = g[0] + g[3]; ws[-1][2] += g[2]
            else: ws.append([g[0], g[0] + g[3], g[2], g[4]])
        W.append(ws)
    def lines(xs):
        c = []
        for x in sorted(xs):
            if c and x - c[-1][-1] <= 1.5: c[-1].append(x)
            else: c.append([x])
        return [sum(k) / len(k) for k in c if len(k) >= max(2, n * .25)]
    A = [("L", x) for x in lines(w[0] for ws in W for w in ws)] + [("R", x) for x in lines(w[1] for ws in W for w in ws)]
    par = list(range(len(A)))
    def find(i):
        while par[i] != i: par[i] = par[par[i]]; i = par[i]
        return i
    def match(w): return [i for i, (k, x) in enumerate(A) if abs((w[0] if k == "L" else w[1]) - x) <= 1.5]
    for ws in W:
        for w in ws:
            m = match(w)
            for i in m[1:]: par[find(i)] = find(m[0])
    comps = {}
    for ws in W:
        for w in ws:
            m = match(w)
            if m: c = comps.setdefault(find(m[0]), [w[0], w[1]]); c[0] = min(c[0], w[0]); c[1] = max(c[1], w[1])
    order = sorted(comps, key=lambda k: comps[k][0]); col = {k: j for j, k in enumerate(order)}
    out = []
    for ws in W:
        row = [""] * len(order); cur = None; prev_end = None
        for w in ws:
            m = match(w)
            if m: cur = col[find(m[0])]
            elif cur is None or w[0] - prev_end > w[3]:  # 닻이 없고 앞 낱말과 멀면: 가운데가 든 열, 없으면 가까운 열
                mid = (w[0] + w[1]) / 2; cur = min(range(len(order)), key=lambda j: 0 if comps[order[j]][0] <= mid <= comps[order[j]][1] else min(abs(mid - comps[order[j]][0]), abs(mid - comps[order[j]][1])))
            row[cur] = (row[cur] + " " + w[2]).strip(); prev_end = w[1]
        out.append(row)
    return out
def table(path):
    rows = []; modes = []
    for glyphs, segs, _ in extract(path):
        t = lattice(glyphs, segs); modes.append("lattice" if t is not None else "stream"); rows += t if t is not None else stream(glyphs)
    return rows, modes
if __name__ == "__main__":
    fx = sys.argv[1]; truth = json.load(open(f"{fx}/truth.json")); N = lambda s: unicodedata.normalize("NFKC", s).strip()
    for name in ("lo_tbl_border.pdf", "lo_tbl_plain.pdf", "rl_cid.pdf", "rl_ttf.pdf"):
        tt = truth[name]["table"]; t0 = time.perf_counter(); rows, modes = table(f"{fx}/{name}"); dt = time.perf_counter() - t0
        rows = [r for r in rows if len(r) == len(tt[0])] if name.startswith("lo") else [r for r in rows if len(r) == len(tt[0])]
        key = {tuple(N(c) for c in r) for r in rows}; exact = sum(tuple(N(c) for c in r) in key for r in tt)
        ncols = max((len(r) for r in rows), default=0)
        cells = sum(N(a) == N(b) for r_t, r_o in zip(tt, rows) for a, b in zip(r_t, r_o)); total = sum(len(r) for r in tt)
        print(f"{name:18} mode={'/'.join(sorted(set(modes)))} rows {exact}/{len(tt)} exact, cells in order {cells}/{total} ({cells/total*100:.1f}%), {dt*1e3:.0f} ms")
