"""The ignorespec CLI against git on real repositories.

    python3 cli_diff.py --bin target/release/ignorespec [--git GIT] [--n 300] [--seed 0]

For random cases of every profile, build a repository (settings in
.git/config, an empty HOME), then require byte-identical output from
  git check-ignore -v -n -z --stdin     vs  ignorespec check -v -n -z --stdin
  git check-ignore --stdin (quoted)     vs  ignorespec check --stdin
  git ls-files -z -o --exclude-standard vs  ignorespec ls -z
  git ls-files -z -o -i --exclude-standard  vs  ignorespec ls -i -z
Some files are tracked (git add -f) to exercise the index reader.
"""
import argparse
import os
import random
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gen import Gen  # noqa: E402
from gitoracle import EXCL, INFO  # noqa: E402


DIALECT = []


def run_case(c, root, git, binary, env, r):
    wt = os.path.join(root, 'w')
    shutil.rmtree(wt, ignore_errors=True)
    os.makedirs(wt)
    fmt = ['--object-format=sha256'] if r.random() < .2 else []
    subprocess.run([git, 'init', '-q', *fmt, wt], check=True, env=env)
    names = dict(c.files)
    for f in c.tree:
        p = os.path.join(wt.encode(), f)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, 'wb').close()
    for n, content in c.files:
        if n in (INFO, EXCL):
            continue
        p = os.path.join(wt, n)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, 'wb').write(content)
    open(os.path.join(wt, '.git/info/exclude'), 'wb').write(names.get(INFO, b''))
    excl = os.path.join(root, 'excludes')
    if EXCL in names:
        open(excl, 'wb').write(names[EXCL])
    elif os.path.exists(excl):
        os.unlink(excl)
    with open(os.path.join(wt, '.git/config'), 'a') as cfg:
        cfg.write(f'[core]\n\tignorecase = {"true" if c.ignorecase else "false"}\n')
        if EXCL in names:
            cfg.write(f'\texcludesFile = {excl}\n')
    # track a few files
    tracked = [f for f in c.tree if r.random() < .15]
    if tracked:
        subprocess.run([git, 'add', '-f', '--', *[t.decode('latin-1') for t in tracked]], cwd=wt, env=env,
                       capture_output=True)
        x = r.random()
        if x < .3:  # index v4 (prefix-compressed names)
            subprocess.run([git, 'update-index', '--index-version', '4'], cwd=wt, env=env, capture_output=True)
        elif x < .5:  # an intent-to-add entry forces index v3 (extended flags)
            rest = [f for f in c.tree if f not in tracked]
            if rest:
                subprocess.run([git, 'add', '-f', '-N', '--', rest[0].decode('latin-1')], cwd=wt, env=env,
                               capture_output=True)
    paths = [p for p, _ in c.universe()]
    stdin_z = b''.join(p + b'\0' for p in paths)
    stdin_nl = b''.join(p + b'\n' for p in paths if b'\n' not in p and not p.startswith(b'"'))
    checks = [
        (['check-ignore', '-v', '-n', '-z', '--stdin'], ['check', '-v', '-n', '-z', '--stdin'], stdin_z),
        (['check-ignore', '--stdin'], ['check', '--stdin'], stdin_nl),
        (['check-ignore', '-v', '-n', '--stdin'], ['check', '-v', '-n', '--stdin'], stdin_nl),
        (['ls-files', '-z', '-o', '--exclude-standard'], ['ls', '-z'], b''),
        (['ls-files', '-z', '-o', '-i', '--exclude-standard'], ['ls', '-i', '-z'], b''),
    ]
    diffs = []
    for gargs, bargs, inp in checks:
        a = subprocess.run([git, *gargs], cwd=wt, input=inp, capture_output=True, env=env)
        b = subprocess.run([binary, *DIALECT, *bargs], cwd=wt, input=inp, capture_output=True, env=env)
        if (a.stdout, a.returncode) != (b.stdout, b.returncode):
            diffs.append((' '.join(bargs), a.returncode, b.returncode, a.stdout[:300], b.stdout[:300], b.stderr[:200]))
    return diffs


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--bin', required=True)
    ap.add_argument('--git', default='git')
    ap.add_argument('--n', type=int, default=300)
    ap.add_argument('--seed', type=int, default=0)
    a = ap.parse_args()
    binary = os.path.abspath(a.bin)
    root = tempfile.mkdtemp(prefix='ignorespec-cli-')
    home = os.path.join(root, 'home')
    os.makedirs(home)
    env = dict(os.environ, HOME=home, XDG_CONFIG_HOME=os.path.join(home, '.config'), GIT_CONFIG_NOSYSTEM='1',
               LC_ALL='C')
    for k in ('GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_CONFIG_GLOBAL'):
        env.pop(k, None)
    ver = subprocess.run([a.git, 'version'], capture_output=True, text=True).stdout.strip()
    import re
    m = re.search(r'(\d+)\.(\d+)', ver)
    global DIALECT
    DIALECT = ['--before-2.52'] if (int(m.group(1)), int(m.group(2))) < (2, 52) else []
    bad, total = 0, 0
    for profile in ['flat', 'hier', 'icase', 'bytes', 'prefix']:
        for s in range(a.seed, a.seed + a.n):
            c = Gen(s, profile).case(f'{profile}-{s}')
            r = random.Random(f'cli:{profile}:{s}')
            total += 1
            d = run_case(c, root, a.git, binary, env, r)
            if d:
                bad += 1
                if bad <= 8:
                    print(f'DIFF {c.id}:')
                    for x in d:
                        print('   ', x)
    shutil.rmtree(root, ignore_errors=True)
    print(f'cli vs {ver}: {total} repositories x 5 commands, {bad} with differences')
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
