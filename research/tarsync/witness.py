#!/usr/bin/env python3
"""Find and minimize one witness archive per tarsync rule.

A witness is an archive that tarsync rejects with that rule and on which the
reader oracles split (different member lists, or some error while others do
not). Rules without such an archive in the search set get the smallest
rejected archive and are marked "defensive".

usage: witness.py OUTDIR [--r N] [--extra DIR]
Writes OUTDIR/<code>-<name>.tar and OUTDIR/INDEX.tsv."""
import argparse, collections, json, os, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(HERE, 'oracles'))
import run as R  # noqa
from record import cargo_example, LETTER  # noqa

TARSYNC = os.path.join(ROOT, 'target', 'release', 'tarsync')
EXTRA = ('gnui',)

def rule_of(paths, policy='ambiguity'):
    out = cargo_example('listing', policy, stdin='\n'.join(paths) + '\n').splitlines()
    return [l.split()[1] if l.startswith('REJECT') else 'OK' for l in out]

def split_desc(r):
    groups = R.split(r)
    errs = [o for o, x in r.items() if 'err' in x]
    if len(groups) > 1 or (errs and groups):
        d = ' | '.join('+'.join(LETTER[o] for o in g) for g in groups)
        return d + (' ; error: ' + '+'.join(LETTER[o] for o in errs) if errs else '')
    return None

def check(data, code, tmp):
    p = os.path.join(tmp, 'cand.tar')
    open(p, 'wb').write(data)
    if rule_of([p])[0] != code:
        return None
    return split_desc(R.run([p], extra=EXTRA)[0])

def minimize(data, code, tmp, want):
    """Greedy block deletion keeping the rule and exactly the oracle split
    `want` of the starting archive (or just the rule, if `want` is None)."""
    ok = lambda d: (check(d, code, tmp) == want) if want else (rule_of_bytes(d, tmp) == code)
    blocks = [data[i:i + 512] for i in range(0, len(data), 512)]
    changed = True
    while changed:
        changed = False
        i = 0
        while i < len(blocks):
            cand = blocks[:i] + blocks[i + 1:]
            if cand and ok(b''.join(cand)):
                blocks = cand
                changed = True
            else:
                i += 1
    return b''.join(blocks)

def rule_of_bytes(d, tmp):
    p = os.path.join(tmp, 'cand.tar')
    open(p, 'wb').write(d)
    return rule_of([p])[0]

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('out')
    ap.add_argument('--r', type=int, default=20000)
    ap.add_argument('--extra', help='directory of hand-made archives to consider first')
    ap.add_argument('--per-rule', type=int, default=60)
    ap.add_argument('--only', help='comma-separated rule codes; appends to an existing INDEX.tsv')
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    gen = '/tmp/tarsync-witness'
    items = [l.split(' ', 2)[2] for l in cargo_example('gen', 'x', '0', '100000000', gen).splitlines()]
    items += [l.split(' ', 2)[2] for l in cargo_example('gen', 'r', '0', str(a.r), gen).splitlines()]
    extra = sorted(os.path.join(a.extra, f) for f in os.listdir(a.extra)) if a.extra else []
    paths = extra + items
    rules = rule_of(paths)
    by_rule = collections.defaultdict(list)
    for p, c in zip(paths, rules):
        if c != 'OK':
            by_rule[c].append(p)
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        for code in sorted(by_rule):
            if code.startswith('P') or (a.only and code not in a.only.split(',')):
                continue
            cands = [p for p in by_rule[code] if p in extra] + \
                sorted((p for p in by_rule[code] if p not in extra), key=os.path.getsize)[:a.per_rule]
            res = R.run(cands, extra=EXTRA)
            scored = []
            for k, (p, r) in enumerate(zip(cands, res)):
                d = split_desc(r)
                if d:
                    nerr = sum('err' in x for o, x in r.items() if o != 'gnui')
                    scored.append((p not in extra, nerr, os.path.getsize(p), k, p, d))
            scored.sort()
            pick, desc = (scored[0][4], scored[0][5]) if scored else (cands[0], None)
            data = open(pick, 'rb').read()
            if len(data) <= 65536:
                data = minimize(data, code, tmp, desc)
            final = check(data, code, tmp) if desc else None
            name = f"{code}-{os.path.basename(pick)}"
            open(os.path.join(a.out, name), 'wb').write(data)
            status = 'witness' if final else 'defensive'
            rows.append((name, code, status, final or '-'))
            print(f'{code} {status:9s} {len(data):6d}B  {final or ""}  <- {os.path.basename(pick)}', flush=True)
    idx = os.path.join(a.out, 'INDEX.tsv')
    old = [l.rstrip('\n').split('\t') for l in open(idx) if not l.startswith('#')] if a.only and os.path.exists(idx) else []
    rows = sorted([r for r in old if r[1] not in {x[1] for x in rows}] + rows, key=lambda r: r[1])
    with open(idx, 'w') as f:
        f.write('# file\trule\tstatus\toracle split (g=GNU tar p=CPython o=Go r=tar-rs 7=node-tar7 8=node-tar8 '
                'i=GNU tar --ignore-zeros)\n')
        for row in rows:
            f.write('\t'.join(row) + '\n')

if __name__ == '__main__':
    main()
