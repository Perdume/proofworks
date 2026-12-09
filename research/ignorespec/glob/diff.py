"""How other glob libraries compare with bash on recorded glob cases.

    python3 -I diff.py ../../../crates/ignorespec/spec/glob/portable.txt [--json out.json]

Every case (default shell options only: globstar, nullglob, no dotglob, no
nocaseglob) is laid out on disk, and each library is asked for the paths the
case's word matches (impls/: Node, Python, Go and Rust harnesses, installed by
../build-oracles.sh into $ORACLES). A library's answer is compared with bash's
recorded one as a set of existing paths: order, duplicates, a trailing `/`,
a leading `./`, and bash's literal words for names that do not exist are not
differences, and a word bash prints only because it has no pattern
characters counts only if it names an existing path. Everything else a library
returns counts, except `.` (the starting directory), which several list for
`**` by design (FINDINGS.md, "Not counted"). A pattern a library
rejects counts as a difference (bash expands it). Categories name the features of the word, and `dotfiles` marks a
difference made only of paths with a component that starts with `.`.
"""
import argparse
import collections
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
from bashoracle import escape, lay_out, parse_many  # noqa: E402

O = os.environ.get('ORACLES', '/tmp/ignorespec-oracles')


def norm(p: str) -> str:
    p = re.sub('/+', '/', p)
    while p.startswith('./'):
        p = p[2:]
    return p.rstrip('/')


def features(word: str):
    f = []
    if '**' in word:
        f.append('**')
        if re.search(r'(^|/)\*\*(/|$)', word) is None or '***' in word:
            f.append('** inside a segment')
    if '{' in word:
        f.append('{}')
    if '[!' in word:
        f.append('[!')
    if '[^' in word:
        f.append('[^')
    if '[[:' in word:
        f.append('[:class:]')
    if '[[=' in word or '[[.' in word:
        f.append('[=equiv=] [.sym.]')
    if '[]' in word or '[!]' in word or '[^]' in word:
        f.append('] first in bracket')
    if word.endswith('/'):
        f.append('trailing /')
    return f or ['plain']


def run_all(jobs_path):
    cmds = {
        'node': ['node', os.path.join(here, 'impls/node_glob.js'), jobs_path],
        'python': [sys.executable, '-I', os.path.join(here, 'impls/py_glob.py'), jobs_path],
        'go': [os.path.join(O, 'bin/go-glob-harness'), jobs_path],
        'rust': [os.path.join(O, 'bin/glob-rs-harness'), jobs_path],
    }
    res = collections.defaultdict(dict)
    for lang, cmd in cmds.items():
        r = subprocess.run(cmd, capture_output=True, text=True, env=dict(os.environ, ORACLES=O, NODE_NO_WARNINGS='1'))
        if r.returncode != 0:
            sys.exit(f'{lang} harness failed: {r.stderr[-2000:]}')
        for line in r.stdout.splitlines():
            if line.strip():
                o = json.loads(line)
                res[o['impl']][o['id']] = o
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('files', nargs='+')
    ap.add_argument('--json', help='write every difference here')
    a = ap.parse_args()
    cases = [c for f in a.files for c in parse_many(open(f).read()) if not c.config]
    tmp = tempfile.mkdtemp(prefix='globdiff')
    jobs = []
    for k, c in enumerate(cases):
        root = os.path.join(tmp, f'c{k}').encode()
        lay_out(c, root)
        universe = set()
        for t in c.tree:
            parts = t.rstrip(b'/').split(b'/')
            for i in range(1, len(parts)):
                universe.add((b'/'.join(parts[:i]), True))
            universe.add((t.rstrip(b'/'), t.endswith(b'/')))
        jobs.append({'id': c.id, 'root': root.decode(), 'word': c.word.decode(),
                     'paths': sorted([p.decode(), d] for p, d in universe)})
    jobs_path = os.path.join(tmp, 'jobs.jsonl')
    with open(jobs_path, 'w') as f:
        for j in jobs:
            f.write(json.dumps(j) + '\n')
    res = run_all(jobs_path)
    by_id = {c.id: c for c in cases}
    exist = {j['id']: {p for p, _ in j['paths']} for j in jobs}
    dirs = {j['id']: {p for p, d in j['paths'] if d} for j in jobs}
    report, details = [], {}
    for impl in sorted(res, key=str.lower):
        wrong, cats, ex = 0, collections.Counter(), []
        for j in jobs:
            o = res[impl].get(j['id'])
            c = by_id[j['id']]
            # bash prints a word without pattern characters as it is: count it
            # only if it names something that exists (a directory, with a /)
            want = {norm(w.decode()) for w in c.expect
                    if norm(w.decode()) in (dirs if w.endswith(b'/') else exist)[j['id']]}
            if o is None or 'error' in o:
                got, err = None, (o or {}).get('error', 'no answer')
            else:
                got, err = {norm(p) for p in o['out']} - {'.', ''}, None
            if got == want:
                continue
            wrong += 1
            fs = features(j['word'])
            diff = sorted((want ^ got) if got is not None else want)
            if got is not None and diff and all(any(x.startswith('.') for x in d.split('/')) for d in diff):
                fs = fs + ['dotfiles']
            if err:
                fs = fs + ['rejects the pattern']
            cats.update(fs)
            ex.append((len(j['word']) + len(c.tree), j['word'], sorted(want), sorted(got) if got is not None else err))
        ex.sort()
        details[impl] = [{'word': w, 'bash': b, 'impl': g} for _, w, b, g in ex]
        report.append((impl, wrong, cats, ex[:3]))
    n = len(jobs)
    print(f'# {n} cases, default options (globstar on, no dotglob), bash 5.3 recorded answers')
    print(f'{"implementation":24} {"differs":>14}  categories (cases)')
    for impl, wrong, cats, ex in report:
        top = ', '.join(f'{k} {v}' for k, v in cats.most_common(6))
        print(f'{impl:24} {wrong:5} ({100 * wrong / n:4.1f}%)  {top}')
    print()
    for impl, wrong, cats, ex in report:
        for _, w, b, g in ex:
            print(f'{impl:24} {w!r}: bash {b}, {impl} {g}')
    if a.json:
        json.dump(details, open(a.json, 'w'), indent=1)
    shutil.rmtree(tmp, ignore_errors=True)


if __name__ == '__main__':
    main()
