"""Python-side glob functions. Reads JOBS.jsonl, prints one JSON line per (impl, job).

    python3 -I py_glob.py JOBS.jsonl > out_py.jsonl

  glob.glob(recursive=True)      the standard library (Python running this)
  pathlib.Path.glob              the standard library
  wcmatch.glob.glob              wcmatch 13.0, flags GLOBSTAR | BRACE (its
                                 documented way to get bash's ** and {})
Every function runs in the laid-out tree with its defaults otherwise.
"""
import glob
import json
import os
import pathlib
import sys

sys.path.insert(0, os.path.join(os.environ.get('ORACLES', '/tmp/ignorespec-oracles'), 'py-glob'))
from wcmatch import glob as wglob  # noqa: E402

IMPLS = {
    'python glob.glob': lambda w, root: glob.glob(w, root_dir=root, recursive=True),
    'python pathlib.glob': lambda w, root: [str(p.relative_to(root)) for p in pathlib.Path(root).glob(w)],
    'wcmatch.glob': lambda w, root: wglob.glob(w, flags=wglob.GLOBSTAR | wglob.BRACE, root_dir=root),
}

for line in open(sys.argv[1]):
    j = json.loads(line)
    for name, f in IMPLS.items():
        try:
            print(json.dumps({'id': j['id'], 'impl': name, 'out': [str(x) for x in f(j['word'], j['root'])]}))
        except Exception as e:  # noqa: BLE001 - a rejected pattern is a result too
            print(json.dumps({'id': j['id'], 'impl': name, 'error': f'{type(e).__name__}: {e}'}))
