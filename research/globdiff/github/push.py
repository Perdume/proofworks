#!/usr/bin/env python3
"""Push the GitHub filter oracle (cases.py) to throwaway branches.

Run from a clone of this repository whose `origin` accepts pushes of workflow
files. Commits are built with git plumbing (no checkout is touched), every
commit is an orphan or a child of the phase's base commit, so no other
workflow of the repository is in them.

  python3 -I push.py check                 every path case, once, on oracle/gha-filters-check
  python3 -I push.py check2                the syntax probes, once, on oracle/gha-filters-check2
  python3 -I push.py check3                the second round of probes, on oracle/gha-filters-check3
  python3 -I push.py canary [N...]         every probe with a README canary, in CANARY_SPLIT parts
  python3 -I push.py round2                canary round 4 and the second paths round
  python3 -I push.py paths --skip ID,...   the paths phase without the refused cases
  python3 -I push.py refs [COMMIT]         the refs and tags phases (COMMIT: resume with that refs commit)
  python3 -I push.py delete                delete every oracle/gha-filters-* branch and tag

Each command prints the pushed refs and commits; collect.py reads the runs.
"""
import os
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import cases  # noqa: E402

REMOTE = os.environ.get('ORACLE_REMOTE', 'origin')
BATCH = 10
PAUSE = 20


def git(*args, input=None):
    r = subprocess.run(['git', *args], input=input, capture_output=True, check=False)
    if r.returncode != 0:
        sys.stderr.write(r.stderr.decode('utf-8', 'replace'))
        raise SystemExit('git %s failed' % ' '.join(args[:2]))
    return r.stdout.decode('utf-8').strip()


def blob(data):
    return git('hash-object', '-w', '--stdin', input=data)


def tree(entries):
    """entries: {name: bytes | dict}"""
    lines = []
    for name, v in entries.items():
        if isinstance(v, dict):
            lines.append(b'040000 tree ' + tree(v).encode() + b'\t' + name.encode('utf-8') + b'\0')
        else:
            lines.append(b'100644 blob ' + blob(v).encode() + b'\t' + name.encode('utf-8') + b'\0')
    return git('mktree', '-z', input=b''.join(lines))


def put(root, path, data):
    parts = path.split('/')
    d = root
    for p in parts[:-1]:
        d = d.setdefault(p, {})
        assert isinstance(d, dict), path
    assert parts[-1] not in d, path
    d[parts[-1]] = data


def commit(t, msg, parent=None):
    args = ['commit-tree', t, '-m', msg]
    if parent:
        args += ['-p', parent]
    return git(*args)


def workflows_tree(phase, skip=()):
    with tempfile.TemporaryDirectory() as d:
        cases.write_workflows(d, phase, skip)
        root = {}
        for f in sorted(os.listdir(d)):
            with open(os.path.join(d, f), 'rb') as fh:
                put(root, '.github/workflows/' + f, fh.read())
    return root


def push(refspecs):
    """Push in batches; GitHub creates one push event per ref."""
    for i in range(0, len(refspecs), BATCH):
        part = refspecs[i:i + BATCH]
        for attempt in range(4):
            r = subprocess.run(['git', 'push', '--porcelain', REMOTE, *part], capture_output=True)
            if r.returncode == 0:
                break
            sys.stderr.write(r.stderr.decode('utf-8', 'replace'))
            time.sleep(2 ** (attempt + 1))
        else:
            raise SystemExit('push failed')
        for s in part:
            print(s, flush=True)
        if i + BATCH < len(refspecs):
            time.sleep(PAUSE)


def cmd_check(phase):
    root = workflows_tree(phase)
    put(root, 'README', b'globdiff GitHub filter oracle: refused-pattern check (research/globdiff/github)\n')
    c = commit(tree(root), 'globdiff oracle: refused-pattern check (%s)' % phase)
    push(['%s:refs/heads/%s%s' % (c, cases.BRANCH_CHECK, phase[len('check'):])])


def cmd_canary(parts):
    for n in parts:
        phase = 'canary%d' % n
        root = workflows_tree(phase)
        put(root, 'README', b'globdiff GitHub filter oracle: canary round (research/globdiff/github)\n')
        c = commit(tree(root), 'globdiff oracle: canary round %d' % n)
        push(['%s:refs/heads/%s%d' % (c, cases.BRANCH_CANARY, n)])
        time.sleep(PAUSE)


