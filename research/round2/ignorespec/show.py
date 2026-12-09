import json, ast, sys
cases = [json.loads(l) for l in open('cases.jsonl')]
outs = {}
for fn in ['out_py.json', 'out_node.json', 'out_go.json']: outs.update(json.load(open(fn)))
outs['rust-ignore'] = [ast.literal_eval(l) if not l.startswith('"ERR') else l for l in open('out_rs.txt').read().split('\n')]
name = sys.argv[1]; k = int(sys.argv[2])
res = outs[name]; shown = 0
for i, c in enumerate(cases):
    if res[i] != c['git'] and len(c['pats']) == 1 or (res[i] != c['git'] and shown < 0):
        r = res[i]
        d = r if isinstance(r, str) else {'only_impl': sorted(set(r) - set(c['git'])), 'only_git': sorted(set(c['git']) - set(r))}
        print(repr(c['pats']), d); shown += 1
        if shown >= k: break
