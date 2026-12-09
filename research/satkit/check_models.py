#!/usr/bin/env python3
"""Independent model check: every clause of each satisfiable instance has a true literal
under the `v` lines satkit wrote. Also: the answer must match the set (uf = SAT, uuf = UNSAT).

usage: check_models.py OUT_DIR   (OUT_DIR/answers.tsv lists path, answer, ms)
"""
import os
import sys


def clauses(path):
    cur = []
    for line in open(path):
        t = line.split()
        if not t or t[0] in ('c', 'p'):
            continue
        if t[0] == '%':
            break
        for x in t:
            v = int(x)
            if v == 0:
                yield cur
                cur = []
            else:
                cur.append(v)


def main():
    out = sys.argv[1]
    sat = unsat = 0
    wrong = []
    slowest = (0.0, '')
    for line in open(os.path.join(out, 'answers.tsv')):
        path, ans, ms = line.rstrip('\n').split('\t')
        name = os.path.basename(path)[:-4]
        expect = 'UNSAT' if name.startswith('uuf') else 'SAT'
        if ans != expect:
            wrong.append(f'{name}: {ans}, expected {expect}')
            continue
        slowest = max(slowest, (float(ms), name))
        if ans == 'SAT':
            true = set()
            for l in open(os.path.join(out, name + '.model')):
                t = l.split()
                if t and t[0] == 'v':
                    true.update(int(x) for x in t[1:] if x != '0')
            for c in clauses(path):
                if not any(l in true for l in c):
                    wrong.append(f'{name}: clause {c} false')
                    break
            sat += 1
        else:
            unsat += 1
    for w in wrong[:20]:
        print('satkit:', w)
    print(f'satkit: {sat} SAT answers with models checked by Python, {unsat} UNSAT answers; slowest {slowest[1]} {slowest[0]:.0f} ms')
    sys.exit(1 if wrong else 0)


if __name__ == '__main__':
    main()
