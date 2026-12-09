"""Ground truth for ignorespec: ask a real git.

The case format is described in crates/ignorespec/src/case.rs. This module
reads and writes it, and fills the `--- expect` section of a case from
`git check-ignore -v -n -z --stdin`, cross-checked against
`git ls-files -o -i --exclude-standard`.

git runs with an empty HOME and no system or global config, so only the
case's own files count. `core.excludesFile` is passed with `-c` when the case
has one; `config ignorecase` adds `-c core.ignoreCase=true`.
"""
import os
import re
import shutil
import subprocess
import tempfile

OPEN, CLOSE, ARROW = '⟨', '⟩', ' ⇐ '
INFO, EXCL = '.git/info/exclude', 'core.excludesFile'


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


class Case:
    def __init__(self, id='', files=None, tree=None, ignorecase=False, expect=None, before_252=False):
        self.id = id
        self.before_252 = before_252  # expect came from git < 2.52.0
        self.files = files or []      # [(name, bytes)]
        self.tree = tree or []        # [bytes]
        self.ignorecase = ignorecase
        self.expect = expect          # [(verdict, path, is_dir, source, line, pattern)] or None

    def worktree_files(self):
        fs = list(self.tree)
        fs += [n.encode() for n, _ in self.files if n not in (INFO, EXCL)]
        return fs

    def universe(self):
        u = set()
        for f in self.worktree_files():
            parts = f.split(b'/')
            for i in range(1, len(parts)):
                u.add((b'/'.join(parts[:i]), True))
            u.add((f, False))
        return sorted(u)

    def render(self, header=True):
        out = []
        if header:
            out.append(f'### {self.id}')
        if self.ignorecase:
            out.append('config ignorecase')
        if self.before_252:
            out.append('config before-2.52')
        for name, content in self.files:
            out.append(f'--- {name}')
            lines = content.split(b'\n')
            if lines and lines[-1] == b'':
                lines.pop()
            out += [escape(l) for l in lines]
        out.append('--- tree')
        out += [escape(f) for f in self.tree]
        if self.expect is not None:
            out.append('--- expect')
            for v, p, d, src, line, pat in self.expect:
                out.append(f'{v} {escape(p + (b"/" if d else b""))}{ARROW}{src}:{line}:{escape(pat)}')
        return '\n'.join(out) + '\n'


def parse_case(id, text):
    c = Case(id)
    section, body = None, []

    def finish():
        while body and body[-1] == '':
            body.pop()
        if section is None:
            return
        if section == 'tree':
            c.tree += [unescape(l) for l in body if l]
        elif section == 'expect':
            c.expect = []
            srcs = [n for n, _ in c.files]
            for l in body:
                if not l:
                    continue
                v, rest = l[0], l[2:]
                p, m = rest.split(ARROW, 1)
                p = unescape(p.rstrip())
                d = p.endswith(b'/')
                src = max((s for s in srcs if m.startswith(s + ':')), key=len)
                line, pat = m[len(src) + 1:].split(':', 1)
                c.expect.append((v, p[:-1] if d else p, d, src, int(line), unescape(pat)))
        else:
            c.files.append((section, b''.join(unescape(l) + b'\n' for l in body)))
        body.clear()

    for line in text.split('\n'):
        if line.startswith('--- '):
            finish()
            section = line[4:].rstrip()
        elif section is None and line.rstrip() == 'config ignorecase':
            c.ignorecase = True
        elif section is None and line.rstrip() == 'config before-2.52':
            c.before_252 = True
        else:
            body.append(line)
    finish()
    return c


def parse_many(text):
    cases, cur, buf = [], None, []
    for line in text.split('\n'):
        if line.startswith('### '):
            if cur is not None:
                cases.append(parse_case(cur, '\n'.join(buf)))
            cur, buf = line[4:].rstrip(), []
        else:
            buf.append(line)
    if cur is not None:
        cases.append(parse_case(cur, '\n'.join(buf)))
    return cases


class GitMismatch(Exception):
    pass


