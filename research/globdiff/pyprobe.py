#!/usr/bin/env python3
"""Python oracle for crates/globdiff: the string matchers of the standard library.

    python3.X -I pyprobe.py < groups.jsonl > answers.jsonl

Input: one JSON object per line, {"p": pattern, "o": {nocase, dot, ...}, "f": [paths],
"dir": tree}. Output: one line per input line with, per path, '1' match, '0' no match,
'E' raises, '-' not recorded:

  fnmatch     fnmatch.fnmatchcase(path, pattern)                     (every version)
  match       PurePosixPath(path).match(pattern)                     (every version;
              case_sensitive=not nocase from 3.12 on)
  full_match  PurePosixPath(path).full_match(pattern, case_sensitive=not nocase)  (3.13+)
  glob        glob.glob(pattern, root_dir=dir, recursive=True, include_hidden=dot): '1'
              when a result names the path (results with `.` or empty components
              normalized); '-' when "dir" is empty (gen.py leaves it empty for a pattern
              that leaves the tree) or the path cannot be a file in it

gen.py runs it under the pinned interpreters (pins.env) and names the columns
after the version (pathlib311, pathlib312, pathlib313, fullmatch).
"""
import fnmatch
import glob
import json
import sys
from pathlib import PurePosixPath

V = sys.version_info[:2]


def col(f, paths):
    s = ''
    for p in paths:
        try:
            s += '1' if f(p) else '0'
        except Exception:
            s += 'E'
    return s


def rel_ok(path):
    p = path[:-1] if path.endswith('/') else path
    return bool(p) and not p.startswith('/') and all(c not in ('', '.', '..') for c in p.split('/'))


def globcol(g):
    if not g.get('dir'):
        return '-' * len(g['f'])
    got = set()
    for r in glob.glob(g['p'], root_dir=g['dir'], recursive=True, include_hidden=bool(g.get('o', {}).get('dot'))):
        comps = [c for c in r.split('/') if c not in ('', '.')]
        if not r.startswith('/') and '..' not in comps:
            got.add('/'.join(comps))
    return ''.join(('1' if p.rstrip('/') in got else '0') if rel_ok(p) else '-' for p in g['f'])


def main():
    for line in sys.stdin:
        g = json.loads(line)
        pat, paths = g['p'], g['f']
        cs = {} if V < (3, 12) else {'case_sensitive': not g.get('o', {}).get('nocase')}
        out = {
            'version': '%d.%d.%d' % sys.version_info[:3],
            'fnmatch': col(lambda p: fnmatch.fnmatchcase(p, pat), paths),
            'match': col(lambda p: PurePosixPath(p).match(pat, **cs), paths),
        }
        out['glob'] = globcol(g)
        if V >= (3, 13):
            out['full_match'] = col(lambda p: PurePosixPath(p).full_match(pat, **cs), paths)
        sys.stdout.write(json.dumps(out, ensure_ascii=False) + '\n')


if __name__ == '__main__':
    main()
