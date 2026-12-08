#!/usr/bin/env python3
"""Track B / dotenv-portable micro-PoC: differential probe over the (unspecified) .env format.
Oracles: python-dotenv, npm dotenv, Node built-in util.parseEnv, Go godotenv, Go compose-go (Docker Compose),
Rust dotenvy. DESYNC = two non-erroring oracles produce different key->value maps for the same file."""
import collections, json, os, subprocess, sys, time
import logging; logging.getLogger("dotenv.main").setLevel(logging.CRITICAL); logging.getLogger("dotenv").setLevel(logging.CRITICAL)
from dotenv import dotenv_values
D, N = '/tmp/envfz', int(sys.argv[1]) if len(sys.argv) > 1 else 2000
# Each case: a .env body + a short label naming the contested construct.
CASES = [
    ('plain',               b'A=1\nB=2\n'),
    ('export-prefix',       b'export A=1\nexport B=hi\n'),
    ('inline-comment',      b'A=1 # note\nB=2# tight\n'),
    ('hash-in-unquoted',    b'A=foo#bar\nB=a b # c\n'),
    ('dq-escape-n',         b'A="line1\\nline2"\n'),
    ('sq-no-escape',        b"A='line1\\nline2'\n"),
    ('dq-expand',           b'B=x\nA="${B}y"\n'),
    ('sq-no-expand',        b"B=x\nA='${B}y'\n"),
    ('unquoted-expand',     b'B=x\nA=${B}y\n'),
    ('whitespace-trim',     b'A =  spaced  \nB=\ttab\t\n'),
    ('multiline-dq',        b'A="one\ntwo"\nB=after\n'),
    ('empty-and-bare',      b'A=\nB\nC=3\n'),
    ('crlf',                b'A=1\r\nB=2\r\n'),
    ('quote-then-garbage',  b'A="q"trail\n'),
    ('colon-and-yaml',      b'A: 1\nB=2\n'),
    ('dup-key',             b'A=1\nA=2\n'),
    ('escaped-dollar',      b'B=x\nA=\\${B}\n'),
    ('backtick',            b'A=`cmd`\n'),
    ('leading-dot-key',     b'.A=1\n1B=2\nC-D=3\n'),
    ('utf8-bom',            b'\xef\xbb\xbfA=1\n'),
]
def pyval(p):
    try:
        d = dotenv_values(p); return {k: ('' if v is None else v) for k, v in d.items()}
    except Exception: return '!ERR'
# Go emits 2 json lines/file (godotenv, compose-go); Node emits 2 (npm dotenv, util.parseEnv).
def batch2(cmd, ps, names):
    o = subprocess.run(cmd, input='\n'.join(ps) + '\n', capture_output=True, text=True).stdout.splitlines()
    return {names[0]: [json.loads(o[2 * i]) for i in range(len(ps))], names[1]: [json.loads(o[2 * i + 1]) for i in range(len(ps))]}
def batch1(cmd, ps):
    return [json.loads(l) for l in subprocess.run(cmd, input='\n'.join(ps) + '\n', capture_output=True, text=True).stdout.splitlines()]
if __name__ == '__main__':
    os.makedirs(D, exist_ok=True); paths, labels = [], []
    for i in range(N):
        lab, body = CASES[i % len(CASES)]; p = f'{D}/{i}.env'; open(p, 'wb').write(body); paths.append(p); labels.append(lab)
    here = os.path.dirname(os.path.abspath(__file__)) + '/oracles'; res, tm = {}, {}
    t = time.time(); res['python-dotenv'] = [pyval(p) for p in paths]; tm['python-dotenv'] = N / (time.time() - t)
    t = time.time(); g = batch2(['/tmp/bin/env-go'], paths, ['godotenv', 'compose-go']); res.update(g); tm['go(x2)'] = N / (time.time() - t)
    t = time.time(); n = batch2(['node', here + '/node/oracle.js'], paths, ['npm-dotenv', 'util.parseEnv']); res.update(n); tm['node(x2)'] = N / (time.time() - t)
    t = time.time(); res['dotenvy'] = batch1(['/tmp/bin/env-rs'], paths); tm['dotenvy'] = N / (time.time() - t)
    oracles = ['python-dotenv', 'npm-dotenv', 'util.parseEnv', 'godotenv', 'compose-go', 'dotenvy']
    desync, cls, by_label = 0, collections.Counter(), collections.Counter()
    seen = set()
    for i in range(N):
        ok = {o: json.dumps(res[o][i], sort_keys=True) for o in oracles if res[o][i] != '!ERR'}
        if len(set(ok.values())) > 1:
            desync += 1; by_label[labels[i]] += 1
            grp = collections.defaultdict(list); [grp[v].append(o) for o, v in ok.items()]
            key = (labels[i], ' | '.join(sorted('+'.join(sorted(g)) for g in grp.values())))
            cls[key] += 1
            if labels[i] not in seen:
                seen.add(labels[i]); print('EX', labels[i], json.dumps({o: res[o][i] for o in ok}, ensure_ascii=False))
    print('throughput files/s:', {k: round(v) for k, v in tm.items()})
    print(f'files={N} desync={desync} ({100*desync/N:.1f}%)  constructs-with-any-disagreement={len(by_label)}/{len(CASES)}')
    for lab, c in by_label.most_common(): print(f'{c:5d}  {lab}')
