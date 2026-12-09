#!/usr/bin/env python3
"""resynth: SAT window resynthesis of min/max programs (loop B of candidates/CANDIDATES.md 2.3).

Repeatedly cut a small convex window (a few ops) out of the program, collect the 0-1
patterns its inputs actually take on the admissible input set (care set), and ask a SAT
solver for a smaller AND/OR circuit that reproduces the window outputs on exactly those
patterns. A replacement is spliced in only if the whole program still verifies on the
care set. Because every circuit is monotone, checking the two weight slices around the
median is enough, and the 0-1 principle lifts the result to all ordered inputs; the Rust
verifier re-checks the final kernel exhaustively.

usage: resynth.py IN.mm OUT.mm SECONDS SEED [max_window]
"""
import os, random, sys, time
import numpy as np
from pysat.solvers import Cadical153

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "tools"))
from mmlib import Prog, parse  # noqa: E402


# ----------------------------------------------------------------------------- care set
def care_vectors(n, pre):
    """Admissible 0-1 inputs on the two slices around the median, as a bool matrix."""
    k = (n + 1) // 2
    if pre is None:
        codes = np.arange(1 << n, dtype=np.int64)
        w = np.zeros(codes.shape, dtype=np.int8)
        for j in range(n):
            w += ((codes >> j) & 1).astype(np.int8)
        codes = codes[(w == k - 1) | (w == k)]
        return ((codes[:, None] >> np.arange(n)) & 1).astype(bool)
    cols, h = pre
    import itertools
    rows = []
    for st in itertools.product(range(h + 1), repeat=cols):
        if sum(st) in (k - 1, k):
            v = []
            for s in st:
                v += [False] * (h - s) + [True] * s
            rows.append(v)
    return np.array(rows, dtype=bool)


class SSA:
    """Program as SSA ops: values 0..n-1 inputs, value n+i = op i = (kind, a, b)."""

    def __init__(self, n, ops, out, pre):
        self.n, self.ops, self.out, self.pre = n, ops, out, pre

    @staticmethod
    def from_prog(p):
        q = p.to_ssa()
        ops = []
        for a, b, mn, mx in q.instrs:
            ops.append(("min" if mn is not None else "max", a, b))
        return SSA(p.n, ops, q.outputs[0], p.pre)

    def to_prog(self, name, comments):
        instrs = []
        for i, (kind, a, b) in enumerate(self.ops):
            d = self.n + i
            instrs.append((a, b, d, None) if kind == "min" else (a, b, None, d))
        return Prog(self.n, instrs, [self.out], name, self.pre, "median", comments).dce()

    def eval(self, XP):
        """XP: (n, words) uint64 bit-packed care set -> (values, words) uint64."""
        V = np.empty((self.n + len(self.ops), XP.shape[1]), dtype=np.uint64)
        V[: self.n] = XP
        for i, (kind, a, b) in enumerate(self.ops):
            np.bitwise_and(V[a], V[b], out=V[self.n + i]) if kind == "min" else np.bitwise_or(V[a], V[b], out=V[self.n + i])
        return V

    def eval_forced(self, XP, forced):
        """Final output when the values in `forced` (id -> 0/1) are replaced by constants."""
        V = np.empty((self.n + len(self.ops), XP.shape[1]), dtype=np.uint64)
        V[: self.n] = XP
        ones = np.full(XP.shape[1], ~np.uint64(0), dtype=np.uint64)
        zeros = np.zeros(XP.shape[1], dtype=np.uint64)
        for v, c in forced.items():
            if v < self.n:
                V[v] = ones if c else zeros
        for i, (kind, a, b) in enumerate(self.ops):
            d = self.n + i
            if d in forced:
                V[d] = ones if forced[d] else zeros
            elif kind == "min":
                np.bitwise_and(V[a], V[b], out=V[d])
            else:
                np.bitwise_or(V[a], V[b], out=V[d])
        return V[self.out]

    def users(self):
        u = [[] for _ in range(self.n + len(self.ops))]
        for i, (_, a, b) in enumerate(self.ops):
            u[a].append(self.n + i); u[b].append(self.n + i)
        return u


