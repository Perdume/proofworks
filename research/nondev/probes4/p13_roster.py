# Probe 13: size of a monthly ward roster as SAT. 25 nurses x 31 days x 4 shifts (D/E/N/OFF), one shift a day,
# per-shift headcount (D>=5, E>=5, N>=4), no N->D / N->E / E->D, at most 3 nights in a row, 2 OFF after a night block,
# 8-10 OFF days a month, requested OFF days. Cardinalities by sequential counter (Sinz 2005).
import itertools
N, D, S = 25, 31, 4; DD, EE, NN, OFF = range(4)
nv = 0
def new():
    global nv; nv += 1; return nv
x = [[[new() for s in range(S)] for d in range(D)] for n in range(N)]
cl = []
def atmost(lits, k):
    if k >= len(lits): return
    if k == 0:
        for l in lits: cl.append([-l]); return
    n = len(lits); s = [[new() for j in range(k)] for i in range(n)]
    cl.append([-lits[0], s[0][0]])
    for j in range(1, k): cl.append([-s[0][j]])
    for i in range(1, n):
        cl.append([-lits[i], s[i][0]]); cl.append([-s[i-1][0], s[i][0]])
        for j in range(1, k):
            cl.append([-lits[i], -s[i-1][j-1], s[i][j]]); cl.append([-s[i-1][j], s[i][j]])
        cl.append([-lits[i], -s[i-1][k-1]])
def atleast(lits, k): atmost([-l for l in lits], len(lits) - k)
for n in range(N):
    for d in range(D):
        cl.append(x[n][d][:]); atmost(x[n][d], 1)
        if d + 1 < D:
            cl += [[-x[n][d][NN], -x[n][d+1][DD]], [-x[n][d][NN], -x[n][d+1][EE]], [-x[n][d][EE], -x[n][d+1][DD]]]
        if d + 3 < D: cl.append([-x[n][d+i][NN] for i in range(4)])
        if d + 2 < D: cl.append([-x[n][d][NN], x[n][d+1][NN], x[n][d+1][OFF]]); cl.append([-x[n][d][NN], x[n][d+1][NN], x[n][d+2][OFF]])
    offs = [x[n][d][OFF] for d in range(D)]; atleast(offs, 8); atmost(offs, 10)
for d in range(D):
    for s, k in [(DD, 5), (EE, 5), (NN, 4)]: atleast([x[n][d][s] for n in range(N)], k)
print(f'roster CNF: {nv:,} variables, {len(cl):,} clauses, {sum(map(len, cl)):,} literals')
