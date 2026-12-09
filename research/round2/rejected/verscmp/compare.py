import json, itertools, collections
d = json.load(open('cases.json')); O = {}
for f in ['o_py.json', 'o_dpkg.json', 'o_node.json', 'o_go.json', 'o_rs.json']: O.update(json.load(open(f)))
oracle = {'deb': 'deb/dpkg(oracle)', 'pep440': 'pep440/packaging(oracle)', 'semver': 'semver/node-semver(oracle)'}
for eco, on in oracle.items():
    pairs = d[eco]['pairs']; ref = O[on]
    print(f'== {eco}: {len(pairs)} pairs, oracle {on}, oracle rejects {sum(r == "ERR" for r in ref)}')
    for name in sorted(k for k in O if k.startswith(eco + '/') and k != on):
        r = [((x > 0) - (x < 0)) if isinstance(x, int) else x for x in O[name]]
        wrong = [i for i in range(len(pairs)) if ref[i] != 'ERR' and r[i] != ref[i] and r[i] not in ('ERR', 'PANIC')]
        rej = sum(1 for i in range(len(pairs)) if ref[i] != 'ERR' and r[i] in ('ERR', 'PANIC'))
        acc = sum(1 for i in range(len(pairs)) if ref[i] == 'ERR' and r[i] not in ('ERR', 'PANIC'))
        pan = sum(1 for x in r if x == 'PANIC')
        print(f'   {name:38s} wrong-order {len(wrong):4d} ({100*len(wrong)/len(pairs):4.1f}%)  rejects-valid {rej:4d}  accepts-invalid {acc:4d}  panics {pan}')
        for i in wrong[:2]: print(f'        {pairs[i][0]!r} vs {pairs[i][1]!r}: oracle {ref[i]}, got {r[i]}')
