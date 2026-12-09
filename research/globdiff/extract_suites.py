#!/usr/bin/env python3
"""Pull the pattern x path cases out of the libraries' own test suites into
suites/*.json, for gen.py's 'suites' corpus.

The test files are read as text and tokenized here; nothing in them is run.
Only cases whose options are a subset of {dot, nocase, matchBase} are kept
(picomatch's `basename` is its name for matchBase), since those are the
options globdiff models. The libraries' expected answers are not used: gen.py
asks the pinned programs themselves.

  python3 extract_suites.py --minimatch DIR --picomatch DIR

with DIR a checkout of github.com/isaacs/minimatch at v10.2.6 and of
github.com/micromatch/picomatch at 4.0.7 (the commits pinned as
SUITE_GLOBDIFF_* in scripts/oracle-pins.env; `scripts/oracle-drift.sh
globdiff` checks them out and re-runs this script).
"""
import argparse
import json
import os
import re

KEEP = {'dot': 'dot', 'nocase': 'nocase', 'matchBase': 'matchBase', 'basename': 'matchBase'}
ESC = {'n': '\n', 't': '\t', 'r': '\r', 'b': '\b', 'f': '\f', 'v': '\v', '0': '\0'}
REGEX_BEFORE = set('(,=:[!&|?{};+-*%<>~^') | {None}


def tokens(src):
    """JavaScript tokens: ('s', text) for a string literal, ('p', c) for
    punctuation, ('i', word) for identifiers and numbers. Template strings
    with ${} and regex literals become ('x', None)."""
    out = []
    i, n = 0, len(src)
    last = None
    while i < n:
        c = src[i]
        if c.isspace():
            i += 1
            continue
        if src.startswith('//', i):
            j = src.find('\n', i)
            i = n if j < 0 else j
            continue
        if src.startswith('/*', i):
            j = src.find('*/', i + 2)
            i = n if j < 0 else j + 2
            continue
        if c in '\'"`':
            q = c
            i += 1
            buf = []
            dynamic = False
            while i < n and src[i] != q:
                ch = src[i]
                if ch == '\\':
                    i += 1
                    e = src[i]
                    if e in ESC:
                        buf.append(ESC[e])
                        i += 1
                    elif e == 'x':
                        buf.append(chr(int(src[i + 1:i + 3], 16)))
                        i += 3
                    elif e == 'u':
                        if src[i + 1] == '{':
                            j = src.index('}', i)
                            buf.append(chr(int(src[i + 2:j], 16)))
                            i = j + 1
                        else:
                            buf.append(chr(int(src[i + 1:i + 5], 16)))
                            i += 5
                    elif e == '\n':
                        i += 1
                    else:
                        buf.append(e)
                        i += 1
                    continue
                if q == '`' and src.startswith('${', i):
                    dynamic = True
                buf.append(ch)
                i += 1
            i += 1
            out.append(('x', None) if dynamic else ('s', ''.join(buf)))
            last = 's'
            continue
        if c == '/' and last in REGEX_BEFORE:
            i += 1
            in_class = False
            while i < n:
                ch = src[i]
                if ch == '\\':
                    i += 2
                    continue
                if ch == '[':
                    in_class = True
                elif ch == ']':
                    in_class = False
                elif ch == '/' and not in_class:
                    break
                elif ch == '\n':
                    break
                i += 1
            i += 1
            while i < n and src[i].isalpha():
                i += 1
            out.append(('x', None))
            last = 'x'
            continue
        if c.isalnum() or c in '_$':
            j = i
            while j < n and (src[j].isalnum() or src[j] in '_$'):
                j += 1
            out.append(('i', src[i:j]))
            last = 'i'
            i = j
            continue
        out.append(('p', c))
        last = c
        i += 1
    return out


def options_at(toks, k):
    """Parse `{ key: true, ... }` at toks[k]; (options or None, index after)."""
    if toks[k] != ('p', '{'):
        return {}, k
    opts = {}
    ok = True
    k += 1
    while k < len(toks) and toks[k] != ('p', '}'):
        t = toks[k]
        if t[0] in 'is' and k + 2 < len(toks) and toks[k + 1] == ('p', ':'):
            key, val = t[1], toks[k + 2]
            if key in KEEP and val == ('i', 'true'):
                opts[KEEP[key]] = True
            elif key in KEEP and val == ('i', 'false'):
                pass
            else:
                ok = False
            k += 3
            continue
        k += 1
    return (opts if ok else None), k + 1


