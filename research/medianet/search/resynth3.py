#!/usr/bin/env python3
"""resynth3: resynth2.py (ODC-weighted windows, plateau moves, restarts) on the bit-parallel
care-set backend carebits.cpp, for programs whose care set is too large for numpy (OP-08:
median25 has 10,400,600 care vectors; median9 works too).

Differences from resynth2.py:
  * evaluation, window analysis and observability run in C++ on u64 bit planes, in blocks,
    on THREADS threads; window patterns that never constrain the window are dropped;
  * optional block sampling (STRIDE > 1): the window's don't-cares are read from every
    STRIDE-th block only, which may admit a replacement that is wrong elsewhere; every
    splice is still checked on the whole care set before it is accepted;
  * the final program is checked on the whole care set by the backend (the Python big-int
    verifier would enumerate 2^25 vectors); `medianet verify` re-checks before a commit.

usage: resynth3.py IN.mm OUT.mm SECONDS SEED [MAXW] [PLATEAU] [STALL]
env:   RESYNTH_MAXIN (14), THREADS (2), STRIDE (1), CAREBITS (path to libcarebits.so),
       MAXOUT (4), ANNEAL (0 = off): temperature T for uphill moves. When a window has no
       smaller replacement, with probability PLATEAU it is re-synthesised with random
       solver phases at its own size, or (ANNEAL > 0, half of those times) at one gate
       more; a move that raises the live count by d is accepted with probability
       exp(-d / T). The best program so far is kept and restored after STALL windows.
       RESUB (0 = off): probability that a step is a global resubstitution instead of a
       window: an op v is replaced by an existing value u, or by AND/OR(u, w) of two existing
       values, anywhere in the program outside v's fan-out cone, when the replacement agrees
       with v on every care vector where v is observable (complete don't-cares, computed by
       cb_resub). Accepted if the live count drops, or stays equal (plateau move, with
       probability PLATEAU).
"""
import ctypes, os, random, subprocess, sys, time
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from resynth import SSA, pick_window, window_io, synth, splice, live_count, parse  # noqa


def load_lib():
    path = os.environ.get("CAREBITS", "/tmp/libcarebits.so")
    src = os.path.join(HERE, "carebits.cpp")
    if not os.path.exists(path) or os.path.getmtime(path) < os.path.getmtime(src):
        subprocess.check_call(["g++", "-O3", "-march=native", "-shared", "-fPIC", "-pthread",
                               "-o", path, src])
    lib = ctypes.CDLL(path)
    lib.cb_new.restype = ctypes.c_void_p
    lib.cb_new.argtypes = [ctypes.c_int] * 3
    lib.cb_rows.restype = ctypes.c_long
    lib.cb_rows.argtypes = [ctypes.c_void_p]
    I = np.ctypeslib.ndpointer(np.int32, flags="C")
    U = np.ctypeslib.ndpointer(np.uint32, flags="C")
    D = np.ctypeslib.ndpointer(np.float64, flags="C")
    lib.cb_eval.restype = ctypes.c_int
    lib.cb_eval.argtypes = [ctypes.c_void_p, ctypes.c_int, I, I, I, ctypes.c_int, ctypes.c_int]
    lib.cb_analyze.restype = ctypes.c_long
    lib.cb_analyze.argtypes = [ctypes.c_void_p, ctypes.c_int, I, I, I, ctypes.c_int, ctypes.c_int, I,
                               ctypes.c_int, I, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                               ctypes.c_long, U, U]
    lib.cb_resub.restype = ctypes.c_long
    lib.cb_resub.argtypes = [ctypes.c_void_p, ctypes.c_int, I, I, I, ctypes.c_int, ctypes.c_int,
                             ctypes.c_int, ctypes.c_long, I, I, I]
    lib.cb_observe.restype = None
    lib.cb_observe.argtypes = [ctypes.c_void_p, ctypes.c_int, I, I, I, ctypes.c_int, ctypes.c_int,
                               ctypes.c_int, D]
    return lib


