#!/usr/bin/env python3
"""Re-reproduce every finding in crates/tarsync/FINDINGS.md.

usage: findings.py [--write]
1. Rebuilds the reproducers with make_repros.py and checks they are
   byte-identical to crates/tarsync/corpus/findings/*.tar.
2. Runs the six pinned reader builds (research/tarsync/oracles) on them and
   checks each reader group's output against expected.txt.
3. Checks the tarsync verdict listed in corpus/findings/INDEX.tsv.
With --write, step 2 rewrites expected.txt instead of comparing.
Exit status 0 means every finding still reproduces."""
import json, os, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))
CORPUS = os.path.join(ROOT, 'crates', 'tarsync', 'corpus', 'findings')
sys.path.insert(0, os.path.join(HERE, '..', 'oracles'))
import run as R  # noqa: E402
import make_repros  # noqa: E402

LETTER = {'gnu': 'g', 'python': 'p', 'go': 'o', 'rust': 'r', 'node7': '7', 'node8': '8'}

def describe(res):
    """Readers grouped by identical output, one line per group."""
    groups = {}
    for o, x in res.items():
        if 'err' in x:
            k = 'error: ' + x['err'].splitlines()[0][:90]
        else:
            k = ' ; '.join(f'{m[0]} {m[1]!r} size={m[3]} mtime={m[8]}' + (f' dev={m[9]}' if m[9] else '')
                           for m in x['m']) or '(no members)'
        groups.setdefault(k, []).append(LETTER[o])
    return [f"  {'+'.join(v):12s} {k}" for k, v in sorted(groups.items(), key=lambda kv: (-len(kv[1]), kv[0]))]

def main():
    write = '--write' in sys.argv
    ok = True
    with tempfile.TemporaryDirectory() as tmp:
        for name, data in make_repros.REPROS.items():
            with open(os.path.join(CORPUS, name), 'rb') as f:
                if f.read() != data:
                    print(f'FAIL {name}: committed reproducer differs from make_repros.py output')
                    ok = False
        names = sorted(make_repros.REPROS)
        res = R.run([os.path.join(CORPUS, n) for n in names])
        out = []
        for n, r in zip(names, res):
            out.append(n)
            out += describe(r)
        text = '\n'.join(out) + '\n'
        exp_path = os.path.join(CORPUS, 'expected.txt')
        if write:
            open(exp_path, 'w').write(text)
            print('wrote', exp_path)
        elif text != open(exp_path).read():
            ok = False
            print('FAIL reader outputs differ from expected.txt:')
            print(text)
        exe = os.path.join(ROOT, 'target', 'release', 'tarsync')
        subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'tarsync', '--bin', 'tarsync'], cwd=ROOT, check=True)
        for line in open(os.path.join(CORPUS, 'INDEX.tsv')):
            if line.startswith('#') or not line.strip():
                continue
            f, finding, want = line.rstrip('\n').split('\t')[:3]
            p = subprocess.run([exe, 'verify', '--policy', 'ambiguity', '--json', os.path.join(CORPUS, f)],
                               capture_output=True, text=True)
            got = json.loads(p.stdout.splitlines()[0])
            got = 'OK' if got['ok'] else got['code']
            if got != want:
                ok = False
                print(f'FAIL {f}: tarsync verdict {got}, expected {want}')
    print(f"findings: {len(make_repros.REPROS)} reproducers, {'all reproduce' if ok else 'MISMATCH'}")
    sys.exit(0 if ok else 1)

if __name__ == '__main__':
    main()
