"""Ground truth for ignorespec's glob layer: ask a real bash.

    python3 -I bashoracle.py gen  --seed 1 --n 2000 --out random.txt [--profile portable] [--bash B] [--jobs 4]
    python3 -I bashoracle.py fill FILE...          (write the expect sections)
    python3 -I bashoracle.py recheck FILE... [--bash B]   (exit 1 on a difference)
    python3 -I bashoracle.py cli --bin target/release/ignorespec --seed 7 --n 500 [--bash B]
        (random cases laid out on disk: `ignorespec glob -z` against bash
         itself in the same directory; exit 1 on a difference)

The case format (crates/ignorespec/src/case.rs, `GlobCase`):

    ### id
    config dotglob             (optional: shopt -s dotglob; also nocaseglob,
                                noglobstar)
    --- glob
    a/**/*.[ch]                (one word of shell source, ⟨hh⟩-escaped)
    --- tree
    a/b/x.c                    (files; a trailing / is an empty directory)
    e/
    --- expect
    a/b/x.c                    (bash's words, in order; ⟨⟩ is an empty word)

bash runs a script file holding

    shopt -s globstar nullglob [dotglob] [nocaseglob]
    for f in WORD; do printf '%s\\0' "$f"; done

in a scratch directory laid out from the tree, with LC_ALL=C and an empty
environment otherwise, so the word gets brace expansion, then pathname
expansion of each resulting word. Words are restricted to bytes the shell
treats as ordinary word characters or as pattern / brace syntax (no quotes,
`$`, `~`, `#`, `(`, whitespace or a trailing backslash), so the word means the
same thing to bash's parser and to `ignorespec::glob::expand`.
"""
import argparse
import multiprocessing as mp
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile

OPEN, CLOSE = '⟨', '⟩'
CONFIGS = ('dotglob', 'nocaseglob', 'noglobstar')
SAFE = set(b'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-_*?[]!^\\/{},:=+@%')


def escape(b: bytes) -> str:
    stripped = b.rstrip(b' ')
    out = []
    for i, c in enumerate(b):
        header = i == 0 and (b.startswith(b'--- ') or b.startswith(b'### '))
        if (0x21 <= c <= 0x7e and not header) or (c == 0x20 and i < len(stripped)):
            out.append(chr(c))
        else:
            out.append(f'{OPEN}{c:02x}{CLOSE}')
    return ''.join(out)


_ESC = re.compile(OPEN + '([0-9a-f]{2})' + CLOSE)


def unescape(s: str) -> bytes:
    out, pos = bytearray(), 0
    for m in _ESC.finditer(s):
        out += s[pos:m.start()].encode()
        out.append(int(m.group(1), 16))
        pos = m.end()
    out += s[pos:].encode()
    return bytes(out)


class GlobCase:
    def __init__(self, id='', word=b'', tree=None, config=(), expect=None):
        self.id = id
        self.word = word
        self.tree = tree or []      # [bytes], b'd/' = empty directory
        self.config = list(config)  # subset of CONFIGS
        self.expect = expect        # [bytes] or None

    def text(self):
        out = [f'### {self.id}']
        out += [f'config {c}' for c in self.config]
        out += ['--- glob', escape(self.word), '--- tree']
        out += [escape(t) for t in self.tree]
        if self.expect is not None:
            out.append('--- expect')
            out += [escape(e) if e else OPEN + CLOSE for e in self.expect]  # ⟨⟩: the empty word
        return '\n'.join(out) + '\n'


def parse_many(text):
    cases, cur, section = [], None, None
    for line in text.split('\n'):
        if line.startswith('### '):
            cur = GlobCase(line[4:].rstrip())
            cases.append(cur)
            section = None
        elif cur is None:
            continue
        elif line.startswith('--- '):
            section = line[4:].rstrip()
            if section == 'expect':
                cur.expect = []
        elif section is None and line.startswith('config '):
            cur.config.append(line[7:].strip())
        elif section == 'glob' and line:
            cur.word = unescape(line)
        elif section == 'tree' and line:
            cur.tree.append(unescape(line))
        elif section == 'expect' and line:
            cur.expect.append(b'' if line == OPEN + CLOSE else unescape(line))
    return cases