class Care:
    def __init__(self, n, pre, threads):
        self.lib = load_lib()
        cols, h = pre if pre else (0, 0)
        self.h = self.lib.cb_new(n, cols, h)
        self.rows = self.lib.cb_rows(self.h)
        self.threads = threads

    @staticmethod
    def arrays(s):
        kind = np.array([1 if k == "max" else 0 for k, _, _ in s.ops], dtype=np.int32)
        a = np.array([x for _, x, _ in s.ops], dtype=np.int32)
        b = np.array([y for _, _, y in s.ops], dtype=np.int32)
        return kind, a, b

    def eval(self, s):
        """Evaluate s on every care vector (kept for analyze/observe); True iff correct."""
        self.cur = (s,) + self.arrays(s)
        return bool(self.lib.cb_eval(self.h, len(s.ops), *self.cur[1:], s.out, self.threads))

    def analyze(self, ins, outs, stride=1, phase=0):
        s, kind, a, b = self.cur
        m, o = len(ins), len(outs)
        maxp = 1 << m
        codes = np.zeros(maxp, dtype=np.uint32)
        bad = np.zeros(maxp, dtype=np.uint32)
        cnt = self.lib.cb_analyze(self.h, len(s.ops), kind, a, b, s.out, m, np.array(ins, dtype=np.int32),
                                  o, np.array(outs, dtype=np.int32), stride, phase, self.threads, maxp,
                                  codes, bad)
        assert cnt >= 0
        combos = [tuple((c >> j) & 1 for j in range(o)) for c in range(1 << o)]
        patterns, allowed = [], []
        for q, bb in zip(codes[:cnt].tolist(), bad[:cnt].tolist()):
            patterns.append(tuple((q >> j) & 1 for j in range(m)))
            allowed.append(set(c for ci, c in enumerate(combos) if not (bb >> ci) & 1))
        return patterns, allowed

    def resub(self, v, pairs=True, maxres=256):
        s, kind, a, b = self.cur
        rt = np.zeros(maxres, dtype=np.int32)
        ru = np.zeros(maxres, dtype=np.int32)
        rw = np.zeros(maxres, dtype=np.int32)
        cnt = self.lib.cb_resub(self.h, len(s.ops), kind, a, b, s.out, v, int(pairs), maxres, rt, ru, rw)
        return list(zip(rt[:cnt].tolist(), ru[:cnt].tolist(), rw[:cnt].tolist()))

    def observe(self, stride):
        s, kind, a, b = self.cur
        frac = np.zeros(len(s.ops), dtype=np.float64)
        self.lib.cb_observe(self.h, len(s.ops), kind, a, b, s.out, stride, self.threads, frac)
        return frac


def replace_op(s, v, t, u, w):
    """SSA s with value v replaced by value u (t = 0) or by AND/OR(u, w) (t = 1/2), re-sorted
    topologically (u, w are outside v's fan-out cone, so there is no cycle) and DCE'd."""
    import heapq
    n = s.n
    alias = {v: u} if t == 0 else {}
    nodes = {}
    for i, (kind, a, b) in enumerate(s.ops):
        x = n + i
        if x == v and t != 0:
            nodes[x] = ("min" if t == 1 else "max", u, w)
        elif x != v:
            nodes[x] = (kind, alias.get(a, a), alias.get(b, b))
    out = alias.get(s.out, s.out)
    deps = {x: set(d for d in (a, b) if d >= n) for x, (_, a, b) in nodes.items()}
    users = {x: [] for x in nodes}
    for x, d in deps.items():
        for y in d:
            users[y].append(x)
    indeg = {x: len(d) for x, d in deps.items()}
    heap = [x for x, d in indeg.items() if d == 0]
    heapq.heapify(heap)
    newid, ops = {}, []
    while heap:
        x = heapq.heappop(heap)
        kind, a, b = nodes[x]
        ops.append((kind, newid.get(a, a), newid.get(b, b)))
        newid[x] = n + len(ops) - 1
        for y in users[x]:
            indeg[y] -= 1
            if indeg[y] == 0:
                heapq.heappush(heap, y)
    assert len(ops) == len(nodes), "cycle in resubstitution"
    q = SSA(n, ops, newid.get(out, out), s.pre)
    return SSA.from_prog(q.to_prog("tmp", []))


