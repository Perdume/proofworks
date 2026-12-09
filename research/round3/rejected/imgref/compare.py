import json, collections
refs = json.load(open('refs.json')); O = {}
for f in ['o_go.json', 'o_rs.json', 'o_py.json']: O.update(json.load(open(f)))
on = 'go distribution/reference v0.6.0 (oracle: docker, containerd)'; ref = O[on]
def norm(t):  # compare modulo the docker.io spelling and the implicit library/ prefix
    if t in ('ERR', 'PANIC'): return t
    reg, path, tag, dig = t
    reg = {'index.docker.io': 'docker.io', 'registry-1.docker.io': 'docker.io'}.get(reg, reg)
    if reg == 'docker.io' and '/' not in path: path = 'library/' + path
    if not tag and not dig: tag = 'latest'
    return (reg, path, tag, dig)
print(f'{len(refs)} reference strings; oracle accepts {sum(r != "ERR" for r in ref)}')
for k, v in O.items():
    if k == on: continue
    acc_inv = [i for i in range(len(refs)) if ref[i] == 'ERR' and v[i] not in ('ERR', 'PANIC')]
    rej = [i for i in range(len(refs)) if ref[i] != 'ERR' and v[i] in ('ERR', 'PANIC')]
    diff = [i for i in range(len(refs)) if ref[i] != 'ERR' and v[i] not in ('ERR', 'PANIC') and norm(ref[i]) != norm(v[i])]
    print(f'{k:62s} accepts-invalid {len(acc_inv):4d}  rejects-valid {len(rej):4d}  different-target {len(diff):4d}  panics {sum(x == "PANIC" for x in v)}')
    for i in diff[:3]: print(f'      {refs[i]!r}: docker {norm(ref[i])} vs {norm(v[i])}')
    for i in acc_inv[:3]: print(f'      accepts {refs[i]!r} -> {v[i]}')