# ----------------------------------------------------------------------------- windows
def pick_window(s, users, size, rng):
    n = s.n
    seed = n + rng.randrange(len(s.ops))
    win = {seed}
    frontier = [seed]
    cone = rng.random() < 0.5      # fan-in cone of one value, or a random connected blob
    while len(win) < size and frontier:
        v = frontier.pop(0 if cone else rng.randrange(len(frontier)))
        nb = [x for x in s.ops[v - n][1:] if x >= n] + ([] if cone else users[v])
        rng.shuffle(nb)
        for x in nb:
            if x not in win and len(win) < size:
                win.add(x); frontier.append(x)
    # convexity: no path win -> outside -> win
    lo = min(win)
    hi = max(win)
    reach = set()
    for v in sorted(win):
        for u in users[v]:
            if u not in win:
                reach.add(u)
    for v in range(lo, hi + 1):
        if v in reach and v not in win:
            for u in users[v]:
                reach.add(u)
    if any(v in reach for v in win):
        return None
    return sorted(win)


def window_io(s, users, win):
    ws = set(win)
    ins = []
    for v in win:
        for x in s.ops[v - s.n][1:]:
            if x not in ws and x not in ins:
                ins.append(x)
    outs = [v for v in win if v == s.out or any(u not in ws for u in users[v])]
    return ins, outs


# ----------------------------------------------------------------------------- exact synth
BUDGET = int(os.environ.get("RESYNTH_BUDGET", "200000"))


def synth(patterns, allowed, n_out, m, g, budget_conflicts=None, rng=None):
    """Multi-output AND/OR circuit with at most g gates over m inputs whose outputs, on each
    input pattern p, form one of the combos in allowed[p] (a set of n_out-bit tuples; with
    observability don't-cares this is larger than the single current combo). Returns ops
    [(kind, a, b)] on node ids (0..m-1 inputs, m.. gates) and output node ids, or None."""
    P = len(patterns)
    top = [0]

    def new():
        top[0] += 1
        return top[0]

    cl = []
    N = m + g
    l = {i: {a: new() for a in range(i - 1)} for i in range(m, N)}
    r = {i: {b: new() for b in range(1, i)} for i in range(m, N)}
    t = {i: new() for i in range(m, N)}
    x = {i: [new() for _ in range(P)] for i in range(m, N)}
    Lv = {i: [new() for _ in range(P)] for i in range(m, N)}
    Rv = {i: [new() for _ in range(P)] for i in range(m, N)}

    def val(node, p):
        return bool(patterns[p][node]) if node < m else x[node][p]

    def lit_eq(sel, var, node, p):
        v = val(node, p)
        if isinstance(v, bool):
            cl.append([-sel, var if v else -var])
        else:
            cl.append([-sel, -var, v]); cl.append([-sel, var, -v])

    for i in range(m, N):
        lv, rv = list(l[i].values()), list(r[i].values())
        cl.append(lv); cl.append(rv)
        for a, b in [(a, b) for a in lv for b in lv if a < b]:
            cl.append([-a, -b])
        for a, b in [(a, b) for a in rv for b in rv if a < b]:
            cl.append([-a, -b])
        for a, la in l[i].items():
            for b, rb in r[i].items():
                if b <= a:
                    cl.append([-la, -rb])
        for p in range(P):
            for a, la in l[i].items():
                lit_eq(la, Lv[i][p], a, p)
            for b, rb in r[i].items():
                lit_eq(rb, Rv[i][p], b, p)
            y, u, w, ti = x[i][p], Lv[i][p], Rv[i][p], t[i]
            cl += [[ti, -y, u], [ti, -y, w], [ti, y, -u, -w], [-ti, y, -u], [-ti, y, -w], [-ti, -y, u, w]]
        if i + 1 < N:   # colex order of adjacent independent gates
            j = i + 1
            for v, rjv in r[j].items():
                if v == i:
                    continue
                for w, riw in r[i].items():
                    if w > v:
                        cl.append([-rjv, -riw])
    osel = []
    Y = []
    for j in range(n_out):
        cands = {node: new() for node in range(N)}
        cl.append(list(cands.values()))
        y = [new() for _ in range(P)]
        for node, sv in cands.items():
            for p in range(P):
                lit_eq(sv, y[p], node, p)
        osel.append(cands)
        Y.append(y)
    all_combos = [tuple((c >> j) & 1 for j in range(n_out)) for c in range(1 << n_out)]
    for p in range(P):
        for c in all_combos:
            if c not in allowed[p]:
                cl.append([(-Y[j][p] if c[j] else Y[j][p]) for j in range(n_out)])
    with Cadical153(bootstrap_with=cl) as S:
        if rng is not None:   # random phases: a different solution each call (plateau moves)
            S.set_phases([v if rng.random() < 0.5 else -v for v in range(1, top[0] + 1)])
        S.conf_budget(budget_conflicts or BUDGET)
        res = S.solve_limited()
        if not res:
            return None
        model = set(v for v in S.get_model() if v > 0)
    ops = []
    for i in range(m, N):
        a = [k for k, v in l[i].items() if v in model][0]
        b = [k for k, v in r[i].items() if v in model][0]
        ops.append(("max" if t[i] in model else "min", a, b))
    outs = [[k for k, v in c.items() if v in model][0] for c in osel]
    return ops, outs


