import json, re
from decimal import Decimal, getcontext
getcontext().prec = 80
qs = json.load(open('qs.json')); O = {}
for f in ['o_go.json', 'o_py.json', 'o_node.json', 'o_rs.json']: O.update(json.load(open(f)))
canon = O.pop('canon')
SI = {'Ki': 2**10, 'Mi': 2**20, 'Gi': 2**30, 'Ti': 2**40, 'Pi': 2**50, 'Ei': 2**60, 'n': Decimal('1e-9'), 'u': Decimal('1e-6'), 'm': Decimal('1e-3'), '': 1, 'k': 10**3, 'M': 10**6, 'G': 10**9, 'T': 10**12, 'P': 10**15, 'E': 10**18}
def val(s):
    if s in ('ERR', 'PANIC'): return s
    m = re.fullmatch(r'([+-]?[0-9.]+)(?:[eE]([+-]?\d+))?([A-Za-z]*)', s.strip())
    if not m: return 'UNPARSED:' + s
    d = Decimal(m.group(1)) * (Decimal(10) ** int(m.group(2)) if m.group(2) else 1)
    return d * Decimal(SI.get(m.group(3), 'NaN'))
on = 'go apimachinery v0.37.3 (oracle)'; ref = [val(x) for x in O[on]]
print(f'{len(qs)} strings; apimachinery accepts {sum(r != "ERR" for r in ref)}')
for k, v in O.items():
    if k == on: continue
    V = [val(x) for x in v]
    acc = [i for i in range(len(qs)) if ref[i] == 'ERR' and V[i] not in ('ERR', 'PANIC')]
    rej = [i for i in range(len(qs)) if ref[i] != 'ERR' and V[i] in ('ERR', 'PANIC')]
    diff = [i for i in range(len(qs)) if ref[i] != 'ERR' and V[i] not in ('ERR', 'PANIC') and V[i] != ref[i]]
    print(f'{k:44s} accepts-invalid {len(acc):4d}  rejects-valid {len(rej):4d}  different-value {len(diff):4d}  panics {sum(x == "PANIC" for x in V)}')
    for i in diff[:3]: print(f'      {qs[i]!r}: k8s {O[on][i]} ({canon[i]}) vs {v[i]}')
    for i in acc[:2]: print(f'      accepts {qs[i]!r} -> {v[i]}')
    for i in rej[:2]: print(f'      rejects {qs[i]!r} (k8s {canon[i]})')
