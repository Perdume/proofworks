"""Shrink a case on which an implementation disagrees with git.

    python3 minimize.py --impl NAME [--git GIT] CASEFILE ID [ID...]

Greedy delta debugging: drop ignore files, then lines, then tree files,
then shorten names, as long as the implementation still disagrees with git
(or still errors). Prints each minimized case in the case format with git's
expect section and the implementation's answer as a comment.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, '..'))
from gitoracle import Case, Oracle, parse_many, EXCL, INFO  # noqa: E402

ORACLES = os.environ.get('ORACLES', '/tmp/ignorespec-oracles')
HARNESS = {
    'py': ['python3', os.path.join(HERE, 'py_impls.py')],
    'node': ['node', os.path.join(HERE, 'node_impls.js')],
    'go': [os.path.join(ORACLES, 'bin', 'go-harness')],
    'rs': [os.path.join(ORACLES, 'bin', 'rs-harness')],
}
IMPL_HARNESS = {
    'pathspec.GitIgnoreSpec': 'py', 'pathspec.gitwildmatch': 'py', 'gitignore_parser': 'py', 'libgit2': 'py',
    'dulwich': 'py', 'node-ignore': 'node', 'node-ignore(ignorecase:false)': 'node', 'go-git matcher': 'go',
    'sabhiram': 'go', 'go-git status': 'go', 'ignore Gitignore API': 'rs', 'gix-ignore': 'rs',
    'ignore WalkBuilder': 'rs', 'git-pkgs/gitignore': 'go',
}


def run_impl(impl, case, root):
    """Materialize one case, run the implementation, return its answer."""
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    path = os.path.join(root, 'cases.txt')
    open(path, 'w').write(case.render())
    subprocess.run([sys.executable, os.path.join(HERE, 'materialize.py'), os.path.join(root, 'm'), path],
                   check=True, capture_output=True)
    man = os.path.join(root, 'm', 'manifest.jsonl')
    if not open(man).read().strip():
        return None
    out = subprocess.run([*HARNESS[IMPL_HARNESS[impl]], man], capture_output=True, text=True).stdout
    for line in out.splitlines():
        r = json.loads(line)
        if r['impl'] == impl:
            return r
    return None


def git_files(case):
    return sorted(e[1].decode() for e in case.expect if e[0] == 'I' and not e[2])


def disagrees(impl, case, oracle, root, want_error):
    try:
        oracle.truth(case)
    except Exception:
        return False
    r = run_impl(impl, case, root)
    if r is None:
        return False
    if 'error' in r:
        return want_error is None or r['error'].split(':')[0] == want_error
    return want_error is None and r['ignored'] != git_files(case)


def clone(c):
    return Case(c.id, files=list(c.files), tree=list(c.tree), ignorecase=c.ignorecase, before_252=c.before_252)


def candidates(c):
    # drop a whole ignore file
    for i in range(len(c.files)):
        d = clone(c)
        del d.files[i]
        if d.files:
            yield d
    # drop one line of a file
    for i, (n, content) in enumerate(c.files):
        lines = content.split(b'\n')[:-1]
        for j in range(len(lines)):
            if len(lines) == 1:
                continue
            d = clone(c)
            d.files[i] = (n, b''.join(l + b'\n' for k, l in enumerate(lines) if k != j))
            yield d
    # drop a tree file
    for i in range(len(c.tree)):
        d = clone(c)
        del d.tree[i]
        yield d
    # shorten a path: drop its last component
    for i, t in enumerate(c.tree):
        if b'/' in t:
            d = clone(c)
            d.tree[i] = t.rsplit(b'/', 1)[0]
            if not any(o.startswith(d.tree[i] + b'/') for o in d.tree) and d.tree[i] not in c.tree:
                yield d


def valid(c):
    t = set(c.tree)
    names = {n.encode() for n, _ in c.files if n not in (INFO, EXCL)}
    for f in t | names:
        for g in t:
            if g.startswith(f + b'/'):
                return False
    # a nested .gitignore needs its directory to exist: fine, writing it creates it
    return True


def minimize(impl, case, oracle, root):
    first = run_impl(impl, oracle.truth(case), root)
    want_error = first['error'].split(':')[0] if first and 'error' in first else None
    if not disagrees(impl, case, oracle, root, want_error):
        return None, None
    changed = True
    while changed:
        changed = False
        for d in candidates(case):
            if valid(d) and disagrees(impl, d, oracle, root, want_error):
                case = d
                changed = True
                break
    oracle.truth(case)
    return case, run_impl(impl, case, root)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--impl', required=True)
    ap.add_argument('--git', default='git')
    ap.add_argument('casefile')
    ap.add_argument('ids', nargs='+')
    a = ap.parse_args()
    cases = {c.id: c for c in parse_many(open(a.casefile, encoding='utf-8').read())}
    oracle = Oracle(git=a.git)
    root = tempfile.mkdtemp(prefix='ignorespec-min-')
    for cid in a.ids:
        c, r = minimize(a.impl, cases[cid], oracle, root)
        if c is None:
            print(f'# {cid}: no disagreement to minimize')
            continue
        c.id = f'{cid}-min'
        print(c.render(), end='')
        print(f'# {a.impl}: {json.dumps(r.get("ignored", r.get("error")))}\n')
    shutil.rmtree(root, ignore_errors=True)
    oracle.close()


if __name__ == '__main__':
    main()