# ----------------------------------------------------------------------------- splice
def splice(s, win, ins, outs, new_ops, new_outs):
    """Replace window ops by new_ops (on window-input ids 0..m-1, gates m..) and re-sort
    the whole program topologically."""
    m = len(ins)
    ws = set(win)
    # symbolic nodes: ("in", i), ("old", v), ("new", k)
    def ref_old(v):
        if v < s.n:
            return ("in", v)
        if v in ws:
            return ("new", out_map[v])
        return ("old", v)
    out_map = {}
    for o, no in zip(outs, new_outs):
        out_map[o] = None if no < m else no - m
        if no < m:
            out_map[o] = ("alias", ins[no])
    def resolve(v):
        r = ref_old(v)
        if r[0] == "new" and isinstance(r[1], tuple):   # window output aliased to an input
            return resolve(r[1][1])
        return r
    nodes = {}
    for v in range(s.n, s.n + len(s.ops)):
        if v in ws:
            continue
        kind, a, b = s.ops[v - s.n]
        nodes[("old", v)] = (kind, resolve(a), resolve(b), v)
    for k, (kind, a, b) in enumerate(new_ops):
        ra = resolve(ins[a]) if a < m else ("new", a - m)
        rb = resolve(ins[b]) if b < m else ("new", b - m)
        nodes[("new", k)] = (kind, ra, rb, win[-1] + k / 1000.0)
    # Kahn's algorithm, ties broken by original position
    import heapq
    deps = {key: [d for d in val[1:3] if d[0] != "in"] for key, val in nodes.items()}
    indeg = {key: len(set(d)) for key, d in deps.items()}
    users = {key: [] for key in nodes}
    for key, d in deps.items():
        for x in set(d):
            users[x].append(key)
    heap = [(nodes[k][3], k) for k, d in indeg.items() if d == 0]
    heapq.heapify(heap)
    newid = {}
    ops = []
    while heap:
        _, key = heapq.heappop(heap)
        kind, a, b, _ = nodes[key]
        ra = a[1] if a[0] == "in" else newid[a]
        rb = b[1] if b[0] == "in" else newid[b]
        ops.append((kind, ra, rb))
        newid[key] = s.n + len(ops) - 1
        for u in users[key]:
            indeg[u] -= 1
            if indeg[u] == 0:
                heapq.heappush(heap, (nodes[u][3], u))
    assert len(ops) == len(nodes), "cycle after splice"
    o = resolve(s.out)
    return SSA(s.n, ops, o[1] if o[0] == "in" else newid[o], s.pre)


def live_count(s):
    p = s.to_prog("tmp", [])
    return p.live_ops(), p


