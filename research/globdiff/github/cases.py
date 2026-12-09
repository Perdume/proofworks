#!/usr/bin/env python3
"""The GitHub Actions filter cases for globdiff (crates/globdiff, dialect `gha`).

GitHub evaluates `on.push.paths`, `paths-ignore`, `branches`, `branches-ignore`
and `tags` on its servers, so the oracle is github.com itself: one workflow
file per case, pushed on throwaway `oracle/gha-filters-*` branches of this
repository, and a case matched a path (or a ref) when GitHub created a run for
it. Every job is `if: false`, so a run costs no runner time.

  paths  one branch per path set: `oracle/gha-filters-p/<id>` is the paths base
         commit plus the files of the set, so the push's changed files are
         exactly the set (a new branch is diffed against the parent of its
         deepest new commit)
  refs   one branch per ref name: `oracle/gha-filters-r/<name>`; the case's
         patterns carry that prefix (a literal) so only these pushes can match
  tags   `oracle/gha-filters-t/<name>`, at most three per push (GitHub drops
         the events of a push with more)
  check  every pattern case once, before the others: a workflow GitHub refuses
         to load fails on every push, so refused cases are found here and left
         out of the paths and refs commits

Usage:
  python3 -I cases.py json                       > cases.json
  python3 -I cases.py workflows DIR PHASE        PHASE: check, check2, check3, canary0..canary4,
                                                 paths, paths2, refs, tags
  python3 -I cases.py predict                    expected runs (act's reading)

The tags phase was written but not recorded: this repository's push access
(the session's git proxy) refused tag pushes, so tests/corpus/github.txt has
no tag cases.
"""
import json
import os
import re
import sys

PREFIX_P = 'oracle/gha-filters-p/'
PREFIX_R = 'oracle/gha-filters-r/'
PREFIX_T = 'oracle/gha-filters-t/'
BRANCH_CHECK = 'oracle/gha-filters-check'
BRANCH_CANARY = 'oracle/gha-filters-canary'

# ------------------------------------------------------------------ paths
# id -> the files the push adds (one file unless noted).

PATHS = [
    'README.md', 'readme.md', 'README.MD', 'server.rb', '.env', '.github/ci.yml',
    'page.js', 'page.jsx', 'page.jsxx', 'page.j', 'index.js', 'app.js', 'js/index.js',
    'src/js/app.js', 'docs/README.md', 'docs/file.txt', 'docs/mona/octocat.txt',
    'docs/mona/hello-world.md', 'docs/a/markdown/file.md', 'docs/hello.md',
    'dir/docs/my-file.txt', 'space/docs/plan/space.doc', 'js/README.md', 'a/src/app.js',
    'my-src/code/js/app.js', 'my-post.md', 'path/their-post.md', 'migrate-10909.sql',
    'db/migrate-v1.0.sql', 'db/sept/migrate-v1.sql', 'hello.md', 'README.doc', 'docs',
    'docsx/a.md', 'Docs/a.md', 'sub-project/index.js', 'sub-project/src/index.js',
    'sub-project/docs/readme.md',
    'a', 'b', 'ab', 'abb', 'aab', 'ac', 'aa', 'axb', 'xa', 'xb', 'x', 'd', '1', '12',
    'a.b', 'x.y', 'xay', '.b',
    '?a', '+a', 'a?', 'a+', '?', '+', '*', 'a(b|c)', 'a{2}', '{a,b}', '^a', 'a$', 'a|b', '(a)',
    '!file', 'a!b', '!b', '^b', '-b', '_b', '[b', '[ab]', 'a[]b', 'a]', ']', '#a',
    'a\\b', 'a\\', '\\d', 'a\\/b', 'a b', ' a', 'a ',
    'a/b', 'a/xb', 'a/x/b', 'a/x/y/b', 'a/b/c',
    'xé', 'xéé', 'é', 'x\U0001F600', 'x\U0001F600\U0001F600',
]

