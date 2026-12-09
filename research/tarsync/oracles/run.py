#!/usr/bin/env python3
"""Run every tarsync oracle over a list of archives and compare them.

usage: run.py [--only a,b] PATHS_FILE > results.jsonl
Each output line: {"path": p, "r": {oracle: {"m": [...], "err"?: ...}}}

As a module: `run(paths, only=None)` -> list of dicts, `split(r)` -> groups of
oracles that agree, among the oracles that did not error."""
import json, os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.join(HERE, 'bin')
CMDS = {
    'gnu': [sys.executable, '-I', os.path.join(HERE, 'gnu', 'oracle.py')],
    'python': [sys.executable, '-I', os.path.join(HERE, 'python', 'oracle.py')],
    'go': [os.path.join(BIN, 'tar-go')],
    'rust': [os.path.join(BIN, 'tar-rs')],
    'node7': ['node', os.path.join(HERE, 'node', 'oracle.js'), '7'],
    'node8': ['node', os.path.join(HERE, 'node', 'oracle.js'), '8'],
}
ORACLES = list(CMDS)
# Secondary reader, not part of the agreement claim: GNU tar --ignore-zeros
# reads past the end marker (concatenated archives). Used to classify S04/S05.
CMDS['gnui'] = CMDS['gnu']
ENV = {'gnui': {'GNU_TAR_EXTRA': '--ignore-zeros'}}

def _batch(name, paths, chunk=2000):
    out = []
    for i in range(0, len(paths), chunk):
        part = paths[i:i + chunk]
        env = {**os.environ, **ENV.get(name, {})}
        r = subprocess.run(CMDS[name], input='\n'.join(part) + '\n', capture_output=True, text=True,
                           encoding='utf-8', errors='surrogateescape', env=env)
        # one JSON object per '\n'-terminated line; str.splitlines would also
        # split inside strings at U+0085 and U+2028, which JSON.stringify
        # (node-tar oracles) leaves unescaped
        lines = r.stdout.split('\n')[:-1]
        if len(lines) != len(part):
            # the oracle process itself crashed: retry one by one to isolate
            lines = []
            for p in part:
                rr = subprocess.run(CMDS[name], input=p + '\n', capture_output=True, text=True,
                                    encoding='utf-8', errors='surrogateescape', env=env)
                ls = rr.stdout.split('\n')[:-1]
                lines.append(ls[0] if ls else json.dumps({'m': [], 'err': 'oracle crashed: ' + rr.stderr[-200:]}))
        out += [json.loads(l) for l in lines]
    return out

def run(paths, only=None, extra=()):
    names = [o for o in ORACLES if not only or o in only] + list(extra)
    with ThreadPoolExecutor(len(names)) as ex:
        res = dict(zip(names, ex.map(lambda n: _batch(n, paths), names)))
    return [{n: res[n][i] for n in names} for i in range(len(paths))]

def key(res):
    return json.dumps(res['m'])

def split(r):
    """Groups of non-erroring oracles that produced the same member list."""
    groups = {}
    for n, res in r.items():
        if 'err' not in res:
            groups.setdefault(key(res), []).append(n)
    return sorted(groups.values(), key=lambda g: (-len(g), g))

if __name__ == '__main__':
    args = sys.argv[1:]
    only = None
    if args and args[0] == '--only':
        only = set(args[1].split(',')); args = args[2:]
    paths = [l.strip() for l in open(args[0]) if l.strip()]
    for p, r in zip(paths, run(paths, only)):
        sys.stdout.write(json.dumps({'path': p, 'r': r}) + '\n')
