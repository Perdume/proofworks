"""Random conformance cases with git's answers.

    python3 gen.py --profile flat --seed 1 --n 1000 --out flat.txt [--jobs 4]

Profiles
  flat   one top-level .gitignore, 1-4 lines (the shape of the Phase 0 probe)
  hier   .gitignore files at several depths, .git/info/exclude,
         core.excludesFile, negations that try to re-include
  icase  like hier, with core.ignoreCase=true and mixed-case names
  bytes  odd bytes: CRLF, BOM, tabs, trailing spaces and backslashes,
         NUL-free control bytes, UTF-8, [:class:] edge cases
  single one pattern line, small tree: every mismatch is near-minimal
  hsmall small hierarchies (1-2 lines per file) for implementations that
         read nested .gitignore, info/exclude and core.excludesFile
  prefix path patterns whose wildcards follow a literal start (`a**/b`,
         `src/x*`, `/ab?`): where git 2.52 changed behavior

The generator is grammar-aware: patterns are built from fragments that
exercise one wildmatch or dir.c feature each, and most fragments are names
that exist in the tree, so patterns actually match.
"""
import argparse
import multiprocessing as mp
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gitoracle import Case, Oracle, EXCL, INFO  # noqa: E402

NAMES = [b'a', b'b', b'ab', b'ba', b'.c', b'x.c', b'#a', b'!a', b'a ', b' a', b'*', b'[ab]', b'-', b'a.o',
         b'k.o', b'build', b'src', b']', b'a\\b', b'\\', b'~', b'x.C', b'A', b'B', b'aB', b'AB', b'.x', b'x?',
         b'a-b', b'c', b'^', b'!', b'#']
ODD_NAMES = [b'\xc3\xa9', b'\xc3\x89', b'a\tb', b'\x0b', b'\x0c', b'\r', b'a\x7f', b'\xff', b'%', b'a:', b'{a}', b'"', b"'",
             b'a\xc3\xa9', b'.', b'..a']
SEG = [b'a', b'b', b'ab', b'*', b'?', b'**', b'a*', b'*b', b'[ab]', b'[!a]', b'[^a]', b'[a-c]', b'[]a]', b'[!]]',
       b'[[:alpha:]]', b'[[:space:]]', b'[[:upper:]]', b'[[:punct:]]', b'[[:bogus:]]', b'[a', b'\\*', b'\\?', b'\\[',
       b'\\a', b'\\\\', b'.c', b'*.c', b'#a', b'!a', b'a ', b'a\\ ', b'[a-]', b'A', b'*A*', b'a**', b'**b', b'a**b',
       b'*.o', b'x.?', b'build', b'src', b'k.o', b'[A-Z]', b'[A]', b'\\A', b'*.C', b'[[:lower:]]', b'[--a]',
       b'[\\]]', b'[a\\-c]', b'[[:alpha:]', b'[[:]', b'***', b'?*', b'*?', b'[*]', b'c']
ODD_SEG = [b'[[:space:]]', b'[[:cntrl:]]', b'[[:print:]]', b'[[:graph:]]', b'[[:blank:]]', b'[[:xdigit:]]', b'\xc3\xa9',
           b'?\xa9', b'[\xc3\xa9]', b'*\t*', b'\\\t', b'a\t', b'[\x01-\x1f]', b'[[=a=]]', b'[[.a.]]', b'\\%']


