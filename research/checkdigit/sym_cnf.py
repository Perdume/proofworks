#!/usr/bin/env python3
"""CNF for a check-symbol code (length L, base q, single errors + CLASSES) that is invariant under a group G
of symbol relabellings (applied to every position at once) and optionally under reversal of the word.
One variable per orbit of words.  usage: sym_cnf.py q L CLASSES GENS OUT.cnf [rev]
GENS: generators in cycle notation separated by ';' e.g. '(0 1 2 3 4 5 6 7 8)' or 'none'"""
import itertools, sys
q, L, classes, gens_s, out = int(sys.argv[1]), int(sys.argv[2]), set(sys.argv[3].split(',')), sys.argv[4], sys.argv[5]
rev = len(sys.argv) > 6 and sys.argv[6] == 'rev'
def parse(s):
    p = list(range(q))
    for cyc in s.replace(')', '').split('('):
        c = [int(x) for x in cyc.split()]
        for i, x in enumerate(c):
            p[x] = c[(i + 1) % len(c)]
    return tuple(p)
gens = [] if gens_s == 'none' else [parse(g) for g in gens_s.split(';')]
G = {tuple(range(q))}
frontier = list(G)
while frontier:
    nf = []
    for g in frontier:
        for h in gens:
            gh = tuple(h[g[x]] for x in range(q))
            if gh not in G:
                G.add(gh); nf.append(gh)
    frontier = nf
words = list(itertools.product(range(q), repeat=L))
orb = {}
nv = 0
for w in words:
    if w in orb: continue
    nv += 1
    stack = [w]
    while stack:
        u = stack.pop()
        if u in orb: continue
        orb[u] = nv
        for g in G:
            v = tuple(g[x] for x in u)
            if v not in orb: stack.append(v)
        if rev:
            v = u[::-1]
            if v not in orb: stack.append(v)
cls = set()
bad = False
def add(c):
    global bad
    c = tuple(sorted(set(c)))
    # tautology check
    s = set(c)
    if any(-x in s for x in c): return
    if not c: bad = True
    cls.add(c)
for d in range(L):
    for rest in itertools.product(range(q), repeat=L - 1):
        line = [orb[rest[:d] + (s,) + rest[d:]] for s in range(q)]
        add(line)
        for i, j in itertools.combinations(range(q), 2):
            a, b = line[i], line[j]
            if a == b: add([-a])   # two words of one line in one orbit: orbit cannot be in the code
            else: add([-a, -b])
def forbid(u, v):
    if u == v: return
    a, b = orb[u], orb[v]
    add([-a] if a == b else [-a, -b])
for w in words:
    for i in range(L - 1):
        a, b = w[i], w[i + 1]
        if 'T' in classes and a != b: forbid(w, w[:i] + (b, a) + w[i + 2:])
        if 'W' in classes and a == b:
            for c in range(q):
                if c != a: forbid(w, w[:i] + (c, c) + w[i + 2:])
    for i in range(L - 2):
        a, b, c = w[i], w[i + 1], w[i + 2]
        if 'JT' in classes and a != c: forbid(w, w[:i] + (c, b, a) + w[i + 3:])
        if 'JW' in classes and a == c:
            for d in range(q):
                if d != a: forbid(w, w[:i] + (d, b, d) + w[i + 3:])
if 'W' in classes:
    for i in range(L - 1):
        for rest in itertools.product(range(q), repeat=L - 2):
            add([orb[rest[:i] + (s, s) + rest[i:]] for s in range(q)])
with open(out, 'w') as f:
    f.write(f"c q={q} L={L} classes={sorted(classes)} |G|={len(G)} rev={rev} gens={gens_s}\np cnf {nv} {len(cls)}\n")
    f.write(''.join(' '.join(map(str, c)) + ' 0\n' for c in sorted(cls, key=len)))
# orbit map for decoding
with open(out + '.map', 'w') as f:
    for w in words: f.write(' '.join(map(str, w)) + f' {orb[w]}\n')
print(f"|G|={len(G)} rev={rev} orbits={nv} clauses={len(cls)}")
