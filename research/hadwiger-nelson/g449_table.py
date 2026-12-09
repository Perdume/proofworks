"""Markdown table of the G449 cases from WORKDIR/solve.tsv and WORKDIR/check.tsv."""
import sys, os
w = sys.argv[1]
solve = {}
for ln in open(os.path.join(w, 'solve.tsv')):
    f = ln.rstrip('\n').split('\t')
    if f[1] == 'UNSAT':
        solve[f[0]] = f
check = {}
p = os.path.join(w, 'check.tsv')
if os.path.exists(p):
    for ln in open(p):
        f = ln.rstrip('\n').split('\t')
        if f[1] == 'VERIFIED':
            check[f[0]] = f
print('| 케이스 (고리 색) | CaDiCaL 충돌 | 풀이 s | 증명 줄 | 검사 | 검사 s | 코어 절 | 증명 SHA-256 (앞 16자) |')
print('|---|---:|---:|---:|---|---:|---:|---|')
tc = ts = tl = tk = 0
for word in sorted(solve):
    f = solve[word]
    c = check.get(word)
    core = ''
    cp = os.path.join(w, 'cores', word + '.core')
    if os.path.exists(cp):
        core = str(sum(1 for _ in open(cp)))
    ok = 'VERIFIED' if c and c[4] == f[5] else ('hash mismatch' if c else '')
    print('| %s | %s | %s | %s | %s | %s | %s | `%s` |' % (word, f[2], f[3], f[4], ok, c[3] if c else '', core, f[5][:16]))
    tc += int(f[2]); ts += float(f[3]); tl += int(f[4]); tk += float(c[3]) if c else 0
print('| **합계 %d** | %d | %.0f | %d | %d 통과 | %.0f | | |' % (len(solve), tc, ts, tl, sum(1 for x in solve if x in check and check[x][4] == solve[x][5]), tk))