# Pushes that change more than one file (for paths-ignore and lists).
PATH_SETS = [
    ('m1', ['docs/hello.md', 'src/app.js']),
    ('m2', ['docs/hello.md', 'docs/file.txt']),
    ('m3', ['sub-project/docs/readme.md', 'sub-project/index.js']),
]

# ------------------------------------------------------------------ path cases
# (id, key, [patterns]); key is the workflow key. Single-pattern `paths`
# cases are the dialect's answers; the others check list semantics.

def P(i, *pats, key='paths', only=None):
    """A case. `only`: the pushes (files or set ids) it is evaluated on, as a
    `branches` filter, for cases that would otherwise run on nearly every push."""
    return (i, key, list(pats), only)

FEW = ['README.md', 'docs/README.md', 'docs/hello.md', 'docs/file.txt', 'm1', 'm2', 'm3']

PATH_CASES = [
    # The documentation's "Patterns to match file paths" table.
    P('doc-star', '*'),
    P('doc-jsx', '*.jsx?'),
    P('doc-js-root', '*.js'),
    P('doc-js-all', '**.js'),
    P('doc-docs-star', 'docs/*'),
    P('doc-docs-2star', 'docs/**'),
    P('doc-docs-md', 'docs/**/*.md'),
    P('doc-any-docs', '**/docs/**'),
    P('doc-readme', '**/README.md'),
    P('doc-src', '**/*src/**'),
    P('doc-post', '**/*-post.md'),
    P('doc-migrate', '**/migrate-*.sql'),
    P('doc-neg', '*.md', '!README.md'),
    P('doc-reneg', '*.md', '!README.md', 'README*'),
    P('doc-subproject', 'sub-project/**', '!sub-project/docs/**'),
    P('doc-ignore-docs', 'docs/**', key='paths-ignore', only=FEW),
    # ? and + as quantifiers of the preceding character
    P('q-lead', '?a'),
    P('q-alone', '?'),
    P('plus-lead', '+a'),
    P('plus-alone', '+'),
    P('q-opt', 'ab?'),
    P('q-mid', 'a?b'),
    P('plus-more', 'ab+'),
    P('q-after-star', 'a*?'),
    P('plus-after-star', 'a*+'),
    P('q-after-2star', 'a**?'),
    P('q-q', 'a??'),
    P('plus-plus', 'a++'),
    P('q-plus', 'a?+'),
    P('plus-q', 'a+?'),
    P('q-after-slash', 'docs/?'),
    P('q-nonascii', 'xé?'),
    P('q-astral', 'x\U0001F600?'),
    # regular-expression characters outside []
    P('re-dot', 'a.b'),
    P('re-group', 'a(b|c)'),
    P('re-paren', '(a)'),
    P('re-alt', 'a|b'),
    P('re-count', 'a{2}'),
    P('re-braces', '{a,b}'),
    P('re-caret', '^a'),
    P('re-dollar', 'a$'),
    P('re-bs-d', '\\d'),
    # []
    P('cls-bang', '[!a]b'),
    P('cls-caret', '[^a]b'),
    P('cls-dash-end', '[a-]b'),
    P('cls-dash-start', '[-a]b'),
    P('cls-dot', 'x[.]y'),
    P('cls-underscore', '[_]b'),
    P('cls-open', '[ab'),
    P('cls-empty', 'a[]b'),
    P('cls-reversed', '[z-a]b'),
    P('cls-a-Z', '[a-Z]b'),
    P('cls-A-z', '[A-z]b'),
    P('cls-nonascii', 'x[é]'),
    P('cls-bracket', '[[]b'),
    P('cls-slash', 'a[/]b'),
    P('cls-star', '[*]'),
    P('cls-q', '[?]'),
    P('cls-ab', '[ab]'),
    P('cls-digits-plus', '[0-9]+'),
    P('cls-single-range', '[a-c]'),
    # escapes
    P('esc-star', '\\*'),
    P('esc-q', '\\?'),
    P('esc-bracket', '\\[ab]'),
    P('esc-bang', '\\!file'),
    P('esc-plain', 'a\\b'),
    P('esc-bs', 'a\\\\b'),
    P('esc-trailing', 'a\\'),
    P('esc-slash', 'a\\/b'),
    # ** and /
    P('ds-inside', 'a**b'),
    P('ds-middle', 'a/**/b'),
    P('ds-prefix', 'a/**b'),
    P('ds-triple', 'a/***'),
    P('ds-double-middle', 'a/**/**/b'),
    P('ds-trailing-slash', 'a/**/'),
    P('star-middle', 'a/*/b'),
    P('star-tail', 'a/*'),
    P('star-inside', 'a*b'),
    P('star-dir', '*/*'),
    P('star-dotdir', '*/ci.yml'),
    P('ds-dotdir', '.github/**'),
    P('ds-dotfile', '**/ci.yml'),
    P('dot-star', '.*'),
    P('lead-slash', '/docs/**'),
    P('lead-dot', './docs/**'),
    P('trail-slash', 'docs/'),
    P('dir-name', 'docs'),
    P('star-md', '*.md'),
    # case, spaces, other literals
    P('case-name', 'README.MD'),
    P('case-dir', 'Docs/**'),
    P('space-in', 'a b'),
    P('space-lead', ' a'),
    P('space-trail', 'a '),
    P('bang-inside', 'a!b'),
    P('hash', '#a'),
    P('bracket-close', 'a]'),
    P('bracket-close-alone', ']'),
    P('empty', ''),
    # lists
    P('neg-only', '!README.md'),
    P('neg-bang-bang', 'docs/**', '!!file'),
    P('list-reinclude', '**.md', '!docs/**', 'docs/hello.md'),
    P('ignore-neg', 'docs/**', '!docs/hello.md', key='paths-ignore', only=FEW),
    P('ignore-neg-first', '!docs/hello.md', 'docs/**', key='paths-ignore', only=FEW),
    P('ignore-empty-list', key='paths-ignore', only=FEW),
    P('paths-empty-list', only=FEW),
]

