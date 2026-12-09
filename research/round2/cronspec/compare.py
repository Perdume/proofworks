import json, collections, re
cases = [json.loads(l) for l in open('cases.jsonl')]
outs = {}
for f in ['out_py.json', 'out_node.json', 'out_go.json', 'out_rs.json']: outs.update(json.loads(open(f).read(), strict=False))
def feat(e):
    f = e.split(); s = []
    if f[2].startswith('*') != f[4].startswith('*') or (f[2].startswith('*') and f[4].startswith('*')): s.append('dom/dow-star')
    if '7' in re.split('[,/-]', f[4]): s.append('dow7')
    if any('/' in x for x in f): s.append('step')
    return s
print(f'exprs={len(cases)}  (reference = cronie entry.c/cron.c rules, next 12 fires from 2026-01-01 UTC)')
for name, res in sorted(outs.items()):
    wrong = [i for i, c in enumerate(cases) if res[i] != c['ref']]
    err = [i for i in wrong if isinstance(res[i], str)]
    print(f'{name:24s} wrong {len(wrong):5d} ({100*len(wrong)/len(cases):5.1f}%)  rejects-valid {len(err):4d}')
    ex = [i for i in wrong if not isinstance(res[i], str)][:2] + err[:1]
    for i in ex: print('     ', cases[i]['expr'], '| ref', cases[i]['ref'][:2], '| got', res[i][:2] if not isinstance(res[i], str) else res[i])
