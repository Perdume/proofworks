"""Re-ask git for every committed case and require the same answers.

    python3 recheck.py [--git /path/to/git] [--jobs 4] FILE...

Exit status 1 if any expect section would change (git behavior drift).
"""
import argparse
import multiprocessing as mp
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gitoracle import Oracle, parse_many  # noqa: E402

_oracle = None
GIT = 'git'


def _init(git):
    global GIT
    GIT = git


def _work(text):
    global _oracle
    if _oracle is None:
        _oracle = Oracle(git=GIT)
    from gitoracle import parse_case
    cid, body = text
    c = parse_case(cid, body)
    want = sorted(c.expect or [])
    _oracle.truth(c)
    got = sorted(c.expect)
    return None if got == want else (cid, sorted(set(want) ^ set(got))[:4])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--git', default='git')
    ap.add_argument('--jobs', type=int, default=os.cpu_count())
    ap.add_argument('files', nargs='+')
    a = ap.parse_args()
    items = []
    for f in a.files:
        cid, buf = None, []
        for line in open(f, encoding='utf-8').read().split('\n'):
            if line.startswith('### '):
                if cid:
                    items.append((cid, '\n'.join(buf)))
                cid, buf = line[4:].rstrip(), []
            elif cid:
                buf.append(line)
        if cid:
            items.append((cid, '\n'.join(buf)))
    with mp.Pool(a.jobs, initializer=_init, initargs=(a.git,)) as pool:
        bad = [r for r in pool.map(_work, items, chunksize=16) if r]
    ver = Oracle(git=a.git).version()
    for cid, diff in bad[:20]:
        print(f'DRIFT {cid}: {diff}')
    print(f'{ver}: {len(items)} cases re-checked, {len(bad)} changed')
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