def word_ok(w: bytes) -> bool:
    """Bytes in SAFE; anything but a newline or NUL after a backslash."""
    if not w or w.startswith(b'/'):
        return False
    i = 0
    while i < len(w):
        if w[i] == 0x5c:
            if i + 1 >= len(w) or w[i + 1] in b'\n\0':
                return False
            i += 2
            continue
        if w[i] not in SAFE:
            return False
        i += 1
    return True


def lay_out(case, root):
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    for t in case.tree:
        p = os.path.join(root, t)
        if t.endswith(b'/'):
            os.makedirs(p, exist_ok=True)
        else:
            os.makedirs(os.path.dirname(p), exist_ok=True)
            open(p, 'wb').close()


def run(case, root, bash='bash', random_case=True):
    """bash's words for the case (laid out in `root`). A random case whose
    expansion reached outside the scratch tree is rejected."""
    assert word_ok(case.word), case.word
    lay_out(case, root)
    opts = ['globstar', 'nullglob'] + [c for c in case.config if c != 'noglobstar']
    script = b'shopt -s ' + ' '.join(opts).encode() + b'\n'
    if 'noglobstar' in case.config:
        script += b'shopt -u globstar\n'
    script += b'for f in ' + case.word + b'; do printf \'%s\\0\' "$f"; done\n'
    sf = root + b'.sh'
    with open(sf, 'wb') as f:
        f.write(script)
    r = subprocess.run([bash, sf], cwd=root, capture_output=True, timeout=20,
                       env={'PATH': '/usr/bin:/bin', 'LC_ALL': 'C'})
    if r.returncode != 0 or r.stderr:
        raise RuntimeError(f'{case.id}: bash failed: {r.stderr!r}')
    out = r.stdout.split(b'\0')
    assert out[-1] == b''
    out = out[:-1]
    if not random_case:
        return out
    if any(w.startswith(b'/') for w in out):  # `{x,}/*`: an absolute pattern
        raise RuntimeError(f'{case.id}: a word expanded to an absolute path')
    if any(escapes(w) for w in out):  # `../*`: outside the tree
        raise RuntimeError(f'{case.id}: a word expanded to a path outside the tree')
    return out


def escapes(w: bytes) -> bool:
    depth = 0
    for c in w.split(b'/'):
        if c == b'..':
            depth -= 1
            if depth < 0:
                return True
        elif c not in (b'', b'.'):
            depth += 1
    return False


# ---- the random generator ----

NAMES = [b'a', b'b', b'ab', b'ba', b'A', b'B', b'aB', b'Ab', b'.a', b'.b', b'.A', b'x.c', b'a.c', b'X.C', b'.h',
         b'-', b'a-b', b'_', b'0', b'9', b'12', b'a.', b'...', b'..a', b'[a]', b'a*', b'?', b'!a', b'^b', b']',
         b'a]', b'\\a', b'a b', b'\xc3\xa9', b'\xff', b'{a,b}', b'c', b'cc', b'a.b.c', b'x', b'%', b':', b'=a',
         b'+a', b'@']
LIT = [b'a', b'b', b'ab', b'A', b'B', b'c', b'x', b'.', b'-', b'_', b'0', b'9', b'1', b'2', b'.c', b'.h']
BRACKET = [b'[ab]', b'[!a]', b'[^a]', b'[a-c]', b'[A-C]', b'[]a]', b'[!]a]', b'[a-]', b'[-a]', b'[[:alpha:]]',
           b'[[:upper:]]', b'[[:lower:]]', b'[[:punct:]]', b'[[:digit:]x]', b'[![:alpha:]]', b'[[:alnum:]_]',
           b'[[:space:]]', b'[[:word:]]', b'[[:ascii:]]', b'[[:xdigit:]]', b'[[:print:]]', b'[[:graph:]]',
           b'[[:cntrl:]]', b'[[:blank:]]', b'[[:bogus:]]', b'[[:alpha:]', b'[[=a=]]', b'[[=a=]b]', b'[[.a.]]',
           b'[[.hyphen.]]', b'[[.-.]]', b'[[.period.]]', b'[[.space.]x]', b'[[.bogus.]]', b'[\\]]', b'[a\\-c]',
           b'[\\!a]', b'[.]', b'[*]', b'[?]', b'[z-a]', b'[a-a]', b'[!.]', b'[%-]', b'[[]', b'[!]]', b'[]]',
           b'[\\a]', b'[a-\\c]', b'[[:]', b'[[=]', b'[[.]', b'[^]', b'[!]', b'[x-]', b'[A-z]', b'[!a-z]', b'[]-a]',
           b'[[:upper:][:digit:]]', b'[=a]', b'[.a]', b'[:a]']