def main():
    src, dst, secs, seed = sys.argv[1], sys.argv[2], float(sys.argv[3]), int(sys.argv[4])
    maxw = int(sys.argv[5]) if len(sys.argv) > 5 else 14
    plateau = float(sys.argv[6]) if len(sys.argv) > 6 else 0.3
    stall = int(sys.argv[7]) if len(sys.argv) > 7 else 1500
    maxin = int(os.environ.get("RESYNTH_MAXIN", "14"))
    maxout = int(os.environ.get("MAXOUT", "4"))
    threads = int(os.environ.get("THREADS", "2"))
    stride = int(os.environ.get("STRIDE", "1"))
    anneal = float(os.environ.get("ANNEAL", "0"))
    resub_p = float(os.environ.get("RESUB", "0"))
    resubs = resub_moves = 0
    rng = random.Random(seed)
    p0 = parse(open(src).read())
    assert p0.spec == "median"
    s = SSA.from_prog(p0)
    t_init = time.time()
    care = Care(p0.n, p0.pre, threads)
    assert care.eval(s), "input program is not a median program on the care set"
    cur, _ = live_count(s)
    best, best_s = cur, s
    print(f"start: live={cur} care_vectors={care.rows} maxw={maxw} maxin={maxin} plateau={plateau} "
          f"stall={stall} stride={stride} threads={threads} anneal={anneal} (care set built in "
          f"{time.time() - t_init:.1f}s)", flush=True)
    t0 = time.time()
    tries = since_best = moves = rejected = 0
    weights = None
    last_report = time.time()
    obs_stride = max(1, int(care.rows / 64 / 64 / 256))   # ~256 blocks for observability
    while time.time() - t0 < secs:
        if time.time() - last_report > 300:
            print(f"[{time.time() - t0:7.1f}s] progress: best={best} cur={cur} windows={tries} "
                  f"plateau_moves={moves} rejected={rejected} resubs={resubs} resub_moves={resub_moves}",
                  flush=True)
            last_report = time.time()
        if since_best > stall and cur >= best or cur > best + 4 * max(anneal, 0.25):
            s, cur, since_best = best_s, best, 0
            care.eval(s)
            weights = None
        if weights is None or tries % 64 == 0:
            weights = 1.0 - care.observe(obs_stride) + 0.02
        if resub_p > 0 and rng.random() < resub_p:
            v = s.n + rng.choices(range(len(s.ops)), weights=weights[: len(s.ops)])[0]
            cands = care.resub(v)
            resubs += 1
            rng.shuffle(cands)
            done = False
            for (t, u, w) in cands[:24]:
                cand = replace_op(s, v, t, u, w)
                lc, _ = live_count(cand)
                if lc > cur or (lc == cur and rng.random() >= plateau):
                    continue
                if not care.eval(cand):
                    rejected += 1
                    care.eval(s)
                    continue
                if lc < cur:
                    print(f"[{time.time() - t0:7.1f}s] resub op {v} -> {('copy', 'AND', 'OR')[t]}({u}, {w}): "
                          f"live {cur} -> {lc}", flush=True)
                s, cur, weights, done = cand, lc, None, True
                resub_moves += 1
                break
            if done and cur < best:
                best, best_s, since_best = cur, s, 0
                open(dst, "w").write(s.to_prog(p0.name.split("-")[0] + "-resynth3", p0.comments + [
                    f"resynth3.py checkpoint: live {cur}, seed {seed}"]).to_text())
            since_best += 1
            continue
        users = s.users()
        size = rng.randint(3, maxw)
        seed_op = rng.choices(range(len(s.ops)), weights=weights[: len(s.ops)])[0]

        class R:
            def randrange(self_, a, b=None):
                return seed_op if b is None and a == len(s.ops) else rng.randrange(a, b) if b else rng.randrange(a)

            def __getattr__(self_, name):
                return getattr(rng, name)
        win = pick_window(s, users, size, R())
        if not win:
            continue
        ins, outs = window_io(s, users, win)
        if len(ins) > maxin or not outs or len(outs) > maxout:
            continue
        tries += 1
        since_best += 1
        patterns, allowed = care.analyze(ins, outs, stride, rng.randrange(stride))
        if not patterns:     # the window outputs never matter: any circuit will do
            patterns, allowed = [tuple([0] * len(ins))], [set([tuple([0] * len(outs))])]
        found = None
        for g in range(len(win) - 1, 0, -1):
            res = synth(patterns, allowed, len(outs), len(ins), g)
            if res is None:
                break
            found = res
        plateau_move = False
        if found is None:
            if rng.random() >= plateau:
                continue
            up = 1 if anneal > 0 and rng.random() < 0.5 else 0
            found = synth(patterns, allowed, len(outs), len(ins), len(win) + up, rng=rng)
            if found is None:
                continue
            plateau_move = True
        cand = splice(s, win, ins, outs, *found)
        cand = SSA.from_prog(cand.to_prog("tmp", []))
        lc, _ = live_count(cand)
        if lc > cur and (anneal <= 0 or rng.random() >= np.exp(-(lc - cur) / anneal)):
            continue
        if not care.eval(cand):
            rejected += 1
            care.eval(s)
            continue
        s = cand
        weights = None
        moves += plateau_move
        if lc < cur:
            print(f"[{time.time() - t0:7.1f}s] window {len(win)} ops, {len(ins)} in, {len(outs)} out "
                  f"-> {len(found[0])} gates: live {cur} -> {lc}", flush=True)
        cur = lc
        if cur < best:
            best, best_s, since_best = cur, s, 0
            open(dst, "w").write(s.to_prog(p0.name.split("-")[0] + "-resynth3", p0.comments + [
                f"resynth3.py checkpoint: live {cur}, seed {seed}"]).to_text())
    p = best_s.to_prog(p0.name.split("-")[0] + "-resynth3", p0.comments + [
        f"resynth3.py: ODC-weighted windows <= {maxw} ops / {maxin} inputs, plateau moves p={plateau}, "
        f"from {os.path.basename(src)} (live {live_count(SSA.from_prog(p0))[0]} -> {best}), seed {seed}, "
        f"{secs:.0f}s."])
    assert care.eval(SSA.from_prog(p)), "final program failed verification"
    open(dst, "w").write(p.to_text())
    print(f"done: live={best} windows tried={tries} plateau_moves={moves} rejected={rejected} "
          f"resubs={resubs} resub_moves={resub_moves} "
          f"({time.time() - t0:.0f}s)")


if __name__ == "__main__":
    main()
