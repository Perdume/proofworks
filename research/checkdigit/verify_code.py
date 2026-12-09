#!/usr/bin/env python3
"""Independent checker for a code with one check symbol: reads one codeword per line (symbols separated by
spaces), checks it has q^(L-1) words and detects every single error, then reports, per error class, how many
error patterns turn a codeword into another codeword (0 = class fully detected).
usage: verify_code.py q CODE.txt"""
import itertools, sys
q = int(sys.argv[1])
C = {tuple(map(int, l.split())) for l in open(sys.argv[2]) if l.strip()}
L = len(next(iter(C)))
assert all(len(w) == L and all(0 <= s < q for s in w) for w in C)
assert len(C) == q ** (L - 1), f"need {q ** (L - 1)} codewords, got {len(C)}"
single = sum(1 for w in C for i in range(L) for s in range(q) if s != w[i] and w[:i] + (s,) + w[i + 1:] in C)
cls = {'transposition': 0, 'twin': 0, 'jump transposition': 0, 'jump twin': 0}
for w in C:
    for i in range(L - 1):
        a, b = w[i], w[i + 1]
        if a != b and w[:i] + (b, a) + w[i + 2:] in C: cls['transposition'] += 1
        if a == b: cls['twin'] += sum(w[:i] + (c, c) + w[i + 2:] in C for c in range(q) if c != a)
    for i in range(L - 2):
        a, b, c = w[i:i + 3]
        if a != c and w[:i] + (c, b, a) + w[i + 3:] in C: cls['jump transposition'] += 1
        if a == c: cls['jump twin'] += sum(w[:i] + (d, b, d) + w[i + 3:] in C for d in range(q) if d != a)
print(f"q={q} L={L} words={len(C)} single-undetected={single} " + ' '.join(f"{k.replace(' ', '-')}-undetected={v}" for k, v in cls.items()))
sys.exit(1 if single else 0)