def main():
    src, dst, secs, seed = sys.argv[1], sys.argv[2], float(sys.argv[3]), int(sys.argv[4])
    maxw = int(sys.argv[5]) if len(sys.argv) > 5 else 9
    maxin = int(os.environ.get("RESYNTH_MAXIN", "12"))
    rng = random.Random(seed)
    p0 = parse(open(src).read())
    s = SSA.from_prog(p0)
    X = care_vectors(p0.n, p0.pre)
    k = (p0.n + 1) // 2
    nvec = X.shape[0]
    pack = lambda B: np.packbits(B, axis=-1, bitorder="little").view(np.uint8)
    pad = (-nvec) % 64
    def to_words(B):   # (rows, nvec) bool -> (rows, words) uint64
        B = np.concatenate([B, np.zeros((B.shape[0], pad), dtype=bool)], axis=1)
        return np.packbits(B, axis=1, bitorder="little").view(np.uint64)
    XP = to_words(X.T)
    want = to_words((X.sum(axis=1) >= k)[None, :])[0]
    # optional sample for window analysis (patterns, don't-cares); every splice is still
    # verified on the full care set, so sampling only costs rejected candidates
    sample = int(os.environ.get("RESYNTH_SAMPLE", "0"))
    if sample and sample < nvec:
        sel = np.random.default_rng(seed).choice(nvec, sample, replace=False)
        sel.sort()
        Xs = X[sel]
        XP_full, want_full, nvec_full = XP, want, nvec
        nvec = sample
        pad = (-nvec) % 64
        XP = to_words(Xs.T)
        want = to_words((Xs.sum(axis=1) >= k)[None, :])[0]
    else:
        XP_full, want_full = XP, want
    del X
    best, _ = live_count(s)
    print(f"start: live={best} care_vectors={nvec}", flush=True)
    unpack = lambda w: np.unpackbits(w.view(np.uint8), bitorder="little")[:nvec]
    t0 = time.time()
    tries = wins = 0
    last_report = time.time()
    while time.time() - t0 < secs:
        if time.time() - last_report > 300:
            print(f"[{time.time() - t0:7.1f}s] progress: live={best} windows={tries}", flush=True)
            last_report = time.time()
        V = s.eval(XP)
        users = s.users()
        size = rng.randint(3, maxw)
        win = pick_window(s, users, size, rng)
        if not win:
            continue
        ins, outs = window_io(s, users, win)
        if len(ins) > maxin or not outs or len(outs) > 4:
            continue
        tries += 1
        code = np.zeros(nvec, dtype=np.int32)
        for j, v in enumerate(ins):
            code |= unpack(V[v]).astype(np.int32) << j
        uniq, idx, inv = np.unique(code, return_index=True, return_inverse=True)
        patterns = [tuple((int(c) >> j) & 1 for j in range(len(ins))) for c in uniq]
        # observability don't-cares: for every forced output combo c, which care vectors
        # still get the right final answer?
        combos = [tuple((c >> j) & 1 for j in range(len(outs))) for c in range(1 << len(outs))]
        ok = []
        for c in combos:
            Fc = s.eval_forced(XP, dict(zip(outs, c)))
            ok.append(unpack(~(Fc ^ want)).astype(bool))
        allowed = [set() for _ in uniq]
        for ci, c in enumerate(combos):
            # pattern p allows c iff every vector with pattern p is still right
            bad = np.zeros(len(uniq), dtype=bool)
            np.logical_or.at(bad, inv, ~ok[ci])
            for p in np.nonzero(~bad)[0]:
                allowed[p].add(c)
        found = None
        for g in range(len(win) - 1, 0, -1):
            res = synth(patterns, allowed, len(outs), len(ins), g)
            if res is None:
                break
            found = res
        if found is None:
            continue
        cand = splice(s, win, ins, outs, *found)
        if not np.array_equal(cand.eval_forced(XP_full, {}), want_full):
            print("  rejected splice (full care-set check failed)", flush=True)
            continue
        lc, _ = live_count(cand)
        if lc < best or (lc == best and len(cand.ops) <= len(s.ops)):
            s = SSA.from_prog(cand.to_prog("tmp", []))
            if lc < best:
                wins += 1
                print(f"[{time.time() - t0:7.1f}s] window {len(win)} ops, {len(ins)} in, "
                      f"{len(outs)} out -> {len(found[0])} gates: live {best} -> {lc}", flush=True)
                # checkpoint (verified on the full care set above; the Rust verifier
                # re-checks before a kernel is committed)
                open(dst, "w").write(s.to_prog(p0.name.split("-")[0] + "-resynth", p0.comments + [
                    f"resynth.py checkpoint: live {lc}, seed {seed}"]).to_text())
            best = lc
    p = s.to_prog(p0.name.split("-")[0] + "-resynth", p0.comments + [
        f"resynth.py: SAT window resynthesis from {os.path.basename(src)} "
        f"(live {live_count(SSA.from_prog(p0))[0]} -> {best}), seed {seed}, {secs:.0f}s."])
    assert p.verify(), "final program failed verification"
    open(dst, "w").write(p.to_text())
    print(f"done: live={best} windows tried={tries} improvements={wins}")


if __name__ == "__main__":
    main()
