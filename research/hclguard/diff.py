"""Differential check: hclguard (examples/canon) vs the hashicorp/hcl oracle.

usage: python3 diff.py DOCS.hex [--fields lex,parse,eval] [--oracle-out FILE] [--show N]

DOCS.hex holds one hex-encoded document per line. Prints per-field mismatch
counts and the first N mismatching documents.
"""
import argparse, subprocess, sys, os

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ap = argparse.ArgumentParser()
ap.add_argument('docs')
ap.add_argument('--fields', default='lex,parse,eval')
ap.add_argument('--oracle', default=os.path.join(ROOT, 'research/hclguard/oracle/bin/hclo'))
ap.add_argument('--oracle-out')
ap.add_argument('--show', type=int, default=5)
a = ap.parse_args()
inp = open(a.docs, 'rb').read()
if a.oracle_out and os.path.exists(a.oracle_out):
    go = open(a.oracle_out, 'rb').read().decode('utf-8', 'surrogateescape').splitlines()
else:
    go = subprocess.run([a.oracle], input=inp, capture_output=True, check=True).stdout.decode('utf-8', 'surrogateescape').splitlines()
    if a.oracle_out:
        open(a.oracle_out, 'w', encoding='utf-8', errors='surrogateescape').write('\n'.join(go) + '\n')
rs = subprocess.run([os.path.join(ROOT, 'target/release/examples/canon')], input=inp, capture_output=True, check=True).stdout.decode('utf-8', 'surrogateescape').splitlines()
docs = [bytes.fromhex(l) for l in inp.decode().splitlines()]
assert len(go) == len(rs) == len(docs), (len(go), len(rs), len(docs))
names = ['lex', 'parse', 'eval']
want = [names.index(f) for f in a.fields.split(',')]
bad = {names[i]: 0 for i in want}
skipped = {}
shown = 0
for d, g, r in zip(docs, go, rs):
    gf, rf = g.split('\t'), r.split('\t')
    for i in want:
        if rf[i] == 'U' or gf[i] == 'P' and rf[i] == 'U':
            skipped[names[i]] = skipped.get(names[i], 0) + 1
            continue
        if gf[i] != rf[i]:
            bad[names[i]] += 1
            if shown < a.show:
                shown += 1
                print('MISMATCH', names[i], repr(d)[:300])
                if i == 0:
                    def dec(f):
                        out = []
                        for t in f.split(' '):
                            ty, rng = t.split('@'); s, e = map(int, rng.split('-'))
                            out.append(f"{chr(int(ty))}{d[s:e]!r}")
                        return ' '.join(out)
                    print('   go:', dec(gf[0])[:400]); print('   rs:', dec(rf[0])[:400])
                else:
                    print('   go:', gf[i][:400]); print('   rs:', rf[i][:400])
            break
print(f'{len(docs)} docs; mismatches:', bad, 'skipped(U):', skipped)
sys.exit(1 if any(bad.values()) else 0)