# ------------------------------------------------------------------ syntax probes
# Patterns only checked for refusal (phase check2): what GitHub accepts in [],
# before ? and +, after \ and in runs of *. Each sits under `zz/`, so it
# matches none of the check commit's files and only a refusal makes a run.

def _probes():
    out = []
    for c in '!"#$%&\'()*+,-./:;<=>?@[\\]^_`{|}~ ':
        out.append(('cls-a%02x' % ord(c), 'zz/[a%sz]' % c))   # c inside a class
        out.append(('cls-%02xa' % ord(c), 'zz/[%sa]' % c))    # c first in a class
    for c in 'aZ09':
        out.append(('cls-one-%s' % c, 'zz/[%s]' % c))
    for lo, hi in ['az', 'AZ', '09', 'Az', 'Za', '0z', '0Z', '9A', 'aa', '!~', 'a9']:
        out.append(('rng-%s%s' % (lo, hi), 'zz/[%s-%s]' % (lo, hi)))
    out += [('rng-two', 'zz/[a-cx-z]'), ('rng-dash-mid', 'zz/[a-c-e]'), ('cls-caret-only', 'zz/[^]'),
            ('cls-caret-caret', 'zz/[^^]'), ('cls-caret-rng', 'zz/[^a-c]'), ('cls-close-first', 'zz/[]a]'),
            ('cls-esc-close', 'zz/[a\\]]'), ('cls-star-star', 'zz/[**]'), ('cls-star-a', 'zz/[*a]'),
            ('cls-a-star', 'zz/[a*]'), ('cls-2star-a', 'zz/[**a]'), ('cls-nested', 'zz/[a[b]c]')]
    for c in 'a.\\/])}*':
        pass
    for pre, name in [('a', 'lit'), ('.', 'dot'), ('/', 'slash'), ('[ab]', 'cls'), ('\\*', 'escstar'),
                      ('\\?', 'escq'), (')', 'paren'), ('}', 'brace'), ('é', 'nonascii'), (' ', 'space'),
                      ('-', 'dash'), ('!', 'bang'), ('#', 'hash'), ('**/', 'dsslash'), ('$', 'dollar'),
                      ('^', 'caret'), ('|', 'bar'), ('\\', 'bs')]:
        out.append(('q-after-%s' % name, 'zz/x%s?' % pre))
        out.append(('plus-after-%s' % name, 'zz/x%s+' % pre))
    out += [('star4', 'zz/****'), ('star2-star', 'zz/**/*'), ('star-2star', 'zz/*/**'),
            ('star2-2star', 'zz/****/a'), ('esc-a', 'zz/\\a'), ('esc-esc', 'zz/\\\\'),
            ('esc-end', 'zz/\\'), ('bang-alone', '!'), ('bang-bang', '!!zz/a'), ('bang-q', '!?'),
            ('newline', 'zz/a\nb'), ('tab', 'zz/a\tb'), ('cr', 'zz/a\rb'), ('nul', 'zz/a\u0000b'),
            ('q-first', '?zz/a'), ('plus-first', '+zz/a'), ('q-q-first', '??zz/a'),
            ('lead-space', ' zz/a'), ('only-space', ' '), ('only-slash', '/'), ('dotdot', 'zz/../a'),
            ('long', 'zz/' + 'a' * 1000)]
    # Second round, after the first showed `[%a]`, `[*]`, `[0-z]` accepted and
    # `[0-Z]`, `[9-A]`, `zz/\\` refused.
    for lo, hi in ['0A', '0a', '5z', '9Z', '9a', 'A0', 'a0', 'Aa', 'aZ', 'Z9', 'z0', '0Y', '1Z', '0z', '0y',
                   'Az', 'A9', '5Z', '0b', '1z']:
        out.append(('rng2-%s%s' % (lo, hi), 'zz/[%s-%s]' % (lo, hi)))
    out += [('pct-only', 'zz/[%]'), ('pct-pct', 'zz/[%%]'), ('pct-41', 'zz/[%41]'), ('pct-20', 'zz/[%20]'),
            ('pct-caret', 'zz/[^%a]'), ('pct-mid', 'zz/[a%]'), ('pct-rng', 'zz/[%a-c]'),
            ('pct-out', 'zz/%a'), ('star-cls-x', 'zz/x[*]'), ('star-cls-2', 'zz/[*][*]'),
            ('star-cls-y', 'zz/[*]y'), ('plus-cls', 'zz/[+]'), ('caret-cls-1', 'zz/[^]a]'),
            ('bs-end-a', 'zz/a\\'), ('bs-end-seg', '\\'), ('bs-end-slash', 'a/\\'), ('bs-end-x', 'x\\'),
            ('bs-mid-seg', 'zz/\\/a'), ('bs-bs-end', 'zz/a\\\\'), ('q-after-q-lead', '?a?'),
            ('plus-lead-q', '+?'), ('q-lead-star', '?*'), ('star-q-lead', '*?')]
    return [(i, 'paths', [p], None) for i, p in out]


