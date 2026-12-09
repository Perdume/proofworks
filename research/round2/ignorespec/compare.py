import json, ast, collections
cases = [json.loads(l) for l in open('cases.jsonl')]
outs = {}
for fn in ['out_py.json', 'out_node.json', 'out_go.json']:
    outs.update(json.load(open(fn)))
outs['rust-ignore'] = [ast.literal_eval(l) if not l.startswith('"ERR') else l for l in open('out_rs.txt').read().split('\n')]
print(f'cases={len(cases)}')
ex = {}
for name, res in sorted(outs.items()):
    bad = [i for i, c in enumerate(cases) if res[i] != c['git']]
    err = sum(1 for i in bad if isinstance(res[i], str))
    # per-file disagreements
    fd = sum(len(set(c['files']) & (set(res[i]) ^ set(c['git']))) for i, c in enumerate(cases) if not isinstance(res[i], str))
    print(f'{name:24s} wrong cases {len(bad):5d} ({100*len(bad)/len(cases):5.1f}%)  errors {err:4d}  wrong file verdicts {fd}')
    ex[name] = bad
json.dump({k: v[:50] for k, v in ex.items()}, open('bad_ids.json', 'w'))
