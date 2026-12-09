#!/usr/bin/env python3
"""Monthly ward roster as CNF / WCNF (the probe research/nondev/probes4/p13_roster.py, written out).

25 nurses x 31 days x {D, E, N, OFF}: one shift a day, headcount per shift (D >= 5, E >= 5,
N >= 4), no N->D / N->E / E->D, at most 3 nights in a row, 2 OFF after a night block,
8-10 OFF days a month. Cardinalities by sequential counter (Sinz 2005), as in the probe:
79,050 variables, 159,641 clauses.

usage: roster_cnf.py cnf  OUT.cnf             the probe's formula (satisfiable)
       roster_cnf.py tight OUT.cnf            headcount raised to D, E >= 7, N >= 6 (unsatisfiable
                                              with 25 nurses: 20 on duty x 31 days > 25 x 31 - 8 x 25)
       roster_cnf.py wcnf OUT.wcnf            the tight roster as MaxSAT: headcount soft (weight 10 per
                                              missing nurse-shift, totalizer outputs), 4 requested OFF
                                              days per nurse soft (weight 1); same instance as
                                              crates/satkit/tests/roster.rs
"""
import sys

N, D, S = 25, 31, 4
DD, EE, NN, OFF = range(4)


def build(mode):
    nv = 0

    def new():
        nonlocal nv
        nv += 1
        return nv

    x = [[[new() for s in range(S)] for d in range(D)] for n in range(N)]
    hard, soft = [], []

    def atmost(lits, k, out):
        if k >= len(lits):
            return
        if k == 0:
            for l in lits:
                out.append([-l])
            return
        n = len(lits)
        s = [[new() for j in range(k)] for i in range(n)]
        out.append([-lits[0], s[0][0]])
        for j in range(1, k):
            out.append([-s[0][j]])
        for i in range(1, n):
            out.append([-lits[i], s[i][0]])
            out.append([-s[i - 1][0], s[i][0]])
            for j in range(1, k):
                out.append([-lits[i], -s[i - 1][j - 1], s[i][j]])
                out.append([-s[i - 1][j], s[i][j]])
            out.append([-lits[i], -s[i - 1][k - 1]])

    def atleast(lits, k, out):
        atmost([-l for l in lits], len(lits) - k, out)

    for n in range(N):
        for d in range(D):
            hard.append(x[n][d][:])
            atmost(x[n][d], 1, hard)
            if d + 1 < D:
                hard += [[-x[n][d][NN], -x[n][d + 1][DD]], [-x[n][d][NN], -x[n][d + 1][EE]], [-x[n][d][EE], -x[n][d + 1][DD]]]
            if d + 3 < D:
                hard.append([-x[n][d + i][NN] for i in range(4)])
            if d + 2 < D:
                hard.append([-x[n][d][NN], x[n][d + 1][NN], x[n][d + 1][OFF]])
                hard.append([-x[n][d][NN], x[n][d + 1][NN], x[n][d + 2][OFF]])
        offs = [x[n][d][OFF] for d in range(D)]
        atleast(offs, 8, hard)
        atmost(offs, 10, hard)
    need = [(DD, 5), (EE, 5), (NN, 4)] if mode == 'cnf' else [(DD, 7), (EE, 7), (NN, 6)]
    for d in range(D):
        for s, k in need:
            lits = [x[n][d][s] for n in range(N)]
            if mode == 'wcnf':
                # Totalizer in both directions: out[j] <-> at least j+1 nurses on the shift,
                # so a false out[j] is a real empty slot.
                outs = totalizer(lits, k, hard, new)
                for j in range(k):
                    soft.append((10, [outs[j]]))
            else:
                atleast(lits, k, hard)
    if mode == 'wcnf':
        for n in range(N):
            for i in range(4):
                soft.append((1, [x[n][(n * 7 + i * 8) % D][OFF]]))
    return nv, hard, soft


def totalizer(lits, limit, out, new):
    """Outputs o[j] <-> at least j+1 of lits, for j < min(len, limit) (both directions)."""
    if len(lits) == 1:
        return [lits[0]]
    mid = len(lits) // 2
    lo, ro = totalizer(lits[:mid], limit, out, new), totalizer(lits[mid:], limit, out, new)
    o = [new() for _ in range(min(len(lits), limit))]
    for a in range(len(lo) + 1):
        for b in range(len(ro) + 1):
            s = a + b
            if 1 <= s <= len(o):
                out.append(([-lo[a - 1]] if a else []) + ([-ro[b - 1]] if b else []) + [o[s - 1]])
            s = a + b + 1
            if s <= len(o):
                out.append(([lo[a]] if a < len(lo) else []) + ([ro[b]] if b < len(ro) else []) + [-o[s - 1]])
    return o


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ('cnf', 'tight', 'wcnf'):
        sys.exit(__doc__)
    mode, path = sys.argv[1], sys.argv[2]
    nv, hard, soft = build(mode)
    with open(path, 'w') as f:
        if mode == 'wcnf':
            f.write(f'c roster {mode}: {nv} variables, {len(hard)} hard, {len(soft)} soft\n')
            for c in hard:
                f.write('h ' + ' '.join(map(str, c)) + ' 0\n')
            for w, c in soft:
                f.write(f'{w} ' + ' '.join(map(str, c)) + ' 0\n')
        else:
            f.write(f'p cnf {nv} {len(hard)}\n')
            for c in hard:
                f.write(' '.join(map(str, c)) + ' 0\n')
    print(f'roster {mode}: {nv:,} variables, {len(hard):,} hard clauses, {len(soft):,} soft clauses', file=sys.stderr)


if __name__ == '__main__':
    main()