class Oracle:
    """One scratch repository, reused case after case."""

    def __init__(self, root=None, git='git'):
        self.root = root or tempfile.mkdtemp(prefix='ignorespec-oracle-')
        self.git = git
        self.wt = os.path.join(self.root, 'w')
        self.home = os.path.join(self.root, 'home')
        self.excl = os.path.join(self.root, 'excludes')
        os.makedirs(self.home, exist_ok=True)
        self.env = dict(os.environ, HOME=self.home, XDG_CONFIG_HOME=os.path.join(self.home, '.config'),
                        GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL=os.devnull,
                        LC_ALL='C')
        for k in ('GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE'):
            self.env.pop(k, None)
        shutil.rmtree(self.wt, ignore_errors=True)
        os.makedirs(self.wt)
        subprocess.run([git, 'init', '-q', self.wt], check=True, env=self.env)
        v = re.search(r'(\d+)\.(\d+)', self.version())
        self.before_252 = (int(v.group(1)), int(v.group(2))) < (2, 52)

    def version(self):
        return subprocess.run([self.git, 'version'], capture_output=True, text=True, env=self.env).stdout.strip()

    def _reset(self):
        for e in os.listdir(self.wt):
            if e != '.git':
                p = os.path.join(self.wt, e)
                if os.path.isdir(p) and not os.path.islink(p):
                    shutil.rmtree(p)
                else:
                    os.unlink(p)
        if os.path.exists(self.excl):
            os.unlink(self.excl)

    def _write(self, rel: bytes, content: bytes):
        p = os.path.join(self.wt.encode(), rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, 'wb') as f:
            f.write(content)

    def truth(self, case: Case):
        """Fill case.expect from git; raise GitMismatch if check-ignore and
        ls-files disagree about a file."""
        self._reset()
        names = dict(case.files)
        for f in case.tree:
            self._write(f, b'')
        for n, content in case.files:
            if n == EXCL:
                with open(self.excl, 'wb') as fh:
                    fh.write(content)
            elif n != INFO:
                self._write(n.encode(), content)
        with open(os.path.join(self.wt, '.git', 'info', 'exclude'), 'wb') as fh:
            fh.write(names.get(INFO, b''))
        cfg = ['-c', 'core.quotePath=false', '-c', f'core.ignoreCase={"true" if case.ignorecase else "false"}']
        if EXCL in names:
            cfg += ['-c', f'core.excludesFile={self.excl}']
        else:
            cfg += ['-c', f'core.excludesFile={os.path.join(self.root, "no-such-file")}']
        uni = case.universe()
        inp = b''.join(p + b'\0' for p, _ in uni)
        r = subprocess.run([self.git, *cfg, 'check-ignore', '-v', '-n', '-z', '--stdin'], cwd=self.wt,
                           input=inp, capture_output=True, env=self.env)
        if r.returncode not in (0, 1):
            raise RuntimeError(f'{case.id}: git check-ignore failed: {r.stderr.decode(errors="replace")}')
        fields = r.stdout.split(b'\0')
        if fields and fields[-1] == b'':
            fields.pop()
        if len(fields) != 4 * len(uni):
            raise RuntimeError(f'{case.id}: unexpected check-ignore output ({len(fields)} fields for {len(uni)} paths)')
        isdir = dict(uni)
        expect, ignored_files = [], set()
        for i in range(0, len(fields), 4):
            src, line, pat, path = fields[i:i + 4]
            if not src:
                continue
            src = src.decode()
            if src == self.excl:
                src = EXCL
            v = '!' if pat.startswith(b'!') else 'I'
            expect.append((v, path, isdir[path], src, int(line), pat))
            if v == 'I' and not isdir[path]:
                ignored_files.add(path)
        r = subprocess.run([self.git, *cfg, 'ls-files', '-z', '-o', '-i', '--exclude-standard'], cwd=self.wt,
                           capture_output=True, env=self.env, check=True)
        listed = set(x for x in r.stdout.split(b'\0') if x)
        if listed != ignored_files:
            raise GitMismatch(f'{case.id}: check-ignore and ls-files disagree: '
                              f'only check-ignore {sorted(ignored_files - listed)}, only ls-files {sorted(listed - ignored_files)}')
        expect.sort(key=lambda e: (e[1], e[2]))
        case.expect = expect
        case.before_252 = self.before_252
        return case

    def close(self):
        shutil.rmtree(self.root, ignore_errors=True)