def picomatch_cases(path):
    toks = tokens(open(path, encoding='utf-8').read())
    cases = []
    for k in range(len(toks) - 4):
        if toks[k] == ('i', 'isMatch') and toks[k + 1] == ('p', '('):
            a, b = toks[k + 2], toks[k + 4]
            if a[0] != 's' or toks[k + 3] != ('p', ',') or b[0] != 's':
                continue
            opts = {}
            if toks[k + 5] == ('p', ','):
                opts, _ = options_at(toks, k + 6)
            elif toks[k + 5] != ('p', ')'):
                continue
            if opts is None:
                continue
            cases.append((b[1], opts, a[1]))
    return cases


def minimatch_cases(path):
    """`[ 'pattern', [ 'match', ... ] (, { opts })? (, [ files ])? ]`
    entries (patterns.js), `minimatch('path', 'pattern'(, opts))` calls,
    and every string of the file as the path pool."""
    toks = tokens(open(path, encoding='utf-8').read())
    pool = [t[1] for t in toks if t[0] == 's']
    cases = []
    for k in range(len(toks) - 3):
        if toks[k] == ('p', '[') and toks[k + 1][0] == 's' and toks[k + 2] == ('p', ',') and \
                toks[k + 3] in (('p', '['), ('i', 'files')):
            pat = toks[k + 1][1]
            j = k + 4
            listed = []
            while j < len(toks) and toks[j] != ('p', ']'):
                if toks[j][0] == 's':
                    listed.append(toks[j][1])
                j += 1
            opts = {}
            if j + 2 < len(toks) and toks[j + 1] == ('p', ','):
                opts, _ = options_at(toks, j + 2)
            if opts is None:
                continue
            for f in listed or ['']:
                cases.append((pat, opts, f))
        if toks[k] == ('i', 'minimatch') and toks[k + 1] == ('p', '(') and toks[k + 2][0] == 's' and \
                k + 4 < len(toks) and toks[k + 3] == ('p', ',') and toks[k + 4][0] == 's':
            opts = {}
            if k + 5 < len(toks) and toks[k + 5] == ('p', ','):
                opts, _ = options_at(toks, k + 6)
            if opts is not None:
                cases.append((toks[k + 4][1], opts, toks[k + 2][1]))
    return cases, pool


def group(cases, pool, cap):
    by = {}
    for pat, opts, f in cases:
        key = (pat, json.dumps(opts, sort_keys=True))
        by.setdefault(key, [])
        if f not in by[key]:
            by[key].append(f)
    groups = []
    for (pat, o), files in by.items():
        if not pat or len(pat) > 200 or '\0' in pat:
            continue
        files = [f for f in files if len(f) <= 200 and '\0' not in f]
        for f in pool:
            if len(files) >= cap:
                break
            if f not in files and len(f) <= 200 and '\0' not in f and '\n' not in f:
                files.append(f)
        if files:
            groups.append({'p': pat, 'o': json.loads(o), 'f': files})
    return groups


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--minimatch', required=True)
    ap.add_argument('--picomatch', required=True)
    ap.add_argument('--out', default=os.path.join(os.path.dirname(os.path.abspath(__file__)), 'suites'))
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    mm_cases, mm_pool = [], []
    tdir = os.path.join(a.minimatch, 'test')
    for name in sorted(os.listdir(tdir)):
        if name.endswith(('.js', '.ts')):
            c, p = minimatch_cases(os.path.join(tdir, name))
            mm_cases += c
            mm_pool += [x for x in p if x not in mm_pool and '/' in x or re.fullmatch(r'[\w.\-]+', x or '-')]
    pm_cases = []
    tdir = os.path.join(a.picomatch, 'test')
    for name in sorted(os.listdir(tdir)):
        if name.endswith('.js') and 'windows' not in name:
            pm_cases += picomatch_cases(os.path.join(tdir, name))
    pm_pool = []
    for _, _, f in pm_cases:
        if f not in pm_pool:
            pm_pool.append(f)
    sets = {
        'minimatch': group(mm_cases, mm_pool[:400], 24),
        'picomatch': group(pm_cases, [], 1),
    }
    for name, groups in sets.items():
        with open(os.path.join(a.out, name + '.json'), 'w', encoding='utf-8') as f:
            json.dump({'source': name, 'groups': groups}, f, ensure_ascii=False, indent=0)
        n = sum(len(g['f']) for g in groups)
        print('%s: %d patterns, %d paths' % (name, len(groups), n))


if __name__ == '__main__':
    main()
