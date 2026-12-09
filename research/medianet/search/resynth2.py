#!/usr/bin/env python3
"""resynth2: resynth.py with three changes aimed at its local optima (OP-02).

1. Window seeds are drawn in proportion to each op's observability don't-care fraction (the
   share of care vectors on which the final answer does not depend on that op's value),
   refreshed every 64 windows, instead of uniformly.
2. Windows of 3..MAXW ops (default 18) and up to RESYNTH_MAXIN (default 16) window inputs.
3. Plateau moves: when no smaller replacement exists, with probability PLATEAU the window
   is re-synthesised at its own size with random solver phases and spliced in if the whole
   program still verifies; a restart from the best program happens after STALL windows
   without a new best. The best program is checkpointed on every improvement.

Every splice is checked on the full care set (both slices around the median) and the
final program is re-verified on all admissible 0-1 vectors (mmlib), so the result is
correct by the 0-1 principle; `medianet verify` re-checks it again before a commit.

usage: resynth2.py IN.mm OUT.mm SECONDS SEED [MAXW] [PLATEAU] [STALL]
"""
import os, random, sys, time
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from resynth import SSA, care_vectors, pick_window, window_io, synth, splice, live_count, parse  # noqa


def odc_weights(s, XP, want):
    """Per op: fraction of care vectors where the output ignores that op (+ small floor)."""
    n = s.n
    total = XP.shape[1] * 64
    w = np.zeros(len(s.ops))
    for i in range(len(s.ops)):
        v = n + i
        f0 = s.eval_forced(XP, {v: 0})
        f1 = s.eval_forced(XP, {v: 1})
        same = ~(f0 ^ f1)
        w[i] = sum(bin(int(x)).count("1") for x in same) / total
    return w + 0.02


def main():
    src, dst, secs, seed = sys.argv[1], sys.argv[2], float(sys.argv[3]), int(sys.argv[4])
    maxw = int(sys.argv[5]) if len(sys.argv) > 5 else 18
    plateau = float(sys.argv[6]) if len(sys.argv) > 6 else 0.3
    stall = int(sys.argv[7]) if len(sys.argv) > 7 else 1500
    maxin = int(os.environ.get("RESYNTH_MAXIN", "16"))
    rng = random.Random(seed)
    p0 = parse(open(src).read())
    s = SSA.from_prog(p0)
    X = care_vectors(p0.n, p0.pre)
    k = (p0.n + 1) // 2
    nvec = X.shape[0]
    pad = (-nvec) % 64

    def to_words(B):
        B = np.concatenate([B, np.zeros((B.shape[0], pad), dtype=bool)], axis=1)
        return np.packbits(B, axis=1, bitorder="little").view(np.uint64)
    XP = to_words(X.T)
    want = to_words((X.sum(axis=1) >= k)[None, :])[0]
    del X
    unpack = lambda w: np.unpackbits(w.view(np.uint8), bitorder="little")[:nvec]
    cur, _ = live_count(s)
    best, best_s = cur, s
    print(f"start: live={cur} care_vectors={nvec} maxw={maxw} plateau={plateau} stall={stall}", flush=True)
    t0 = time.time()
    tries = since_best = moves = 0
    weights = None
    last_report = time.time()
    while time.time() - t0 < secs:
        if time.time() - last_report > 300:
            print(f"[{time.time() - t0:7.1f}s] progress: best={best} cur={cur} windows={tries} "
                  f"plateau_moves={moves}", flush=True)
            last_report = time.time()
        if since_best > stall and cur >= best:
            s, cur, since_best = best_s, best, 0
            weights = None
        if weights is None or tries % 64 == 0:
            weights = odc_weights(s, XP, want)
        V = s.eval(XP)
        users = s.users()
        size = rng.randint(3, maxw)
        # ODC-weighted seed: temporarily wrap rng.randrange used by pick_window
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
        if len(ins) > maxin or not outs or len(outs) > 4:
            continue
        tries += 1
        since_best += 1
        code = np.zeros(nvec, dtype=np.int64)
        for j, v in enumerate(ins):
            code |= unpack(V[v]).astype(np.int64) << j
        uniq, inv = np.unique(code, return_inverse=True)
        patterns = [tuple((int(c) >> j) & 1 for j in range(len(ins))) for c in uniq]
        combos = [tuple((c >> j) & 1 for j in range(len(outs))) for c in range(1 << len(outs))]
        allowed = [set() for _ in uniq]
        for c in combos:
            Fc = s.eval_forced(XP, dict(zip(outs, c)))
            okc = unpack(~(Fc ^ want)).astype(bool)
            bad = np.zeros(len(uniq), dtype=bool)
            np.logical_or.at(bad, inv, ~okc)
            for p in np.nonzero(~bad)[0]:
                allowed[p].add(c)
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
            found = synth(patterns, allowed, len(outs), len(ins), len(win), rng=rng)
            if found is None:
                continue
            plateau_move = True
        cand = splice(s, win, ins, outs, *found)
        if not np.array_equal(cand.eval_forced(XP, {}), want):
            continue
        lc, _ = live_count(cand)
        if lc > cur:
            continue
        s = SSA.from_prog(cand.to_prog("tmp", []))
        weights = None
        moves += plateau_move
        if lc < cur:
            print(f"[{time.time() - t0:7.1f}s] window {len(win)} ops, {len(ins)} in, {len(outs)} out "
                  f"-> {len(found[0])} gates: live {cur} -> {lc}", flush=True)
        cur = lc
        if cur < best:
            best, best_s, since_best = cur, s, 0
            open(dst, "w").write(s.to_prog(p0.name.split("-")[0] + "-resynth2", p0.comments + [
                f"resynth2.py checkpoint: live {cur}, seed {seed}"]).to_text())
    p = best_s.to_prog(p0.name.split("-")[0] + "-resynth2", p0.comments + [
        f"resynth2.py: ODC-weighted windows <= {maxw} ops, plateau moves p={plateau}, from "
        f"{os.path.basename(src)} (live {live_count(SSA.from_prog(p0))[0]} -> {best}), seed {seed}, {secs:.0f}s."])
    assert p.verify(), "final program failed verification"
    open(dst, "w").write(p.to_text())
    print(f"done: live={best} windows tried={tries} plateau_moves={moves}")


if __name__ == "__main__":
    main()