ESC = [b'\\*', b'\\?', b'\\[', b'\\]', b'\\a', b'\\.', b'\\-', b'\\\\', b'\\!', b'\\{', b'\\}', b'\\,',
       b'\\/', b'\\^', b'\\:', b'\\=']
BRACE = [b'{a,b}', b'{a,b,}', b'{,a}', b'{a}', b'{}', b'{a,{b,c}}', b'{a..c}', b'{1..3}', b'{3..1}', b'{0..10..4}',
         b'{a..e..2}', b'{01..3}', b'{-1..1}', b'{a,b', b'a,b}', b'{a,b}{c,}', b'{.,_}', b'{*,?}', b'{[ab],x}',
         b'{a..C}', b'{Z..b}', b'{1..2..0}', b'{x..}', b'{..a}', b'{a..b..-1}', b'{1..10..-3}', b'{a,\\,b}',
         b'{\\{,x}', b'{a\\,b}', b'{a,b\\}', b'{1..3}{a,}', b'{,}', b'{,,}', b'{a/b,c}']


# The `portable` profile: what other glob libraries can be asked fairly.
# ASCII names without backslashes, no backslash escapes, no `.` or empty
# segments, braces without escapes, default shell options.
P_NAMES = [n for n in NAMES if b'\\' not in n and all(c < 0x80 for c in n)]
P_LIT = [x for x in LIT if x != b'.']
P_BRACKET = [x for x in BRACKET if b'\\' not in x]
P_BRACE = [x for x in BRACE if b'\\' not in x and x not in (b'{a..C}', b'{Z..b}')]


def gen_segment(R, portable=False):
    names, lit, bracket, brace = (P_NAMES, P_LIT, P_BRACKET, P_BRACE) if portable else (NAMES, LIT, BRACKET, BRACE)
    k = R.random()
    if k < 0.12:
        return b'**'
    if k < 0.22:
        return b'*'
    if k < 0.32:
        return R.choice(names[:20])
    parts = []
    for _ in range(R.choice([1, 1, 2, 2, 3])):
        j = R.random()
        if j < 0.3:
            parts.append(R.choice(lit))
        elif j < 0.5:
            parts.append(R.choice([b'*', b'?', b'**', b'***']))
        elif j < 0.72:
            parts.append(R.choice(bracket))
        elif j < 0.84:
            parts.append(R.choice(lit) if portable else R.choice(ESC))
        else:
            parts.append(R.choice(brace))
    return b''.join(parts)


def gen_tree(R, portable=False):
    names = P_NAMES if portable else NAMES
    files = set()
    for _ in range(R.randint(3, 12)):
        files.add(b'/'.join(R.choice(names) for _ in range(R.choice([1, 1, 2, 2, 3, 4]))))
    files = sorted(f for f in files if not any(g.startswith(f + b'/') for g in files))
    if R.random() < 0.3:
        files.append(R.choice(names) + b'/' + R.choice(names) + b'/')
        files = sorted(set(f for f in files if not any(g.startswith(f.rstrip(b'/') + b'/') and g != f for g in files
                                                    if not f.endswith(b'/'))))
    # a file and a directory of the same name cannot both exist
    out, seen_dirs = [], set()
    for f in files:
        comps = f.rstrip(b'/').split(b'/')
        for i in range(1, len(comps)):
            seen_dirs.add(b'/'.join(comps[:i]))
    for f in files:
        if f.endswith(b'/') or f not in seen_dirs:
            out.append(f)
    return out


CLASS_OF = [(bytes.isalpha, b'[[:alpha:]]'), (bytes.isdigit, b'[[:digit:]]'), (bytes.isupper, b'[[:upper:]]'),
            (bytes.islower, b'[[:lower:]]'), (lambda c: not c.isalnum(), b'[[:punct:]]')]
SPECIAL = set(b'[]*?{},!^\\')


