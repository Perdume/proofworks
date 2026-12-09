#!/usr/bin/env python3
"""Record the oracle corpus for crates/globdiff (crates/globdiff/tests/corpus/*.txt).

Every group is one pattern, one option set and a list of paths. Each dialect's
answer for each path comes from the real program:

  minimatch 9.0.9 / 10.2.6 / 11.0.12, picomatch 4.0.7 / 4.0.3 / 2.3.2
      node probe.js (package.json + package-lock.json pin them; `npm ci` first)
  bash      bash 5.3 (--bash): the paths are laid out as files and directories,
            the pattern is expanded by `for f in PATTERN` with globstar and
            nullglob (dotglob / nocaseglob from the options), LC_ALL=C
  gitignore git 2.56.1 (--git): the pattern is the only line of a .gitignore at
            the top of the group's directory; `git check-ignore --no-index -v -n`
            (core.ignoreCase from the options)
  editorconfig  the EditorConfig Python core (requirements.txt): the pattern is
            the only section of a root .editorconfig; a path matches when the
            section's property is in get_properties()

Usage:
  python3 -I gen.py --bash BASH --git GIT [--only random|suites|findings] [--check]

Corpus files: tests/corpus/random.txt (seeded generator), suites.txt (the
libraries' own test suites, suites/*.json), findings.txt (FINDINGS.md cases).
--check regenerates into a temporary directory and compares instead of writing.
"""
import argparse
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import warnings

warnings.filterwarnings("ignore", category=FutureWarning)

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
OUT = os.path.join(ROOT, 'crates', 'globdiff', 'tests', 'corpus')
NPM = ['minimatch9', 'minimatch10', 'minimatch11', 'picomatch4', 'picomatch403', 'picomatch2']
DIALECTS = NPM + ['bash', 'gitignore', 'editorconfig']

# ---------------------------------------------------------------- escaping

def esc(s):
    o = []
    for ch in s:
        if ch == '\\':
            o.append('\\\\')
        elif ord(ch) < 0x20 or ch == '\x7f':
            o.append('\\u{%x}' % ord(ch))
        else:
            o.append(ch)
    return ''.join(o)


def flags(o):
    s = ''.join(c for c, k in (('d', 'dot'), ('n', 'nocase'), ('b', 'matchBase'), ('p', 'posix')) if o.get(k))
    return s or '-'

# ---------------------------------------------------------------- patterns

SEGS = ['a', 'b', 'c', 'ab', 'abc', 'A', 'B', 'x', 'a.js', 'b.js', 'a.ts', 'A.JS', 'index.js', '.a', '.js',
        '.git', '.hidden', '..a', 'a.', 'a..b', 'node_modules', 'src', 'lib', 'test', '1', '2', '10', '01',
        'é', 'é', 'ß', 'ſ', 'K', 'K', '😀', 'a b', 'a\tb', '[a]', '*', '?', '{a,b}', 'a,b', '-',
        '!a', '#a', 'a#', '(a)', 'a|b', '+', '@', '$', '^', '\\a', 'a\\', "a'b", 'a"b', '%', '~', '=', ':',
        'aa', 'aaa', 'ba', 'bb', 'ca', 'x.y.z', 'a.min.js', 'a.d.ts', 'README.md', 'Makefile']

PIECES = (
    ['a', 'b', 'c', 'x', 'A', '.', '.', '/', '/', '/', '-', '_', 'js', '.js', '.ts', 'src', 'é', '😀'] +
    ['*', '*', '*', '**', '**', '?', '?'] +
    ['[a-c]', '[abc]', '[!a]', '[^b]', '[]a]', '[a-]', '[!]', '[.]', '[/]', '[[:alpha:]]', '[[:digit:]]',
     '[[:upper:]]', '[[:space:]]', '[[:punct:]]', '[[:alnum:]]', '[[:word:]]', '[[:foo:]]', '[\\]]', '[z-a]',
     '[', ']', '[a', 'b]'] +
    ['{a,b}', '{a,}', '{,a}', '{a}', '{}', '{1..3}', '{a..c}', '{01..3}', '{a,{b,c}}', '{*,x}', '{a/b,c}',
     '{', '}', ','] +
    ['!(a)', '!(*.js)', '+(a|b)', '@(a|b)', '*(a)', '?(a|b)', '+(*)', '*(a|aa)', '!(a|b)', '@(x)',
     '(a|b)', '(', ')', '|', '!', '+', '@', '#', '$', '^', '\\*', '\\?', '\\[', '\\!', '\\{', '\\', '\\\\',
     '\\.', '\\/', '"', "'", ' ', '\t', ';', '&', '~', '%'])

