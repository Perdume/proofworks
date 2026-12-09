import json, collections
pairs = json.load(open('cases.json'))['pairs']; O = {}
for f in ['o_node.json', 'o_py.json', 'o_go.json', 'o_rs.json']: O.update(json.load(open(f)))
on = 'node-semver 7 (npm, oracle)'; ref = O[on]
print(f'{len(pairs)} (version, npm range) pairs; oracle rejects {sum(r == "ERR" for r in ref)} ranges')
for k, v in O.items():
    if k == on: continue
    fp = [i for i in range(len(pairs)) if ref[i] is False and v[i] is True]
    fn = [i for i in range(len(pairs)) if ref[i] is True and v[i] is False]
    rej = sum(1 for i in range(len(pairs)) if ref[i] in (True, False) and v[i] in ('ERR', 'PANIC'))
    pan = sum(1 for x in v if x == 'PANIC')
    print(f'{k:34s} says-in-range-but-npm-not {len(fp):4d}  says-out-but-npm-in {len(fn):4d}  rejects-valid {rej:4d}  panics {pan}')
    for i in (fp[:2] + fn[:2]): print(f'      {pairs[i][0]!r} in {pairs[i][1]!r}: npm {ref[i]}, got {v[i]}')
