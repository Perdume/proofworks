"""Fill (or check) the expect sections of the ```case blocks in SPEC.md
with git's answers.

    python3 spec_fill.py SPEC.md [--git GIT] [--legacy-git GIT] [--check]

Blocks with `config before-2.52` are answered by --legacy-git (a git older
than 2.52.0, default `git`), all others by --git (2.52.0 or later). With
--check nothing is written and the exit status is 1 if any answer changed.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gitoracle import Oracle, parse_case  # noqa: E402

BLOCK = re.compile(r'^```case\n(.*?)^```$', re.S | re.M)


def main():
    import argparse
    ap = argparse.ArgumentParser()
    ap.add_argument('path')
    ap.add_argument('--git', default='git')
    ap.add_argument('--legacy-git', default='git')
    ap.add_argument('--check', action='store_true')
    a = ap.parse_args()
    path, check = a.path, a.check
    text = open(path, encoding='utf-8').read()
    current, legacy = Oracle(git=a.git), Oracle(git=a.legacy_git)
    if current.before_252 or not legacy.before_252:
        sys.exit(f'need --git >= 2.52 ({current.version()}) and --legacy-git < 2.52 ({legacy.version()})')
    n, changed = 0, []

    def fill(m):
        nonlocal n
        n += 1
        body = m.group(1)
        c = parse_case(f'example {n}', body)
        old = c.expect
        (legacy if c.before_252 else current).truth(c)
        new = c.render(header=False)
        if old is not None and sorted(old) != sorted(c.expect):
            changed.append(n)
        elif old is None:
            changed.append(n)
        return '```case\n' + new + '```'

    out = BLOCK.sub(fill, text)
    vers = f'{current.version()} / {legacy.version()}'
    current.close()
    legacy.close()
    if check:
        if changed:
            print(f'{path}: {vers} disagree with examples {changed}')
            sys.exit(1)
        print(f'{path}: all {n} examples agree with {vers}')
    else:
        open(path, 'w', encoding='utf-8').write(out)
        print(f'{path}: {n} examples, {len(changed)} filled or changed: {changed}')


if __name__ == '__main__':
    main()
