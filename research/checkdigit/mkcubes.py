#!/usr/bin/env python3
"""Symmetry cubes for a length-4 code over q symbols with one check symbol that detects all single errors,
adjacent transpositions and twin errors (CNF from cd_cnf.py, words ordered by itertools.product).

Lemma (why the cubes cover every code).  In such a code every slice permutation along positions (3,4),
sigma_ab(c) = the check symbol of (a, b, c), has no 2-cycle (transposition at 3,4) and exactly one fixed point
(twin at 3,4 allows at most one per slice; there are q^2 twin codewords (a, b, c, c) in total because for each
(a, c) exactly one b completes the line, so every slice has exactly one).  Relabelling all symbols by one
permutation pi keeps every error class, so pick any symbol s and choose pi with pi(s) = 0 that writes
sigma_ss in canonical cycle form: the cycle through 0 first as (0 1 .. L0-1), the other cycles after it in
decreasing length on consecutive labels.  Each cube fixes sigma_00 to one canonical form; together they list
every (cycle type, length of the cycle through 0).  `check_cover` re-derives that list by brute force.
usage: mkcubes.py BASE.cnf OUTDIR q        (writes one CNF per cube)
       mkcubes.py --check-cover q          (brute-force check that the cube list covers every sigma)"""
import itertools, os, sys


def parts(n, mn):
    if n == 0:
        yield []
        return
    for k in range(mn, n + 1):
        for rest in parts(n - k, k):
            yield [k] + rest


def cubes(q):
    out = []
    for p in parts(q - 1, 3):           # exactly one fixed point, no 2-cycles
        p = p + [1]
        for L0 in sorted(set(p)):
            others = list(p)
            others.remove(L0)
            sigma, nxt = [None] * q, 0
            for L in [L0] + sorted(others, reverse=True):
                cyc = list(range(nxt, nxt + L))
                nxt += L
                for i, c in enumerate(cyc):
                    sigma[c] = cyc[(i + 1) % L]
            out.append(('c' + '-'.join(map(str, [L0] + sorted(others, reverse=True))), sigma))
    return out


def signature(sigma, s):
    """(length of the cycle through s, sorted cycle lengths) -- invariant under relabelling that maps s to 0."""
    seen, lens, l0 = set(), [], None
    for start in range(len(sigma)):
        if start in seen:
            continue
        cyc, x = [], start
        while x not in seen:
            seen.add(x); cyc.append(x); x = sigma[x]
        lens.append(len(cyc))
        if s in cyc:
            l0 = len(cyc)
    return l0, tuple(sorted(lens))


def cycles(sigma, first):
    seen, out = set(), []
    for start in [first] + list(range(len(sigma))):
        if start in seen:
            continue
        cyc, x = [], start
        while x not in seen:
            seen.add(x); cyc.append(x); x = sigma[x]
        out.append(cyc)
    return out


def relabel(sigma, s, target):
    """pi aligning the cycles of sigma (cycle through s first, starting at s) with those of target (through 0)."""
    src = cycles(sigma, s)
    src = [src[0]] + sorted(src[1:], key=len, reverse=True)
    dst = cycles(target, 0)
    dst = [dst[0]] + sorted(dst[1:], key=len, reverse=True)
    pi = [None] * len(sigma)
    for a, b in zip(src, dst):
        assert len(a) == len(b)
        for x, y in zip(a, b):
            pi[x] = y
    return pi


def check_cover(q):
    sigs = {}
    for name, sg in cubes(q):
        sigs[signature(sg, 0)] = name
    canon = dict(cubes(q))
    n = 0
    for sigma in itertools.permutations(range(q)):
        fixed = sum(sigma[c] == c for c in range(q))
        if fixed != 1 or any(sigma[sigma[c]] == c != sigma[c] for c in range(q)):
            continue
        for s in range(q):
            sig = signature(sigma, s)
            if sig not in sigs:
                raise SystemExit(f"uncovered sigma={sigma} s={s}")
            # explicit relabelling pi with pi(s) = 0 and pi sigma pi^-1 = the cube's sigma_00
            target = canon[sigs[sig]]
            pi = relabel(sigma, s, target)
            assert pi[s] == 0 and all(pi[sigma[c]] == target[pi[c]] for c in range(q))
        n += 1
    print(f"q={q}: all {n} admissible sigma, every choice of s, fall in {len(sigs)} cubes")


if __name__ == "__main__":
    if sys.argv[1] == "--check-cover":
        check_cover(int(sys.argv[2]))
        sys.exit()
    base, outdir, q = sys.argv[1], sys.argv[2], int(sys.argv[3])
    lines = open(base).read().split('\n')
    hi = next(i for i, l in enumerate(lines) if l.startswith('p cnf'))
    nv, nc = map(int, lines[hi].split()[2:4])
    body = '\n'.join(lines[hi + 1:])
    os.makedirs(outdir, exist_ok=True)
    for name, sigma in cubes(q):
        units = [1 + c * q + sigma[c] for c in range(q)]   # word (0, 0, c, sigma[c])
        with open(f"{outdir}/{name}.cnf", "w") as f:
            f.write(f"p cnf {nv} {nc + q}\n" + body.rstrip('\n') + '\n' + ''.join(f"{u} 0\n" for u in units))
        print(name, sigma)
