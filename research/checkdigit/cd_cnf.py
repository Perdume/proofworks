#!/usr/bin/env python3
"""CNF: is there a length-L code over base q with one check symbol (q^(L-1) codewords) detecting all
single errors plus the chosen error classes?  Words w in [q]^L, var x[w].
single: every line (L-1 fixed coords) has exactly one codeword.
classes: T adjacent transposition ab<->ba, W twin aa<->bb, JT jump transposition abc<->cba,
         JW jump twin aca<->bcb, P phonetic (q=10) 1a<->a0 for a=2..9.
usage: cd_cnf.py q L CLASSES(e.g. T,W) OUT.cnf"""
import itertools, sys
q, L, classes, out = int(sys.argv[1]), int(sys.argv[2]), set(sys.argv[3].split(',')), sys.argv[4]
words = list(itertools.product(range(q), repeat=L))
idx = {w: i + 1 for i, w in enumerate(words)}
cl = []
for d in range(L):
    for rest in itertools.product(range(q), repeat=L - 1):
        line = [idx[rest[:d] + (s,) + rest[d:]] for s in range(q)]
        cl.append(line)
        for a, b in itertools.combinations(line, 2):
            cl.append([-a, -b])
pairs = set()
def forbid(u, v):
    if u != v:
        pairs.add((min(idx[u], idx[v]), max(idx[u], idx[v])))
for w in words:
    for i in range(L - 1):
        a, b = w[i], w[i + 1]
        if 'T' in classes and a != b:
            forbid(w, w[:i] + (b, a) + w[i + 2:])
        if 'W' in classes and a == b:
            for c in range(q):
                if c != a: forbid(w, w[:i] + (c, c) + w[i + 2:])
        if 'P' in classes and q == 10 and a == 1 and b >= 2:
            forbid(w, w[:i] + (b, 0) + w[i + 2:])
    for i in range(L - 2):
        a, b, c = w[i], w[i + 1], w[i + 2]
        if 'JT' in classes and a != c:
            forbid(w, w[:i] + (c, b, a) + w[i + 3:])
        if 'JW' in classes and a == c:
            for d in range(q):
                if d != a: forbid(w, w[:i] + (d, b, d) + w[i + 3:])
cl += [[-a, -b] for a, b in sorted(pairs)]
# implied (W): along each adjacent pair (i,i+1) every slice (other coords fixed) holds exactly one twin codeword,
# because the q^(L-2) slices hold q^(L-2) twin codewords in total (Latin property) and each holds at most one.
if 'W' in classes:
    for i in range(L - 1):
        for rest in itertools.product(range(q), repeat=L - 2):
            cl.append([idx[rest[:i] + (s, s) + rest[i:]] for s in range(q)])
with open(out, 'w') as f:
    f.write(f"c q={q} L={L} classes={sorted(classes)}\np cnf {len(words)} {len(cl)}\n")
    f.write(''.join(' '.join(map(str, c)) + ' 0\n' for c in cl))
print(f"q={q} L={L} {sorted(classes)} vars={len(words)} clauses={len(cl)} forbidden_pairs={len(pairs)}")
