# Oracle: does `<shell> -c "printf '%s\0' <quoted>"` print exactly the original string?
import json, os, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
xs = json.load(open('strings.json'))
Q = {}
for f in ['q_py.json', 'q_node.json', 'q_go.json', 'q_rs.json']: Q.update(json.load(open(f)))
D = '/tmp/probe_r2/shq/ro'; os.makedirs(D, exist_ok=True); os.chmod(D, 0o555)
def run(sh, q):
    p = subprocess.run([sh, '-c', "printf '%s\\0' " + q + "; printf END"], cwd=D, env={'PATH': '/usr/bin:/bin'},
                       capture_output=True, timeout=5)
    return p.stdout
jobs = {(sh, q) for sh in ('bash', 'dash') for v in Q.values() for q in v if q is not None}
t = time.time()
with ThreadPoolExecutor(8) as ex:
    res = dict(zip(jobs, ex.map(lambda j: run(*j), jobs)))
print(f'{len(jobs)} shell runs in {time.time()-t:.0f}s')
rep = {}
for name, qs in sorted(Q.items()):
    row = []
    for sh in ('bash', 'dash'):
        bad = [i for i, (x, q) in enumerate(zip(xs, qs)) if q is not None and res[(sh, q)] != x.encode() + b'\0END']
        ref = sum(q is None for q in qs)
        row.append(len(bad)); rep[(name, sh)] = bad[:3]
    print(f'{name:28s} bash-wrong {row[0]:5d}  dash-wrong {row[1]:5d}  refused {ref}')
for (name, sh), bad in rep.items():
    for i in bad[:2]:
        print(f'  [{name} / {sh}] in={xs[i]!r} quoted={Q[name][i]!r} out={res[(sh, Q[name][i])][:40]!r}')