TEMPLATES = ['**/*.js', '*.js', 'src/**', 'src/**/*', '**', '*', '.*', '*/', '**/', 'a/**/b', '**/a', 'a/*',
             '*.{js,ts}', '!*.js', '!a', '!!a', '/a', './a', 'a/', 'a//b', '**/.git/**', 'node_modules/',
             '*.min.js', '!(*.d).ts', '**/*.@(js|ts)', '[abc]*', 'a?c', '?', '??', '#a', '\\#a', '\\!a',
             '{a,b}/*', 'a/{b,c}/**', '**/*', '*/*', '**/**', '***', '**/*.*', '*.*', 'a.*', '.a/*',
             '*a', 'a*', 'a**', '**a', 'a**/b', 'a/**b', '[[:alpha:]]*', 'a[/]b', 'a\\/b', 'test(/utils/**)']


def rand_pattern(r):
    if r.random() < 0.3:
        p = r.choice(TEMPLATES)
        if r.random() < 0.5:
            k = r.randrange(len(p) + 1)
            p = p[:k] + r.choice(PIECES) + p[k:]
        return p
    n = r.randint(1, 7)
    return ''.join(r.choice(PIECES) for _ in range(n))


def instantiate(r, p):
    """A path that has a fair chance of matching pattern p."""
    out = []
    i = 0
    while i < len(p):
        if p.startswith('**', i):
            k = r.choice([0, 0, 1, 2])
            out.append('/'.join(r.choice(SEGS[:30]) for _ in range(k)))
            i += 2
            continue
        c = p[i]
        if c == '*':
            out.append(r.choice(['', 'a', 'xyz', '.a', 'b.js']))
        elif c == '?':
            out.append(r.choice(['a', 'b', '.', 'é', '😀']))
        elif c == '[':
            j = p.find(']', i + 2)
            if j > 0:
                body = p[i + 1:j].lstrip('!^')
                out.append(r.choice(body) if body and r.random() < 0.7 else r.choice('abz-]'))
                i = j + 1
                continue
            out.append('[')
        elif c == '{':
            j = p.find('}', i)
            if j > 0:
                alts = p[i + 1:j].split(',')
                out.append(r.choice(alts))
                i = j + 1
                continue
            out.append('{')
        elif c == '\\' and i + 1 < len(p):
            out.append(p[i + 1])
            i += 2
            continue
        elif c in '!+@' and i + 1 < len(p) and p[i + 1] == '(':
            j = p.find(')', i)
            if j > 0:
                alts = p[i + 2:j].split('|')
                out.append('' if c == '!' else r.choice(alts) * r.choice([1, 1, 2]))
                i = j + 1
                continue
        else:
            out.append(c)
        i += 1
    s = ''.join(out)
    return s if s else 'a'


def rand_path(r):
    n = r.choice([1, 1, 2, 2, 3, 4])
    s = '/'.join(r.choice(SEGS) for _ in range(n))
    x = r.random()
    if x < 0.04:
        s = '/' + s
    elif x < 0.08:
        s = './' + s
    elif x < 0.12:
        s += '/'
    elif x < 0.14:
        s = s.replace('/', '//', 1) if '/' in s else s + '//'
    return s


def random_groups(seed, n):
    r = random.Random(seed)
    pool = sorted({rand_path(r) for _ in range(3000)})
    groups = []
    opts = [{}, {}, {}, {'dot': True}, {'nocase': True}, {'matchBase': True}, {'dot': True, 'matchBase': True},
            {'posix': True}, {'dot': True, 'posix': True}]
    for _ in range(n):
        p = rand_pattern(r)
        paths = set(r.sample(pool, 14))
        for _ in range(8):
            paths.add(instantiate(r, p.lstrip('!')))
        paths.discard('')
        groups.append({'p': p, 'o': r.choice(opts), 'f': sorted(paths)})
    return groups

# ---------------------------------------------------------------- suites

def suite_groups():
    groups = []
    for name in sorted(os.listdir(os.path.join(HERE, 'suites'))):
        if not name.endswith('.json'):
            continue
        with open(os.path.join(HERE, 'suites', name), encoding='utf-8') as f:
            data = json.load(f)
        for g in data['groups']:
            groups.append({'p': g['p'], 'o': g.get('o', {}), 'f': g['f']})
    return groups


def findings_groups():
    with open(os.path.join(HERE, 'findings.json'), encoding='utf-8') as f:
        return json.load(f)['groups']

# ---------------------------------------------------------------- oracles

def run_npm(groups):
    nm = os.path.join(HERE, 'node_modules')
    if not os.path.isdir(nm):
        sys.exit('gen.py: run `npm ci` in research/globdiff first')
    data = ''.join(json.dumps(g, ensure_ascii=False) + '\n' for g in groups)
    out = subprocess.run(['node', os.path.join(HERE, 'probe.js')], input=data.encode(), capture_output=True, check=True)
    rows = [json.loads(l) for l in out.stdout.decode().splitlines()]
    assert len(rows) == len(groups)
    return rows