def guided_char(R, c: int, portable: bool) -> bytes:
    """A pattern fragment that matches the byte c (usually)."""
    ch = bytes([c])
    k = R.random()
    if k < 0.55:
        if c in SPECIAL:
            return R.choice([b'?', b'[' + ch + b']'] if c not in b'!^]\\' else [b'?'])
        return ch
    if k < 0.72:
        return b'?'
    if k < 0.84:
        if c in SPECIAL:
            return b'?'
        other = R.choice(b'abcxAB0-_.')
        return R.choice([b'[' + ch + bytes([other]) + b']', b'[' + bytes([other]) + ch + b']'])
    if k < 0.9:
        for test, cls in R.sample(CLASS_OF, len(CLASS_OF)):
            if test(ch):
                return cls
        return b'?'
    other = R.choice([x for x in b'abxAB09-_.' if x != c])
    return R.choice([b'[!', b'[^']) + bytes([other]) + b']'


def guided_word(R, tree, portable: bool) -> bytes:
    """A pattern built from one path of the tree, so it often matches."""
    target = R.choice(tree).rstrip(b'/')
    comps = target.split(b'/')
    if len(comps) > 1 and R.random() < 0.3:
        comps = comps[:R.randrange(1, len(comps))]
    out = []
    i = 0
    while i < len(comps):
        c = comps[i]
        k = R.random()
        if k < 0.1:
            out.append(b'**')
            i += R.randrange(0, len(comps) - i + 1)  # ** stands for 0..n components
            continue
        if k < 0.18:
            out.append(b'*')
        elif k < 0.26 and not (portable and c[:1] in (b'!', b'#')) and not any(x in SPECIAL for x in c):
            out.append(c)
        else:
            frag = b''.join(guided_char(R, x, portable) for x in c)
            if R.random() < 0.15:
                cut = R.randrange(len(frag) + 1)
                frag = frag[:cut] + b'*'
            if R.random() < 0.1:
                frag = b'{' + frag + b',' + R.choice([b'zz', b'*.c', b'x']) + b'}'
            out.append(frag)
        i += 1
    word = b'/'.join(out) or b'*'
    if R.random() < 0.15:
        word += b'/'
    return word


def gen_case(R, i, profile='full'):
    portable = profile == 'portable'
    tree = gen_tree(R, True) if portable else None
    if portable and R.random() < 0.6:
        while True:
            word = guided_word(R, tree, True)
            if word_ok(word) and not word.startswith((b'!', b'#')):
                return GlobCase(f'p{i}', word, tree, [])
    while True:
        segs = [gen_segment(R, portable) for _ in range(R.choice([1, 1, 2, 2, 2, 3, 4]))]
        word = b'/'.join(segs)
        if R.random() < 0.12:
            word += b'/'
        if R.random() < 0.08 and not portable:
            k = R.randrange(len(word) + 1)
            word = word[:k] + b'//' + word[k:]
        if word_ok(word):
            break
    if portable:
        return GlobCase(f'p{i}', word, tree, [])
    cfg = []
    r = R.random()
    if r < 0.12:
        cfg = ['dotglob']
    elif r < 0.24:
        cfg = ['nocaseglob']
    elif r < 0.32:
        cfg = ['noglobstar']
    elif r < 0.36:
        cfg = ['dotglob', 'nocaseglob']
    return GlobCase(f'r{i}', word, gen_tree(R), cfg)


def _work(args):
    texts, bash, seed = args
    root = tempfile.mkdtemp(prefix='globoracle').encode() + b'/w'
    out = []
    for t in texts:
        c = parse_many(t)[0]
        try:
            c.expect = run(c, root, bash)
        except (RuntimeError, subprocess.TimeoutExpired) as e:  # e.g. a brace sequence too large: skip
            print(e, file=sys.stderr)
            continue
        out.append(c.text())
    shutil.rmtree(os.path.dirname(root), ignore_errors=True)
    return out


def run_cli(case, root, binary):
    """`ignorespec glob -z` in the directory `run` laid out last."""
    flags = {'dotglob': '--dotglob', 'nocaseglob': '--nocaseglob', 'noglobstar': '--no-globstar'}
    r = subprocess.run([binary, '-C', root, 'glob', '-z'] + [flags[c] for c in case.config] + ['--', case.word],
                       capture_output=True, timeout=20)
    if r.returncode != 0:
        raise RuntimeError(f'{case.id}: ignorespec failed: {r.stderr!r}')
    out = r.stdout.split(b'\0')
    assert out[-1] == b''
    return out[:-1]


