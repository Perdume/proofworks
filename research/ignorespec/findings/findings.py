"""Re-run every FINDINGS.md reproducer against git and the other implementations.

    python3 findings.py [--git GIT] fill            rewrite findings.txt expect sections from git
    python3 findings.py [--git GIT] check           git must still give the recorded answers, and
                                                    every implementation must still give its
                                                    recorded (wrong) answer from expected.json
    python3 findings.py [--git GIT] record          rewrite expected.json from a fresh run

crates/ignorespec/spec/cases/findings.txt holds the minimal cases in the conformance case format; its expect
sections come from git (`fill`). The implementations are run through the
harnesses in ../impls (see ../README.md for installing them). A harness that is
not installed is reported as SKIP and does not fail `check`; `check --strict`
fails on SKIP too.

The ripgrep binary is checked separately (`rg` on PATH): the global excludes
file (core.excludesFile from ~/.gitconfig) is matched relative to the path
ripgrep was given, not the repository root.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
IMPLS = os.path.join(HERE, '..', 'impls')
sys.path.insert(0, os.path.join(HERE, '..'))
from gitoracle import Oracle, parse_many  # noqa: E402

REPROS = os.path.join(HERE, '..', '..', '..', 'crates', 'ignorespec', 'spec', 'cases', 'findings.txt')
EXPECTED = os.path.join(HERE, 'expected.json')
ORACLES = os.environ.get('ORACLES', '/tmp/ignorespec-oracles')
HARNESS = {
    'py': ['python3', os.path.join(IMPLS, 'py_impls.py')],
    'node': ['node', os.path.join(IMPLS, 'node_impls.js')],
    'go': [os.path.join(ORACLES, 'bin', 'go-harness')],
    'rs': [os.path.join(ORACLES, 'bin', 'rs-harness')],
}


def fill(git):
    text = open(REPROS, encoding='utf-8').read()
    head = [l for l in text.split('\n') if l.startswith('# ')][:1]
    o = Oracle(git=git)
    out = []
    for c in parse_many(text):
        o.truth(c)
        out.append(c.render())
    o.close()
    with open(REPROS, 'w', encoding='utf-8') as fh:
        fh.write('\n'.join(head) + '\n' + ''.join(out))
    print(f'{o.version()}: {len(out)} reproducers filled')


def recheck(git):
    o = Oracle(git=git)
    bad = []
    for c in parse_many(open(REPROS, encoding='utf-8').read()):
        want = sorted(c.expect or [])
        o.truth(c)
        if sorted(c.expect) != want:
            bad.append(c.id)
    ver = o.version()
    o.close()
    return ver, bad


def answer(r):
    if 'error' in r:
        msg = r['error']
        return 'error: ' + (msg.split(':')[0] if not msg.startswith('crash') else msg)
    return r['ignored']


def run_impls():
    tmp = tempfile.mkdtemp(prefix='ignorespec-findings-')
    try:
        subprocess.run([sys.executable, os.path.join(IMPLS, 'materialize.py'), tmp, REPROS], check=True)
        man = os.path.join(tmp, 'manifest.jsonl')
        git = {}
        for line in open(man):
            m = json.loads(line)
            git[m['id']] = sorted(m['git'])
        got, skipped = {}, []
        for name, cmd in HARNESS.items():
            exe = cmd[-1] if name in ('go', 'rs') else cmd[0]
            if not shutil.which(exe) and not os.access(exe, os.X_OK):
                skipped.append(name)
                continue
            r = subprocess.run(cmd + [man], capture_output=True, text=True)
            if r.returncode != 0 and not r.stdout:
                skipped.append(f'{name} (exit {r.returncode}: {r.stderr.strip()[-200:]})')
                continue
            for l in r.stdout.splitlines():
                x = json.loads(l)
                got.setdefault(x['impl'], {})[x['id']] = answer(x)
        return git, got, skipped
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def rg_global_excludes():
    """ripgrep: an anchored rule in the global excludes file, searched from
    the root, from a subdirectory, and with an absolute path."""
    rg = shutil.which('rg')
    if not rg:
        return None
    tmp = tempfile.mkdtemp(prefix='ignorespec-rg-')
    try:
        repo, home = os.path.join(tmp, 'repo'), os.path.join(tmp, 'home')
        os.makedirs(os.path.join(repo, 'sub'))
        os.makedirs(home)
        subprocess.run(['git', 'init', '-q', repo], check=True)
        for f in ('secret', 'sub/secret'):
            open(os.path.join(repo, f), 'w').write('x\n')
        excl = os.path.join(tmp, 'excludes')
        open(excl, 'w').write('/secret\n')
        open(os.path.join(home, '.gitconfig'), 'w').write(f'[core]\n\texcludesFile = {excl}\n')
        env = dict(os.environ, HOME=home, XDG_CONFIG_HOME=os.path.join(home, '.config'), GIT_CONFIG_NOSYSTEM='1')
        env.pop('RIPGREP_CONFIG_PATH', None)

        def files(cwd, *args):
            r = subprocess.run([rg, '--files', '--no-config', *args], cwd=cwd, env=env, capture_output=True, text=True)
            return sorted(os.path.relpath(os.path.join(cwd, p), repo) for p in r.stdout.split())

        ver = subprocess.run([rg, '--version'], capture_output=True, text=True).stdout.split('\n')[0]
        g = subprocess.run(['git', 'ls-files', '-o', '--exclude-standard'], cwd=repo, env=env,
                           capture_output=True, text=True).stdout.split()
        return {
            'version': ver,
            'git': sorted(g),
            'rg at root': files(repo),
            'rg in sub/': files(os.path.join(repo, 'sub')),
            'rg with absolute path': files('/', repo),
        }
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def table(git, got):
    ids = list(git)
    w = max(len(i) for i in ids)
    impls = sorted(got)
    print(' ' * (w + 2) + '  '.join(f'{i:>3}' for i in range(len(impls))))
    for k, i in enumerate(impls):
        print(f'  [{k}] {i}')
    for cid in ids:
        cells = []
        for i in impls:
            a = got[i].get(cid)
            cells.append('  .' if a is None else '  =' if a == git[cid] else '  E' if isinstance(a, str) else '  x')
        print(f'{cid:<{w}}  ' + ' '.join(cells))
    print('(= same as git, x different, E error/crash, . not run)')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--git', default='git')
    ap.add_argument('--strict', action='store_true')
    ap.add_argument('cmd', choices=['fill', 'check', 'record'])
    a = ap.parse_args()
    if a.cmd == 'fill':
        fill(a.git)
        return
    ver, bad = recheck(a.git)
    print(f'{ver}: {len(parse_many(open(REPROS, encoding="utf-8").read()))} reproducers, {len(bad)} changed {bad}')
    git, got, skipped = run_impls()
    rg = rg_global_excludes()
    table(git, got)
    if rg:
        print('ripgrep global excludes (/secret):', json.dumps(rg))
    if a.cmd == 'record':
        rec = {'impls': got, 'rg': rg}
        with open(EXPECTED, 'w') as fh:
            json.dump(rec, fh, indent=1, sort_keys=True)
            fh.write('\n')
        print(f'recorded {sum(len(v) for v in got.values())} answers from {len(got)} implementations')
        sys.exit(1 if bad else 0)
    rec = json.load(open(EXPECTED))
    changed = []
    for impl, answers in rec['impls'].items():
        if impl not in got:
            continue
        for cid, want in answers.items():
            if got[impl].get(cid) != want:
                changed.append(f'{impl} {cid}: recorded {want}, now {got[impl].get(cid)}')
    if rg and rec.get('rg') and rg != rec['rg']:
        changed.append(f'ripgrep: recorded {rec["rg"]}, now {rg}')
    missing = sorted(set(rec['impls']) - set(got))
    for c in changed:
        print('CHANGED', c)
    print(f'findings: {len(rec["impls"]) - len(missing)} implementations re-run, {len(missing)} skipped {skipped}, '
          f'{len(changed)} answers changed, git drift {len(bad)}')
    sys.exit(1 if bad or changed or (a.strict and missing) else 0)


if __name__ == '__main__':
    main()
