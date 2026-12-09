# What gets pulled: (registry, repository, digest or tag). Docker pulls by digest when both are given.
import json, collections
refs = json.load(open('refs.json')); O = {}
for f in ['o_go.json', 'o_rs.json', 'o_py.json']: O.update(json.load(open(f)))
on = 'go distribution/reference v0.6.0 (oracle: docker, containerd)'; ref = O[on]
def pull(t):
    if t in ('ERR', 'PANIC'): return t
    reg, path, tag, dig = t
    reg = {'index.docker.io': 'docker.io', 'registry-1.docker.io': 'docker.io', '': 'docker.io(empty-domain)'}.get(reg, reg)
    if reg == 'docker.io' and '/' not in path: path = 'library/' + path
    return (reg, path, dig or tag or 'latest')
print(f'{len(refs)} strings; distribution/reference accepts {sum(r != "ERR" for r in ref)}; empty-domain results in oracle: {sum(1 for r in ref if r != "ERR" and r[0] == "")}')
for k, v in O.items():
    if k == on: continue
    regd = [i for i in range(len(refs)) if ref[i] != 'ERR' and v[i] not in ('ERR', 'PANIC') and pull(ref[i])[0] != pull(v[i])[0]]
    repd = [i for i in range(len(refs)) if ref[i] != 'ERR' and v[i] not in ('ERR', 'PANIC') and pull(ref[i])[0] == pull(v[i])[0] and pull(ref[i])[1:] != pull(v[i])[1:]]
    print(f'{k:62s} different-registry {len(regd):4d}  same-registry-different-repo/ref {len(repd):4d}')
    for i in (regd[:2] + repd[:2]): print(f'      {refs[i][:70]!r}: docker {pull(ref[i])} vs {pull(v[i])}'[:200])