PROBES = _probes()
PROBES_ROUND1 = 151  # the first PROBES were pushed on oracle/gha-filters-check2

# Which `\\X` escapes GitHub accepts tells which regular-expression engine
# reads the pattern (they reach it unchanged).
ESCAPES = [('esc-%s' % ('U' + c if c.isupper() else c), 'paths', ['zz/\\' + c], None)
           for c in 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789']
ESCAPES += [('esc-p-braces', 'paths', ['zz/\\p{L}'], None), ('esc-x41', 'paths', ['zz/\\x41'], None),
            ('esc-u0041', 'paths', ['zz/\\u0041'], None), ('esc-cA', 'paths', ['zz/\\cA'], None),
            ('esc-k-name', 'paths', ['zz/\\k<a>'], None), ('esc-o-braces', 'paths', ['zz/\\o{101}'], None)]

# The canary rounds: every probe again, each followed by `README` (a file of
# the pushed commit). A loaded workflow then always makes a run and a refused
# one fails, so a case with neither was not processed and is pushed again.
CANARY = PROBES + ESCAPES
CANARY_SPLIT = 4

# Canary round 2 (oracle/gha-filters-canary4): the five probes no earlier
# round processed, and the escapes the Go-regexp reading (model/) has to get
# right.
CANARY2 = [c for c in CANARY if c[0] in ('rng2-z0', 'rng2-0b', 'pct-rng', 'esc-UP', 'esc-cA')]
CANARY2 += [(i, 'paths', [p], None) for i, p in [
    ('esc2-nonascii', 'zz/\\é'), ('esc2-space', 'zz/a\\ b'), ('esc2-x4', 'zz/\\x4'), ('esc2-x4g', 'zz/\\x4g'),
    ('esc2-012', 'zz/\\012'), ('esc2-08', 'zz/\\08'), ('esc2-pL', 'zz/\\pL'), ('esc2-PL', 'zz/\\PL'),
    ('esc2-pN', 'zz/\\pN'), ('esc2-Q', 'zz/\\Qa'), ('esc2-b-q', 'zz/a\\b?'), ('esc2-b-plus', 'zz/a\\b+'),
    ('esc2-tab', 'zz/\\\t'), ('esc2-nl', 'zz/\\\n'), ('esc2-dq', 'zz/\\d?'), ('esc2-x41q', 'zz/\\x41?'),
    ('esc2-Qstar', 'zz/\\Q*'), ('esc2-E', 'zz/\\Qa\\E'), ('esc2-pX', 'zz/\\pX'), ('esc2-p-brace', 'zz/\\p{Greek}')]]

# ------------------------------------------------------------------ paths, round 2
# Pushes on oracle/gha-filters-q/<id> (parent: their own base). Every case is
# limited to the pushes it is about.
PREFIX_Q = 'oracle/gha-filters-q/'
PATHS2 = ['xREADME.md', 'a/xREADME.md', 'README.md', 'xdocs/a', 'x/b', 'b', 'ab', 'A', '_', '-', 'é',
          'nl\nx', ' ', ' a', 'a b', 'x\U0001F600', 'a/b', 'axb']
PATH_CASES2 = [
    P('q2-ds-readme', '**/README.md', only=['xREADME.md', 'a/xREADME.md', 'README.md']),
    P('q2-ds-docs', '**/docs/**', only=['xdocs/a']),
    P('q2-ds-b', '**/b', only=['x/b', 'b', 'ab']),
    P('q2-ds-only', 'a/**', only=['a/b', 'ab']),
    P('q2-x41', '\\x41', only=['A', '_']),
    P('q2-w', '\\w', only=['_', '-', 'é', 'A']),
    P('q2-s', '\\s', only=[' ', '_']),
    P('q2-s-a', '\\sa', only=[' a']),
    P('q2-esc-space', 'a\\ b', only=['a b']),
    P('q2-nl-lit', 'nl', only=['nl\nx']),
    P('q2-nl-star', 'nl*', only=['nl\nx']),
    P('q2-nl-2star', '**', only=['nl\nx']),
    P('q2-nl-2star-x', '**x', only=['nl\nx']),
    P('q2-nl-q', '?x', only=['nl\nx']),
    P('q2-q-b', '?b', only=['x/b', 'ab', 'b']),
    P('q2-z', 'a\\z', only=['ab', 'b']),
    P('q2-A', '\\Ab', only=['b', 'ab']),
    P('q2-B', 'a\\Bx', only=['axb']),
    P('q2-astral-plus', 'x\U0001F600+', only=['x\U0001F600']),
]

# ------------------------------------------------------------------ refs
REFS = [
    'feature/my-branch', 'feature/beta-a/my-branch', 'feature', 'mona-feature',
    'ver-10-feature', 'v2', 'v2.0', 'v2.9', 'v1.10.1', 'v2.0.0', 'v3.0.0', 'v1x10x1',
    'releases/10', 'releases/10-alpha', 'releases/beta/3-alpha', 'releases/beta/mona',
    'b', 'ab', 'abb', 'axb', 'a.b', 'a(b|c)', 'xb', 'a+b', 'Main', 'main',
]

REF_CASES = [
    P('r-feature-star', 'feature/*', key='branches'),
    P('r-feature-2star', 'feature/**', key='branches'),
    P('r-star-feature', '*feature', key='branches'),
    P('r-v2', 'v2*', key='branches'),
    P('r-semver', 'v[12].[0-9]+.[0-9]+', key='branches'),
    P('r-star', '*', key='branches'),
    P('r-q', 'a?b', key='branches'),
    P('r-plus', 'ab+', key='branches'),
    P('r-dot', 'a.b', key='branches'),
    P('r-group', 'a(b|c)', key='branches'),
    P('r-caret-cls', '[^a]b', key='branches'),
    P('r-esc-plus', 'a\\+b', key='branches'),
    P('r-case', 'main', key='branches'),
    P('r-releases', 'releases/**', '!releases/**-alpha', key='branches'),
    P('r-ignore', 'releases/**-alpha', key='branches-ignore'),
]

# `feature` and `feature/...` cannot exist at once, and this session's git
# proxy refuses branch deletions, so `feature` was never pushed.
NOT_PUSHED = {'feature'}

# The tag workflows are in the refs commit, but this session's git proxy
# refuses tag pushes (HTTP 403), so no tag answers are recorded.
TAGS = ['v1.10.1', 'v2.0', 'v10.0.0']
TAG_CASES = [
    P('t-semver', 'v[12].[0-9]+.[0-9]+', key='tags'),
    P('t-v2', 'v2*', key='tags'),
    P('t-v1dot', 'v1.*', key='tags'),
]


def path_sets():
    """(id, [files]) for every push of the paths phase."""
    out = [('f%03d' % i, [p]) for i, p in enumerate(PATHS)]
    return out + PATH_SETS


def set_id(x):
    """The push id of a file of PATHS or a PATH_SETS id."""
    return x if any(x == s for s, _ in PATH_SETS) else 'f%03d' % PATHS.index(x)


def path_sets2():
    return [('g%03d' % i, [p]) for i, p in enumerate(PATHS2)]


def set_id2(x):
    return 'g%03d' % PATHS2.index(x)


def ref_prefix(key):
    return PREFIX_T if key.startswith('tags') else PREFIX_R


def yaml_str(s):
    # A JSON string is a YAML 1.2 double-quoted scalar.
    return json.dumps(s, ensure_ascii=False)


def workflow(case, phase):
    cid, key, pats, only = case
    if key.startswith(('branches', 'tags')):
        pats = [('!' + ref_prefix(key) + p[1:]) if p.startswith('!') else ref_prefix(key) + p for p in pats]
    lines = ['# globdiff GitHub filter oracle (research/globdiff/github/cases.py): case %s' % cid,
             'name: gf-%s' % cid, 'on:', '  push:']
    if phase.startswith('check'):
        lines.append('    branches: [%s]' % yaml_str(BRANCH_CHECK + phase[len('check'):]))
    elif phase.startswith('canary'):
        lines.append('    branches: [%s]' % yaml_str(BRANCH_CANARY + phase[len('canary'):]))
    elif phase == 'paths2':
        lines.append('    branches: [%s]' % ', '.join(yaml_str(PREFIX_Q + set_id2(x)) for x in only))
    elif phase == 'paths' and only:
        lines.append('    branches: [%s]' % ', '.join(yaml_str(PREFIX_P + set_id(x)) for x in only))
    elif phase == 'paths':
        lines.append('    branches: [%s]' % yaml_str(PREFIX_P + '**'))
    if pats:
        lines.append('    %s:' % key)
        lines += ['      - %s' % yaml_str(p) for p in pats]
    else:
        lines.append('    %s: []' % key)
    lines += ['jobs:', '  j:', '    if: false', '    runs-on: ubuntu-latest', '    steps:',
              '      - run: "true"', '']
    return '\n'.join(lines)


def cases_for(phase):
    if phase == 'paths':
        return PATH_CASES
    if phase == 'refs':
        return REF_CASES
    if phase == 'tags':
        return TAG_CASES
    if phase == 'check':
        # Every path case, so a refused pattern shows up once.
        return PATH_CASES
    if phase == 'check2':
        return PROBES[:PROBES_ROUND1]
    if phase == 'check3':
        return PROBES[PROBES_ROUND1:]
    if phase == 'canary4':
        return [(c[0], c[1], c[2] + ['README'], c[3]) for c in CANARY2]
    if phase == 'paths2':
        return PATH_CASES2
    if phase.startswith('canary'):
        n = int(phase[len('canary'):])
        return [(c[0], c[1], c[2] + ['README'], c[3]) for k, c in enumerate(CANARY) if k % CANARY_SPLIT == n]
    raise SystemExit('unknown phase ' + phase)


def write_workflows(d, phase, skip=()):
    os.makedirs(d, exist_ok=True)
    n = 0
    for c in cases_for(phase):
        if c[0] in skip:
            continue
        with open(os.path.join(d, 'gf-%s.yml' % c[0]), 'w', encoding='utf-8', newline='\n') as f:
            f.write(workflow(c, phase))
        n += 1
    return n


# ------------------------------------------------------------------ prediction
# nektos/act's pkg/workflowpattern reading (a regular expression per
# pattern), only to plan the number of runs; the recorded answers are
# GitHub's.

def act_regex(p):
    r = '^'
    i = 0
    while i < len(p):
        c = p[i]
        if c == '*':
            if p[i + 1:i + 2] == '*':
                if p[i + 2:i + 3] == '/':
                    r += '(.+/)?'
                    i += 3
                else:
                    r += '.*'
                    i += 2
            else:
                r += '[^/]*'
                i += 1
        elif c in '+?':
            r += c if i > 0 else re.escape(c)
            i += 1
        elif c == '[':
            j = p.find(']', i + 1)
            if j < 0 or j == i + 1:
                return None
            r += '[' + ''.join(ch if ch == '-' else re.escape(ch) for ch in p[i + 1:j]) + ']'
            i = j + 1
        elif c == '\\':
            if i + 1 >= len(p):
                return None
            r += re.escape(p[i + 1])
            i += 2
        else:
            r += re.escape(c)
            i += 1
    try:
        return re.compile(r + '$')
    except re.error:
        return None


def act_included(pats, f):
    inc = False
    for p in pats:
        neg = p.startswith('!')
        rx = act_regex(p[1:] if neg else p)
        if rx is None:
            return None
        if rx.match(f):
            inc = not neg
    return inc


def predict():
    total = 0
    for cid, key, pats, only in PATH_CASES:
        n = 0
        for sid, files in path_sets():
            if only and sid not in [set_id(x) for x in only]:
                continue
            if key == 'paths':
                r = [act_included(pats, f) for f in files] if pats else [True]
                hit = any(x for x in r if x)
            else:
                r = [act_included(pats, f) for f in files] if pats else [False]
                hit = not all(x for x in r if x is not None)
            n += bool(hit)
        total += n
        print('%-20s %3d' % (cid, n))
    print('paths runs (approx.):', total, 'pushes:', len(path_sets()))
    rt = 0
    for cid, key, pats, _ in REF_CASES:
        for ref in REFS:
            inc = act_included(pats, ref)
            rt += bool(inc) if key == 'branches' else (inc is False)
    print('refs runs (approx.):', rt, 'pushes:', len(REFS))


def main():
    a = sys.argv[1:]
    if a == ['json']:
        json.dump({'paths': path_sets(), 'path_cases': PATH_CASES, 'probes': PROBES, 'escapes': ESCAPES,
                   'canary2': CANARY2, 'paths2': path_sets2(), 'path_cases2': PATH_CASES2, 'refs': REFS, 'ref_cases': REF_CASES,
                   'tags': TAGS, 'tag_cases': TAG_CASES,
                   'prefix': {'paths': PREFIX_P, 'refs': PREFIX_R, 'tags': PREFIX_T, 'check': BRANCH_CHECK}},
                  sys.stdout, ensure_ascii=False, indent=1)
        print()
    elif len(a) == 3 and a[0] == 'workflows':
        print(write_workflows(a[1], a[2]), 'workflows', file=sys.stderr)
    elif a == ['predict']:
        predict()
    else:
        raise SystemExit(__doc__)


if __name__ == '__main__':
    main()
