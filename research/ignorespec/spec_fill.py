"""Fill (or check) the expect sections of the ```case blocks in SPEC.md
with git's answers.

    python3 spec_fill.py crates/ignorespec/SPEC.md           # rewrite in place
    python3 spec_fill.py crates/ignorespec/SPEC.md --check   # fail if git now disagrees
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gitoracle import Oracle, parse_case  # noqa: E402

BLOCK = re.compile(r'^```case\n(.*?)^```$', re.S | re.M)


def main():
    path = sys.argv[1]
    check = '--check' in sys.argv
    text = open(path, encoding='utf-8').read()
    oracle = Oracle()
    n, changed = 0, []

    def fill(m):
        nonlocal n
        n += 1
        body = m.group(1)
        c = parse_case(f'example {n}', body)
        old = c.expect
        oracle.truth(c)
        new = c.render(header=False)
        if old is not None and sorted(old) != sorted(c.expect):
            changed.append(n)
        elif old is None:
            changed.append(n)
        return '```case\n' + new + '```'

    out = BLOCK.sub(fill, text)
    oracle.close()
    if check:
        if changed:
            print(f'{path}: git ({oracle.version() if False else "installed git"}) disagrees with examples {changed}')
            sys.exit(1)
        print(f'{path}: all {n} examples agree with git')
    else:
        open(path, 'w', encoding='utf-8').write(out)
        print(f'{path}: {n} examples, {len(changed)} filled or changed: {changed}')


if __name__ == '__main__':
    main()