SHELL_BAD = set('()|;&<> \t\n\'"$`')


def bash_word_ok(p):
    i = 0
    while i < len(p):
        if p[i] == '\\':
            if i + 1 >= len(p) or p[i + 1] == '\n':
                return False
            i += 2
            continue
        if p[i] in SHELL_BAD:
            return False
        i += 1
    return not p.startswith(('~', '#'))


def rel_ok(path):
    p = path[:-1] if path.endswith('/') else path
    return bool(p) and not p.startswith('/') and all(c not in ('', '.', '..') for c in p.split('/'))


def tree_of(paths):
    """paths -> {normalized path: is_dir} for the paths a tree can hold."""
    norm = [p.rstrip('/') if p.endswith('/') else p for p in paths if rel_ok(p)]
    dirs = {p.rstrip('/') for p in paths if p.endswith('/') and rel_ok(p)}
    for p in norm:
        parts = p.split('/')
        for k in range(1, len(parts)):
            dirs.add('/'.join(parts[:k]))
    return {p: (p in dirs) for p in set(norm)}


def lay_out(base, tree):
    for p, d in sorted(tree.items()):
        full = os.path.join(base, p)
        if d:
            os.makedirs(full, exist_ok=True)
        else:
            os.makedirs(os.path.dirname(full), exist_ok=True)
            if not os.path.isdir(full):
                open(full, 'wb').close()


def run_bash(groups, bash, work):
    res = []
    script = []
    marks = []
    for gi, g in enumerate(groups):
        tree = tree_of(g['f'])
        ok = bash_word_ok(g['p']) and tree
        if not ok:
            marks.append(None)
            continue
        d = os.path.join(work, 'b%d' % gi)
        os.makedirs(d)
        lay_out(d, tree)
        o = g['o']
        script.append('cd %s || exit 3' % shq(d))
        script.append('shopt %s dotglob; shopt %s nocaseglob' % ('-s' if o.get('dot') else '-u', '-s' if o.get('nocase') else '-u'))
        script.append("printf '\\001g%d\\000'; for f in %s; do printf '%%s\\000' \"$f\"; done" % (gi, g['p']))
        marks.append(tree)
    env = {'LC_ALL': 'C', 'PATH': '/usr/bin:/bin', 'HOME': work}
    src = 'shopt -s globstar extglob nullglob\n' + '\n'.join(script) + '\n'
    out = subprocess.run([bash, '--norc', '--noprofile', '-s'], input=src.encode('utf-8', 'surrogateescape'),
                         capture_output=True, env=env)
    if out.returncode != 0:
        sys.exit('bash failed: ' + out.stderr.decode('utf-8', 'replace')[-2000:])
    out = out.stdout
    printed = {}
    cur = None
    for word in out.split(b'\0'):
        if word.startswith(b'\1g'):
            cur = int(word[2:])
            printed[cur] = set()
        elif word and cur is not None:
            w = word.decode('utf-8', 'surrogateescape')
            comps = [c for c in w.split('/') if c not in ('', '.')]
            if '..' not in comps:
                printed[cur].add('/'.join(comps))
    for gi, g in enumerate(groups):
        tree = marks[gi]
        if tree is None:
            res.append('-' * len(g['f']))
            continue
        s = ''
        for p in g['f']:
            if not rel_ok(p):
                s += '-'
            else:
                s += '1' if p.rstrip('/') in printed.get(gi, ()) else '0'
        res.append(s)
    return res


def shq(s):
    return "'" + s.replace("'", "'\\''") + "'"


def run_git(groups, git, work):
    res = [None] * len(groups)
    for nocase in (False, True):
        repo = os.path.join(work, 'git-%d' % nocase)
        os.makedirs(repo)
        env = {'PATH': '/usr/bin:/bin', 'HOME': work, 'GIT_CONFIG_NOSYSTEM': '1', 'XDG_CONFIG_HOME': work, 'LC_ALL': 'C'}
        subprocess.run([git, 'init', '-q', repo], check=True, env=env)
        subprocess.run([git, '-C', repo, 'config', 'core.ignoreCase', 'true' if nocase else 'false'], check=True, env=env)
        queries = []
        for gi, g in enumerate(groups):
            if bool(g['o'].get('nocase')) != nocase:
                continue
            if '\n' in g['p']:
                res[gi] = '-' * len(g['f'])
                continue
            d = os.path.join(repo, 'g%d' % gi)
            os.makedirs(d)
            tree = {p: isd for p, isd in tree_of(g['f']).items() if '.git' not in p.lower().split('/')}
            lay_out(d, tree)
            with open(os.path.join(d, '.gitignore'), 'wb') as f:
                f.write(g['p'].encode('utf-8') + b'\n')
            for p in g['f']:
                q = p.rstrip('/') if p.endswith('/') else p
                if rel_ok(p) and q in tree:
                    queries.append((gi, p, 'g%d/%s' % (gi, q)))
        data = b''.join(q[2].encode('utf-8') + b'\0' for q in queries)
        out = subprocess.run([git, '-C', repo, 'check-ignore', '--no-index', '-v', '-n', '-z', '--stdin'], input=data,
                             capture_output=True, env=env)
        if out.returncode not in (0, 1):
            sys.exit('git check-ignore failed: ' + out.stderr.decode())
        fields = out.stdout.split(b'\0')
        ans = {}
        for k in range(0, len(fields) - 1, 4):
            src, line, pat, path = fields[k:k + 4]
            ans[path.decode('utf-8', 'surrogateescape')] = bool(src) and not pat.startswith(b'!')
        for gi, p, q in queries:
            if res[gi] is None:
                res[gi] = {}
            res[gi][p] = ans[q]
    out = []
    for gi, g in enumerate(groups):
        r = res[gi]
        if isinstance(r, str):
            out.append(r)
            continue
        r = r or {}
        out.append(''.join(('1' if r[p] else '0') if p in r else '-' for p in g['f']))
    return out