def cmd_round2():
    root = workflows_tree('canary4')
    put(root, 'README', b'globdiff GitHub filter oracle: canary round (research/globdiff/github)\n')
    c = commit(tree(root), 'globdiff oracle: canary round 4')
    push(['%s:refs/heads/%s4' % (c, cases.BRANCH_CANARY)])
    time.sleep(PAUSE)
    base = workflows_tree('paths2')
    put(base, 'README', b'globdiff GitHub filter oracle: paths round 2 (research/globdiff/github)\n')
    b = commit(tree(base), 'globdiff oracle: paths round 2 base')
    push(['%s:refs/heads/oracle/gha-filters-base2' % b])
    time.sleep(PAUSE)
    specs = []
    for sid, files in cases.path_sets2():
        root = workflows_tree('paths2')
        put(root, 'README', b'globdiff GitHub filter oracle: paths round 2 (research/globdiff/github)\n')
        for f in files:
            put(root, f, ('%s\n' % sid).encode())
        c = commit(tree(root), 'globdiff oracle: %s' % sid, b)
        specs.append('%s:refs/heads/%s%s' % (c, cases.PREFIX_Q, sid))
    push(specs)


def cmd_paths(skip):
    base = workflows_tree('paths', skip)
    put(base, 'README', b'globdiff GitHub filter oracle: paths phase (research/globdiff/github)\n')
    b = commit(tree(base), 'globdiff oracle: paths base')
    # The base goes first under a name no case matches, so each set's branch
    # is diffed against it.
    push(['%s:refs/heads/oracle/gha-filters-base' % b])
    time.sleep(PAUSE)
    specs = []
    for sid, files in cases.path_sets():
        root = workflows_tree('paths', skip)
        put(root, 'README', b'globdiff GitHub filter oracle: paths phase (research/globdiff/github)\n')
        for f in files:
            put(root, f, ('%s\n' % sid).encode())
        c = commit(tree(root), 'globdiff oracle: %s' % sid, b)
        specs.append('%s:refs/heads/%s%s' % (c, cases.PREFIX_P, sid))
    push(specs)


def cmd_refs(start=None):
    """A ref that is a directory of another (`feature`, `feature/x`) cannot
    exist at the same time, so those go last, after the others are deleted
    (deleting a branch triggers no push workflow)."""
    root = workflows_tree('refs')
    root['.github']['workflows'].update(workflows_tree('tags')['.github']['workflows'])
    put(root, 'README', b'globdiff GitHub filter oracle: refs phase (research/globdiff/github)\n')
    r = start or commit(tree(root), 'globdiff oracle: refs')
    print('refs commit', r, flush=True)
    late = [x for x in cases.REFS if any(y.startswith(x + '/') for y in cases.REFS)]
    have = git('ls-remote', REMOTE, 'refs/heads/' + cases.PREFIX_R + '*')
    have = {l.split('\t')[1][len('refs/heads/' + cases.PREFIX_R):] for l in have.splitlines() if l}
    push(['%s:refs/heads/%s%s' % (r, cases.PREFIX_R, ref) for ref in cases.REFS if ref not in late and ref not in have])
    time.sleep(PAUSE)
    push([':refs/heads/%s%s' % (cases.PREFIX_R, y) for x in late for y in cases.REFS if y.startswith(x + '/')])
    push(['%s:refs/heads/%s%s' % (r, cases.PREFIX_R, ref) for ref in late])
    time.sleep(PAUSE)
    tags = ['%s:refs/tags/%s%s' % (r, cases.PREFIX_T, t) for t in cases.TAGS]
    global BATCH
    BATCH = 1  # GitHub drops the events of a push with more than three tags
    push(tags)


def cmd_delete():
    out = git('ls-remote', REMOTE, 'refs/heads/oracle/gha-filters*', 'refs/tags/oracle/gha-filters*')
    refs = [l.split('\t')[1] for l in out.splitlines() if l]
    if refs:
        push([':' + r for r in refs])
    print(len(refs), 'refs deleted')


def main():
    a = sys.argv[1:]
    if a in (['check'], ['check2'], ['check3']):
        cmd_check(a[0])
    elif a == ['round2']:
        cmd_round2()
    elif a[:1] == ['canary']:
        cmd_canary([int(x) for x in a[1:]] or range(cases.CANARY_SPLIT))
    elif a[:1] == ['paths']:
        skip = set()
        if a[1:2] == ['--skip']:
            skip = set(x for x in a[2].split(',') if x)
        cmd_paths(skip)
    elif a[:1] == ['refs']:
        cmd_refs(a[1] if len(a) > 1 else None)
    elif a == ['delete']:
        cmd_delete()
    else:
        raise SystemExit(__doc__)


if __name__ == '__main__':
    main()
