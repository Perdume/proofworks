#!/usr/bin/env python3
"""Re-run tarsync over a fetched corpus after a rule change.
usage: reeval.py WORKDIR  -> rewrites WORKDIR/*.tsv verdict columns, makes
skeletons for newly accepted archives, prints rejection summary."""
import collections, glob, json, os, subprocess, sys
ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', '..'))
CORPUS = os.path.join(ROOT, 'target', 'release', 'examples', 'corpus')
work = sys.argv[1]
fmt = lambda v: 'OK' if v['ok'] else f"{v['code']}@{v['offset']}:{v['field']}"
summary = collections.Counter()
for tsv in sorted(glob.glob(os.path.join(work, '*.tsv'))):
    src = os.path.basename(tsv)[:-4]
    out = []
    for line in open(tsv):
        name, url, sha, size, st, am, *_ = line.rstrip('\n').split('\t')
        raw = os.path.join(work, 'dl', src, name + '.raw')
        sk = os.path.join(work, 'skel', src, name + '.skel')
        p = raw if os.path.exists(raw) else sk
        if p == sk:
            # skeletons replay through the gate test; only raws are re-verified here
            out.append(line.rstrip('\n'))
            summary[(src, 'total')] += 1
            continue
        r = json.loads(subprocess.run([CORPUS, p, sk], capture_output=True, text=True, check=True).stdout)
        if p == raw and r['ambiguity']['ok']:
            os.remove(raw)
        st, am = fmt(r['strict']), fmt(r['ambiguity'])
        summary[(src, 'total')] += 1
        if am != 'OK':
            summary[(src, 'amb:' + am.split('@')[0])] += 1
        if st != 'OK':
            summary[(src, 'strict:' + st.split('@')[0])] += 1
        out.append('\t'.join([name, url, sha, size, st, am, str(r['ambiguity'].get('members', ''))]))
    open(tsv, 'w').write('\n'.join(out) + '\n')
for k, v in sorted(summary.items()):
    print(f'{k[0]:8s} {k[1]:20s} {v}')