def ec_pattern_ok(p):
    if not p or p != p.strip() or any(c in p for c in '\n\r#;'):
        return False
    return True


def run_editorconfig(groups, work):
    """core-py's own section parser and matcher, with the .editorconfig at
    the root of the file system: core-py matches a section name without `/`
    against the absolute path ('**/' + name), so a real directory above the
    .editorconfig would leak into the answers (FINDINGS.md)."""
    import io
    from editorconfig.ini import EditorConfigParser
    out = []
    for g in groups:
        if not ec_pattern_ok(g['p']):
            out.append('-' * len(g['f']))
            continue
        text = 'root = true\n[%s]\nglobdiff_hit = 1\n' % g['p']
        s = ''
        for p in g['f']:
            if not rel_ok(p) or p.endswith('/'):
                s += '-'
                continue
            parser = EditorConfigParser('/' + p)
            try:
                parser._read(io.StringIO(text), '/.editorconfig')
                s += '1' if 'globdiff_hit' in parser.options else '0'
            except Exception:
                s += 'E'
        out.append(s)
    return out


# ---------------------------------------------------------------- output

def write(path, title, groups, results):
    lines = ['# globdiff corpus: %s' % title,
             '# generated by research/globdiff/gen.py; do not edit',
             '# dialects: ' + ' '.join(DIALECTS),
             '# per path: 1 match, 0 no match, E the tool throws, - not recorded', '']
    for g, r in zip(groups, results):
        lines.append('P ' + esc(g['p']))
        lines.append('O ' + flags(g['o']))
        lines.append('F ' + '\t'.join(esc(p) for p in g['f']))
        for d in DIALECTS:
            lines.append('R %s %s' % (d, r[d]))
        lines.append('')
    data = '\n'.join(lines)
    with open(path, 'w', encoding='utf-8') as f:
        f.write(data)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--bash', required=True)
    ap.add_argument('--git', required=True)
    ap.add_argument('--only', choices=['random', 'suites', 'findings'])
    ap.add_argument('--out', default=OUT)
    a = ap.parse_args()
    bver = subprocess.run([a.bash, '-c', 'echo $BASH_VERSION'], capture_output=True, text=True).stdout.strip()
    gver = subprocess.run([a.git, '--version'], capture_output=True, text=True).stdout.strip()
    sets = [('random', 'random patterns and paths, seed 20261209', lambda: random_groups(20261209, 2400)),
            ('suites', "patterns from the libraries' own test suites (suites/*.json)", suite_groups),
            ('findings', 'the cases of FINDINGS.md (findings.json)', findings_groups)]
    os.makedirs(a.out, exist_ok=True)
    for name, title, make in sets:
        if a.only and a.only != name:
            continue
        groups = make()
        work = tempfile.mkdtemp(prefix='globdiff-')
        try:
            npm = run_npm(groups)
            bash = run_bash(groups, a.bash, work)
            git = run_git(groups, a.git, work)
            ec = run_editorconfig(groups, work)
        finally:
            shutil.rmtree(work, ignore_errors=True)
        results = []
        for i in range(len(groups)):
            r = dict(npm[i])
            r['bash'] = bash[i]
            r['gitignore'] = git[i]
            r['editorconfig'] = ec[i]
            results.append(r)
        write(os.path.join(a.out, name + '.txt'), '%s; bash %s, %s, editorconfig %s' % (
            title, bver, gver, __import__('editorconfig').__version__), groups, results)
        n = sum(len(g['f']) for g in groups)
        print('%s: %d groups, %d paths, %d answers' % (name, len(groups), n, n * len(DIALECTS)))


if __name__ == '__main__':
    main()
