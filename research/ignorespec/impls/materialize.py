"""Lay out conformance cases as real repositories for the implementation
harnesses, and write a manifest the harnesses read.

    python3 materialize.py OUTDIR CASEFILE...

OUTDIR/<id>/ is a git working tree (`git init`, .git/info/exclude, a
.git/config with core.ignorecase and core.excludesFile = OUTDIR/<id>.excludes),
OUTDIR/<id>.home/ the case's HOME (a .gitconfig with the same
core.excludesFile), OUTDIR/manifest.jsonl one line per case:
  {"id", "dir", "files": [every file, incl. .gitignore files], "dirs": [...],
   "ignorecase", "gitignore": root .gitignore text or null, "single": true if
   the root .gitignore is the only ignore file, "git": [files git ignores]}
Only ASCII cases are kept (the harnesses exchange JSON strings).
"""
import json
import os
import shutil
import subprocess
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
from gitoracle import EXCL, INFO, parse_many  # noqa: E402


def main():
    out = os.path.abspath(sys.argv[1])
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(os.path.join(out, 'home'))
    tmpl = os.path.join(out, '.template')
    subprocess.run(['git', 'init', '-q', tmpl], check=True)
    shutil.rmtree(os.path.join(tmpl, '.git', 'hooks'), ignore_errors=True)
    n = 0
    with open(os.path.join(out, 'manifest.jsonl'), 'w') as man:
        for f in sys.argv[2:]:
            for c in parse_many(open(f, encoding='utf-8').read()):
                allb = [p for p, _ in c.universe()] + [x for _, x in c.files]
                if any(any(b >= 0x80 or b < 0x20 and b not in (9, 10, 13) for b in x) for x in allb):
                    continue
                if any(b'\n' in p or b'\r' in p or b'\t' in p for p, _ in c.universe()):
                    continue
                wt = os.path.join(out, c.id)
                shutil.copytree(tmpl, wt, symlinks=True)
                names = dict(c.files)
                for t in c.tree:
                    p = os.path.join(wt.encode(), t)
                    os.makedirs(os.path.dirname(p), exist_ok=True)
                    open(p, 'wb').close()
                for name, content in c.files:
                    if name in (INFO, EXCL):
                        continue
                    p = os.path.join(wt, name)
                    os.makedirs(os.path.dirname(p), exist_ok=True)
                    open(p, 'wb').write(content)
                open(os.path.join(wt, '.git/info/exclude'), 'wb').write(names.get(INFO, b''))
                excl = wt + '.excludes'
                home = wt + '.home'
                os.makedirs(home)
                with open(os.path.join(wt, '.git/config'), 'a') as cfg, open(os.path.join(home, '.gitconfig'), 'w') as gcfg:
                    cfg.write(f'[core]\n\tignorecase = {"true" if c.ignorecase else "false"}\n')
                    if EXCL in names:
                        # in the repository config and in the global one: some
                        # implementations read only one of them
                        open(excl, 'wb').write(names[EXCL])
                        cfg.write(f'\texcludesFile = {excl}\n')
                        gcfg.write(f'[core]\n\texcludesFile = {excl}\n')
                files = [p.decode() for p, d in c.universe() if not d]
                dirs = [p.decode() for p, d in c.universe() if d]
                git = sorted(e[1].decode() for e in c.expect if e[0] == 'I' and not e[2])
                single = list(names) == ['.gitignore']
                man.write(json.dumps({'id': c.id, 'dir': wt, 'home': home, 'files': files, 'dirs': dirs, 'ignorecase': c.ignorecase,
                                      'gitignore': names.get('.gitignore', b'').decode() if '.gitignore' in names else None,
                                      'single': single, 'git': git}) + '\n')
                n += 1
    shutil.rmtree(tmpl)
    print(f'{n} repositories in {out}', file=sys.stderr)


if __name__ == '__main__':
    main()
