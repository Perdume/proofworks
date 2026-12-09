"""Re-check the glob findings: every library still answers each reproducer
the way FINDINGS.md says.

    python3 -I check.py            exit 1 if an answer changed
    python3 -I check.py --update   rewrite expected.json from the current answers

repros.txt holds the reproducers (bash 5.3's answers in their expect
sections; `bashoracle.py recheck` re-asks bash). expected.json maps each
reproducer to the libraries it is about and their answers: the paths as a
sorted list (normalized as in diff.py, `.` kept), or "error: <type>" when
the library throws. The other libraries' answers are printed for reference.
"""
import json
import os
import shutil
import sys
import tempfile

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(here))
from bashoracle import lay_out, parse_many  # noqa: E402
from diff import norm, run_all  # noqa: E402


# The libraries each finding is about (recorded by --update), and libraries
# that get it right, kept for contrast.
FOCUS = {
    'G1-bracket-negation': ['picomatch', 'micromatch', 'picomatch {posix:true}', 'micromatch {posix:true}'],
    'G2-negated-bracket-with-close-bracket': ['picomatch', 'micromatch', 'picomatch {posix:true}'],
    'G3-leading-period-negated-bracket': ['picomatch {posix:true}', 'micromatch {posix:true}', 'fast-glob',
                                          'tinyglobby', 'glob'],
    'G4-trailing-slash': ['tinyglobby', 'fast-glob'],
    'G5-bracket-matches-dot-entry': ['tinyglobby', 'glob'],
    'G6-question-mark-directory': ['fast-glob', 'tinyglobby'],
    'G7-file-as-directory-error': ['fast-glob'],
    'G8-file-slash-globstar': ['glob', 'node:fs.globSync', 'tinyglobby', 'wcmatch.glob'],
    'G9-brace-sequence-step-zero': ['node:fs.globSync', 'glob'],
    'G10-class-then-hyphen': ['node:fs.globSync', 'glob'],
    'G11-globstar-hidden-directory': ['node:fs.globSync', 'glob', 'tinyglobby', 'rust glob'],
    'G12-print-class': ['node:fs.globSync', 'glob'],
    'G13-negated-close-bracket-and-class': ['minimatch', 'glob', 'wcmatch.glob'],
}


def answer(o):
    if o is None:
        return 'no answer'
    if 'error' in o:
        e = o['error']
        for kind in ('RangeError', 'SyntaxError', 'Invalid array length', 'Invalid regular expression', 'ENOTDIR'):
            if kind in e:
                return f'error: {kind}'
        return 'error: ' + e.split(':')[0][:40]
    return sorted({norm(p) for p in o['out']} - {''})


def main():
    update = '--update' in sys.argv
    cases = parse_many(open(os.path.join(here, 'repros.txt')).read())
    tmp = tempfile.mkdtemp(prefix='globfind')
    jobs = []
    for k, c in enumerate(cases):
        if any(b >= 0x80 for t in c.tree for b in t):
            continue  # bash-only reproducer
        root = os.path.join(tmp, f'c{k}').encode()
        lay_out(c, root)
        paths = set()
        for t in c.tree:
            parts = t.rstrip(b'/').split(b'/')
            for i in range(1, len(parts)):
                paths.add((b'/'.join(parts[:i]).decode(), True))
            paths.add((t.rstrip(b'/').decode(), t.endswith(b'/')))
        jobs.append({'id': c.id, 'root': root.decode(), 'word': c.word.decode(), 'paths': sorted(map(list, paths))})
    jp = os.path.join(tmp, 'jobs.jsonl')
    with open(jp, 'w') as f:
        for j in jobs:
            f.write(json.dumps(j) + '\n')
    res = run_all(jp)
    shutil.rmtree(tmp, ignore_errors=True)
    ep = os.path.join(here, 'expected.json')
    expected = json.load(open(ep)) if os.path.exists(ep) else {}
    changed = 0
    for j in jobs:
        bash = sorted({norm(w.decode()) for w in next(c for c in cases if c.id == j['id']).expect})
        print(f'{j["id"]}  {j["word"]!r}  bash {bash}')
        mine = expected.get(j['id'], {})
        for impl in sorted(res, key=str.lower):
            got = answer(res[impl].get(j['id']))
            if update and impl in FOCUS.get(j['id'], []):
                mine[impl] = got
            if impl in mine:
                ok = mine[impl] == got
                changed += not ok
                print(f'  {"  " if ok else "!!"} {impl:24} {got}' + ('' if ok else f'   (recorded {mine[impl]})'))
            elif got != bash and not ('**' in j['word'] and got == sorted(set(bash) | {'.'})):
                print(f'     {impl:24} {got}   (differs, not part of the finding)')
        expected[j['id']] = mine
    if update:
        json.dump(expected, open(ep, 'w'), indent=1, sort_keys=True)
        print('expected.json rewritten')
        return 0
    n = sum(len(v) for v in expected.values())
    print(f'glob findings: {n} recorded library answers, {changed} changed')
    return 1 if changed else 0


if __name__ == '__main__':
    sys.exit(main())
