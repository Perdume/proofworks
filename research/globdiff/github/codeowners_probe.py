#!/usr/bin/env python3
"""Which CODEOWNERS patterns GitHub refuses: one CODEOWNERS file of probe
lines pushed on oracle/codeowners-check, then GitHub's own syntax check
(`GET /repos/{owner}/{repo}/codeowners/errors?ref=...`) lists the refused
lines. No workflow runs.

  python3 -I codeowners_probe.py push            push the probe file
  python3 -I codeowners_probe.py fetch > raw/codeowners-errors.json
  python3 -I codeowners_probe.py build raw/codeowners-errors.json > ../../../crates/globdiff/tests/corpus/codeowners.txt
"""
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import push  # noqa: E402
from collect import esc  # noqa: E402

REPO = os.environ.get('ORACLE_REPO', 'perdume/proofworks')
BRANCH = 'oracle/codeowners-check'
OWNER = '@Perdume'
PATTERNS = [
    '*', '*.js', '/build/logs/', 'docs/*', 'apps/', '/docs/', '**/logs', '/apps/github', 'a/**/b', '**', '/**',
    'a**b', '***', 'a/***', '**/', '/', '?', 'a?b', '!a', '[ab]', 'a[b', 'a]b', '\\#a', 'a\\ b', 'a\\*', '{a,b}',
    'a,b', 'é', 'a b\\', '~a', 'a~', 'a@b', 'a:b', 'a;b', 'a=b', 'a%b', 'a&b', "a'b", 'a"b', 'a$b', 'a^b', 'a|b',
    'a<b', 'a>b', 'a+b', 'a(b)', '.a', 'a.', './a', '../a', 'a/./b', 'a//b', '\\a', 'a\\', '\\\\', 'A',
    '-a', '_a', '@a', '1', 'a\tb', '😀',
]


def text():
    return ''.join('%s %s\n' % (p, OWNER) for p in PATTERNS)


def cmd_push():
    root = {'.github': {'CODEOWNERS': text().encode()},
            'README': b'globdiff CODEOWNERS oracle: refused-pattern check (research/globdiff/github)\n'}
    c = push.commit(push.tree(root), 'globdiff oracle: CODEOWNERS refused-pattern check')
    push.push(['%s:refs/heads/%s' % (c, BRANCH)])


def cmd_fetch():
    r = subprocess.run(['gh', 'api', 'repos/%s/codeowners/errors?ref=%s' % (REPO, BRANCH)],
                       capture_output=True, check=True)
    d = json.loads(r.stdout)
    errs = [{k: e.get(k) for k in ('line', 'column', 'kind', 'message', 'source')} for e in d['errors']]
    json.dump({'branch': BRANCH, 'errors': errs}, sys.stdout, ensure_ascii=False, indent=1)
    print()


def cmd_build(raw):
    d = json.load(open(raw, encoding='utf-8'))
    bad = {}
    for e in d['errors']:
        bad.setdefault(e['line'], []).append(e['kind'])
    w = sys.stdout.write
    w('# globdiff corpus: CODEOWNERS lines GitHub refuses (GET codeowners/errors), recorded by\n')
    w('# research/globdiff/github/codeowners_probe.py; do not edit\n')
    w('# per line: R GitHub refuses the pattern, O it refuses the owners (whitespace split the\n')
    w('# pattern), W it warns, A it accepts; the error kinds; the pattern\n')
    for k, p in enumerate(PATTERNS, 1):
        kinds = [x for x in bad.get(k, []) if x != 'Unknown owner']
        tag = 'R' if 'Invalid pattern' in kinds else 'O' if 'Invalid owner' in kinds else 'W' if kinds else 'A'
        w('%s\t%s\t%s\n' % (tag, ','.join(kinds) or '-', esc(p)))


def main():
    a = sys.argv[1:]
    if a == ['push']:
        cmd_push()
    elif a == ['fetch']:
        cmd_fetch()
    elif len(a) == 2 and a[0] == 'build':
        cmd_build(a[1])
    else:
        raise SystemExit(__doc__)


if __name__ == '__main__':
    main()