class Gen:
    def __init__(self, seed, profile):
        self.r = random.Random(f'{profile}:{seed}')
        self.profile = profile

    def name(self):
        r = self.r
        pool = NAMES + (ODD_NAMES if self.profile == 'bytes' else [])
        n = r.choice(pool)
        if self.profile == 'icase' and r.random() < .5:
            n = bytes(c ^ 0x20 if 0x61 <= c <= 0x7a and r.random() < .5 else c for c in n)
        return n

    def tree(self):
        r = self.r
        fs = set()
        for _ in range(r.randint(4, 8) if self.profile in ('single', 'hsmall') else r.randint(4, 12)):
            fs.add(b'/'.join(self.name() for _ in range(r.choice([1, 1, 2, 2, 3, 4]))))
        fs = [f for f in fs if not any(g.startswith(f + b'/') for g in fs)]
        fs = [f for f in fs if b'.gitignore' not in f.split(b'/') and b'.git' not in f.split(b'/')
              and b'.' not in f.split(b'/') and b'..' not in f.split(b'/')]
        return sorted(fs)

    def seg(self, names):
        r = self.r
        x = r.random()
        if x < .35 and names:
            return r.choice(names)
        pool = SEG + (ODD_SEG if self.profile == 'bytes' else [])
        s = r.choice(pool)
        if self.profile == 'icase' and r.random() < .4:
            s = s.upper() if r.random() < .5 else s.lower()
        return s

    def prefix_pattern(self, names):
        r = self.r
        lit = r.choice(names + [b'a', b'ab', b'x/a', b'a/b']) if names else b'a'
        glue = r.choice([b'**', b'**/', b'*', b'?', b'[ab]', b'***', b'**?', b'*/**', b'**/*'])
        tail = r.choice([b'', b'b', b'/b', b'/', b'*', b'/**', b'a', b'/' + r.choice(names or [b'a'])])
        p = lit + glue + tail
        if r.random() < .3:
            p = b'/' + p
        if r.random() < .2:
            p = r.choice(names or [b'a']) + b'/' + p
        if r.random() < .2:
            p += b'/'
        if r.random() < .25:
            p = b'!' + p
        return p

    def pattern(self, names):
        r = self.r
        if self.profile == 'prefix' and r.random() < .7:
            return self.prefix_pattern(names)
        p = b'/'.join(self.seg(names) for _ in range(r.choice([1, 1, 1, 2, 2, 3])))
        if r.random() < .2:
            p = b'/' + p
        if r.random() < .05:
            p = b'**/' + p
        if r.random() < .25:
            p += b'/'
        if r.random() < .05:
            p += b'/**'
        if r.random() < .3:
            p = b'!' + p
        x = r.random()
        if x < .04:
            p = b'\\' + p
        elif x < .07:
            p = b'#' + p
        elif x < .09:
            p = b' ' + p
        if r.random() < .06:
            p += r.choice([b' ', b'  ', b'\\ ', b'\\', b'\t', b' \\ ', b'\\  '])
        return p

    def file(self, names, lo=1, hi=4):
        r = self.r
        lines = [self.pattern(names) for _ in range(r.randint(lo, hi))]
        if r.random() < .1:
            lines.insert(r.randrange(len(lines) + 1), r.choice([b'', b'# c', b'   ', b'\\', b'!', b'/', b'!/']))
        eol = b'\n'
        if self.profile == 'bytes' and r.random() < .3:
            eol = b'\r\n'
        data = eol.join(lines) + (eol if r.random() < .9 else b'')
        if self.profile == 'bytes' and r.random() < .15:
            data = b'\xef\xbb\xbf' + data
        return data

    def case(self, id):
        r = self.r
        tree = self.tree()
        segs = sorted({s for f in tree for s in f.split(b'/')})
        files = []
        if self.profile in ('flat', 'prefix'):
            files.append(('.gitignore', self.file(segs)))
        elif self.profile == 'single':
            files.append(('.gitignore', self.pattern(segs) + b'\n'))
        elif self.profile == 'hsmall':
            dirs = sorted({b'/'.join(f.split(b'/')[:i]) for f in tree for i in range(1, f.count(b'/') + 1)})
            if r.random() < .8:
                files.append(('.gitignore', self.file(segs, 1, 2)))
            for d in dirs:
                if r.random() < .3:
                    files.append((d.decode('latin-1') + '/.gitignore', self.file(segs, 1, 1)))
            if r.random() < .2:
                files.append((INFO, self.file(segs, 1, 1)))
            if r.random() < .2:
                files.append((EXCL, self.file(segs, 1, 1)))
            if not files:
                files.append(('.gitignore', self.file(segs, 1, 1)))
        else:
            dirs = sorted({b'/'.join(f.split(b'/')[:i]) for f in tree for i in range(1, f.count(b'/') + 1)})
            if r.random() < .85:
                files.append(('.gitignore', self.file(segs, 1, 5)))
            for d in dirs:
                if r.random() < .3:
                    files.append((d.decode('latin-1') + '/.gitignore', self.file(segs, 1, 3)))
            if r.random() < .3:
                files.append((INFO, self.file(segs, 1, 3)))
            if r.random() < .3:
                files.append((EXCL, self.file(segs, 1, 3)))
            if not files:
                files.append(('.gitignore', self.file(segs)))
        # names of nested .gitignore sections must be valid UTF-8 for the
        # text format's section headers; drop those that are not.
        files = [(n, c) for n, c in files if _ascii_name(n)]
        if not files:
            files.append(('.gitignore', self.file(segs)))
        return Case(id, files=files, tree=tree, ignorecase=self.profile == 'icase')


def _ascii_name(n):
    try:
        b = n.encode('latin-1')
    except UnicodeEncodeError:
        return False
    return all(0x20 <= c <= 0x7e for c in b)


_oracle = None


GIT = 'git'


def _work(args):
    global _oracle
    profile, seed, git = args
    if _oracle is None:
        _oracle = Oracle(git=git)
    c = Gen(seed, profile).case(f'{profile}-{seed}')
    return _oracle.truth(c).render()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--profile', default='flat', choices=['flat', 'hier', 'icase', 'bytes', 'prefix', 'single', 'hsmall'])
    ap.add_argument('--seed', type=int, default=0)
    ap.add_argument('--n', type=int, default=100)
    ap.add_argument('--jobs', type=int, default=os.cpu_count())
    ap.add_argument('--out', default='-')
    ap.add_argument('--git', default='git')
    a = ap.parse_args()
    global GIT
    GIT = a.git
    seeds = [(a.profile, s, a.git) for s in range(a.seed, a.seed + a.n)]
    with mp.Pool(a.jobs) as pool:
        texts = pool.map(_work, seeds, chunksize=16)
    out = sys.stdout if a.out == '-' else open(a.out, 'w')
    import subprocess
    ver = subprocess.run([a.git, 'version'], capture_output=True, text=True).stdout.strip()
    out.write(f'# ignorespec cases: profile={a.profile} seeds={a.seed}..{a.seed + a.n - 1}; '
              f'expect = {ver} check-ignore -v\n')
    for t in texts:
        out.write(t)
    if out is not sys.stdout:
        out.close()


if __name__ == '__main__':
    main()
