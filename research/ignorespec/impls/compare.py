"""Score every implementation against git, per profile.

    python3 compare.py OUTDIR [--examples IMPL N]

A case is wrong when the set of ignored files differs from git's (an error
or crash counts as wrong). Per-file verdicts are counted over the files of
the cases the implementation answered.
"""
import collections
import json
import os
import sys

out = sys.argv[1]
cases = {}
for line in open(os.path.join(out, 'manifest.jsonl')):
    c = json.loads(line)
    cases[c['id']] = c
res = collections.defaultdict(dict)
for fn in sorted(os.listdir(out)):
    if fn.startswith('out_') and fn.endswith('.jsonl'):
        for line in open(os.path.join(out, fn)):
            r = json.loads(line)
            res[r['impl']][r['id']] = r


def profile(cid):
    return cid.rsplit('-', 1)[0]


def score(impl):
    rows = collections.defaultdict(lambda: [0, 0, 0, 0, 0])  # cases, wrong, errors, crashes, wrong files
    for cid, r in res[impl].items():
        c = cases[cid]
        row = rows[profile(cid)]
        row[0] += 1
        if 'error' in r:
            row[1] += 1
            row[2] += 1
            row[3] += r['error'].startswith('crash') or r['error'].startswith('panic')
            continue
        got, want = set(r['ignored']), set(c['git'])
        if got != want:
            row[1] += 1
            row[4] += len(got ^ want)
    return rows


if len(sys.argv) > 3 and sys.argv[2] == '--examples':
    impl, n = sys.argv[3], int(sys.argv[4])
    want_profile = sys.argv[5] if len(sys.argv) > 5 else 'single'
    shown = 0
    for cid, r in sorted(res[impl].items()):
        if profile(cid) != want_profile:
            continue
        c = cases[cid]
        if 'error' in r:
            d = r['error']
        else:
            got, want = set(r['ignored']), set(c['git'])
            if got == want:
                continue
            d = {'only_impl': sorted(got - want), 'only_git': sorted(want - got)}
        ig = c['gitignore'] if c['single'] else '(hier)'
        print(cid, repr(ig), d)
        shown += 1
        if shown >= n:
            break
    sys.exit(0)

profiles = ['flat', 'single', 'prefix', 'icase', 'hsmall']
print(f'{"implementation":32s}' + ''.join(f'{p:>18s}' for p in profiles))
for impl in sorted(res):
    rows = score(impl)
    cells = []
    for p in profiles:
        if p not in rows:
            cells.append(f'{"-":>18s}')
            continue
        n, w, e, cr, wf = rows[p]
        extra = f' e{e}' if e else ''
        cells.append(f'{w:5d}/{n:<5d}{100 * w / n:5.1f}%{extra}'.rjust(18))
    print(f'{impl:32s}' + ''.join(cells))
