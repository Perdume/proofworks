# bash 5.2 (globstar, extglob off, no dotglob, nullglob) as oracle for "bash-compatible" glob libraries
import json, random, os, subprocess, shutil
R = random.Random(17)
SEG = ['a', 'b', 'ab', '*', '?', '**', 'a*', '*b', '[ab]', '[!a]', '.a', '*.c', '{a,b}', '{a,b}*', 'a?']
NAMES = ['a', 'b', 'ab', 'ba', '.a', 'x.c', 'a.c', 'bb']
cases = []
W = '/tmp/probe_r3/glob/w'
for n in range(1500):
    files = set()
    for _ in range(R.randint(4, 10)): files.add('/'.join(R.choice(NAMES) for _ in range(R.randint(1, 3))))
    files = sorted(f for f in files if not any(g.startswith(f + '/') for g in files))
    dirs = sorted({'/'.join(f.split('/')[:i]) for f in files for i in range(1, f.count('/') + 1)})
    pat = '/'.join(R.choice(SEG) for _ in range(R.choice([1, 2, 2, 3])))
    shutil.rmtree(W, ignore_errors=True); os.makedirs(W)
    for f in files: os.makedirs(os.path.dirname(os.path.join(W, f)), exist_ok=True); open(os.path.join(W, f), 'w').close()
    out = subprocess.run(['bash', '-c', 'shopt -s globstar nullglob; for f in ' + pat + '; do printf "%s\\0" "$f"; done'], cwd=W, capture_output=True, env={'PATH': '/usr/bin:/bin'}).stdout.decode()
    got = sorted({x for x in out.split('\0') if x and os.path.exists(os.path.join(W, x))})
    cases.append({'pat': pat, 'paths': sorted(files + dirs), 'bash': got})
json.dump(cases, open('cases.json', 'w')); print(len(cases), 'cases')
