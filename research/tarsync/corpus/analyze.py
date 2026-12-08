#!/usr/bin/env python3
"""For every rejected real archive, run all oracles and show whether they
agree (a false positive of tarsync) or split (a real ambiguity).
usage: analyze.py WORKDIR [policy-column: 4=strict 5=ambiguity]"""
import collections, glob, json, os, sys
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'oracles'))
import run as R
work = sys.argv[1]
col = int(sys.argv[2]) if len(sys.argv) > 2 else 5
rows = []
for tsv in sorted(glob.glob(os.path.join(work, '*.tsv'))):
    src = os.path.basename(tsv)[:-4]
    for line in open(tsv):
        f = line.rstrip('\n').split('\t')
        if f[col] != 'OK':
            raw = os.path.join(work, 'dl', src, f[0] + '.raw')
            if os.path.exists(raw):
                rows.append((src, f[0], f[col], raw))
res = R.run([r[3] for r in rows])
summ = collections.Counter()
for (src, name, v, raw), r in zip(rows, res):
    g = R.split(r)
    errs = [o for o, x in r.items() if 'err' in x]
    agree = len(g) == 1 and not errs
    rule, rest = v.split('@')
    off, field = rest.split(':')
    blk = open(raw, 'rb').read()[int(off):int(off) + 512]
    rng = {'uid': (108, 116), 'gid': (116, 124), 'mode': (100, 108), 'mtime': (136, 148), 'size': (124, 136),
           'name': (0, 100), 'linkname': (157, 257), 'uname': (265, 297), 'gname': (297, 329), 'prefix': (345, 500),
           'reserved': (500, 512), 'magic': (257, 265), 'devmajor': (329, 337), 'devminor': (337, 345)}.get(field)
    shown = repr(blk[rng[0]:rng[1]]) if rng else ''
    summ[(rule, 'consensus' if agree else 'SPLIT')] += 1
    print(f"{src:7s} {rule} {'consensus' if agree else 'SPLIT ' + ' | '.join('+'.join(x) for x in g) + (' E=' + '+'.join(errs) if errs else '')}  {name}  {field} {shown[:120]}")
print()
for k, v in sorted(summ.items()):
    print(k, v)
