#!/usr/bin/env python3
"""Compare the Go model (model/) with the recorded GitHub corpus.

  python3 -I check_model.py MODEL_BINARY CORPUS

Every refused case must be refused by the model, every accepted one loaded,
and every recorded run (or its absence) predicted: `paths`/`branches` run
when some changed file (the ref) is included by the last matching pattern,
`paths-ignore`/`branches-ignore` run when some file is not ignored by it, and
an empty list is no filter.
"""
import subprocess
import sys


def esc(s):
    return ''.join('\\\\' if c == '\\' else ('\\u{%x}' % ord(c) if ord(c) < 0x20 else c) for c in s)


def unesc(s):
    o, i = [], 0
    while i < len(s):
        if s[i] != '\\':
            o.append(s[i]); i += 1; continue
        if s[i + 1] == '\\':
            o.append('\\'); i += 2; continue
        j = s.index('}', i)
        o.append(chr(int(s[i + 3:j], 16))); i = j + 1
    return ''.join(o)


def parse(text):
    cases, cur = [], None
    for line in text.split('\n'):
        if line.startswith('#'):
            continue
        if not line:
            if cur:
                cases.append(cur)
            cur = None
            continue
        tag, _, rest = line.partition(' ')
        if tag == 'case':
            cid, key = rest.split(' ')
            cur = {'id': cid, 'key': key, 'pats': [], 'on': []}
        elif tag == 'pat':
            cur['pats'].append(unesc(rest))
        elif tag in ('refused', 'accepted'):
            cur['status'] = tag
        elif tag == 'on':
            t, ran = rest.rsplit(' ', 1)
            cur['on'].append(([unesc(x) for x in t.split('\t')], ran == '1'))
    if cur:
        cases.append(cur)
    return cases


def main():
    model, corpus = sys.argv[1:]
    cases = parse(open(corpus, encoding='utf-8').read())
    queries = []
    for c in cases:
        for p in c['pats']:
            queries.append((p, ''))
            for files, _ in c['on']:
                for f in files:
                    queries.append((p, f))
    queries = sorted(set(queries))
    inp = ''.join('%s\t%s\n' % (esc(p), esc(f)) for p, f in queries)
    out = subprocess.run([model], input=inp, capture_output=True, text=True, check=True).stdout.split('\n')
    ans = {q: o.split('\t')[0] for q, o in zip(queries, out)}
    bad = n = 0
    for c in cases:
        refused = any(ans[(p, '')] == 'E' for p in c['pats'])
        n += 1
        if refused != (c['status'] == 'refused'):
            bad += 1
            print('VALIDITY', c['id'], c['pats'], 'model refused' if refused else 'model accepted')
            continue
        if refused:
            continue
        for files, ran in c['on']:
            n += 1
            def selected(f):
                sel = False
                for p in c['pats']:
                    if ans[(p, f)] == '1':
                        sel = not p.startswith('!')
                return sel
            if not c['pats']:
                want = True
            elif c['key'] in ('paths', 'branches'):
                want = any(selected(f) for f in files)
            else:
                want = any(not selected(f) for f in files)
            if want != ran:
                bad += 1
                print('RUN', c['id'], c['pats'], files, 'recorded', int(ran), 'model', int(want))
    print('%d checks, %d disagree' % (n, bad))
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