def _cli_work(args):
    texts, bash, binary = args
    root = tempfile.mkdtemp(prefix='globcli').encode() + b'/w'
    n, bad = 0, []
    for t in texts:
        c = parse_many(t)[0]
        try:
            want = run(c, root, bash)
        except (RuntimeError, subprocess.TimeoutExpired):
            continue
        got = run_cli(c, root, binary)
        n += 1
        if got != want:
            bad.append(f'{c.id}: {escape(c.word)} {c.config}: bash {want!r}, ignorespec glob {got!r}')
    shutil.rmtree(os.path.dirname(root), ignore_errors=True)
    return n, bad


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('cmd', choices=['gen', 'fill', 'recheck', 'cli'])
    ap.add_argument('--bin')
    ap.add_argument('--profile', choices=['full', 'portable'], default='full')
    ap.add_argument('files', nargs='*')
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--n', type=int, default=1000)
    ap.add_argument('--out')
    ap.add_argument('--bash', default='bash')
    ap.add_argument('--jobs', type=int, default=os.cpu_count() or 1)
    a = ap.parse_args()
    if a.cmd == 'gen':
        R = random.Random(a.seed)
        texts = [gen_case(R, f'{a.seed}-{i}', a.profile).text() for i in range(a.n)]
        chunks = [(texts[k::a.jobs], a.bash, a.seed) for k in range(a.jobs)]
        with mp.Pool(a.jobs) as pool:
            res = pool.map(_work, chunks)
        merged = []
        for k in range(a.jobs):
            merged += res[k]
        merged.sort(key=lambda t: int(t.split('\n', 1)[0].rsplit('-', 1)[1]))
        header = (f'# bash glob conformance: {len(merged)} random cases ({a.profile} profile), seed {a.seed}, oracle '
                  f'{bash_version(a.bash)}\n# generated by research/ignorespec/glob/bashoracle.py; do not edit\n\n')
        data = header + '\n'.join(merged)
        if a.out:
            open(a.out, 'w').write(data)
        else:
            sys.stdout.write(data)
        print(f'{len(merged)} cases', file=sys.stderr)
        return 0
    if a.cmd == 'cli':
        R = random.Random(a.seed)
        texts = [gen_case(R, f'{a.seed}-{i}').text() for i in range(a.n)]
        binary = os.path.abspath(a.bin)
        with mp.Pool(a.jobs) as pool:
            res = pool.map(_cli_work, [(texts[k::a.jobs], a.bash, binary) for k in range(a.jobs)])
        n = sum(r[0] for r in res)
        bad = [b for r in res for b in r[1]]
        for b in bad[:30]:
            print(b)
        print(f'cli: {n} random cases on disk ({bash_version(a.bash)}), {len(bad)} differences')
        return 1 if bad else 0
    bad = 0
    root = tempfile.mkdtemp(prefix='globoracle').encode() + b'/w'
    for fn in a.files:
        text = open(fn).read()
        head = text[:text.find('### ')] if '### ' in text else text
        cases = parse_many(text)
        for c in cases:
            got = run(c, root, a.bash, random_case=False)
            if a.cmd == 'recheck':
                if got != c.expect:
                    bad += 1
                    print(f'{fn}: {c.id}: recorded {c.expect!r}, {a.bash} says {got!r}')
            else:
                c.expect = got
        if a.cmd == 'fill':
            open(fn, 'w').write(head + '\n'.join(c.text() for c in cases))
        print(f'{fn}: {len(cases)} cases' + (f', {bad} differences' if a.cmd == 'recheck' else ''), file=sys.stderr)
    shutil.rmtree(os.path.dirname(root), ignore_errors=True)
    return 1 if bad else 0


def bash_version(bash):
    r = subprocess.run([bash, '-c', 'echo $BASH_VERSION'], capture_output=True, env={'PATH': '/usr/bin:/bin'})
    return 'bash ' + r.stdout.decode().strip()


if __name__ == '__main__':
    sys.exit(main())
