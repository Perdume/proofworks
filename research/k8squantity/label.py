"""Label the corpora with the Go oracle (apimachinery v0.37.3).

    python3 -I label.py ORACLE_BIN CORPUS_DIR OUT_DIR [INFEASIBLE_TSV]

Each corpus runs as one batch under a memory and time limit. If the batch
fails (apimachinery itself can exhaust memory or time on extreme exponents),
the corpus is re-run one record at a time and the records the oracle cannot
finish are listed in OUT_DIR/oracle-infeasible.tsv instead of being labeled.
"""
import os
import subprocess
import sys

ORACLE, CORPUS, OUT = sys.argv[1:4]
INFEASIBLE = sys.argv[4] if len(sys.argv) > 4 else '/tmp/k8squantity-oracle-infeasible.tsv'
MODES = [('realistic.txt', 'parse'), ('random-r4.txt', 'parse'), ('exhaustive4.txt', 'parse'),
         ('boundary.txt', 'parse'), ('fuzz.txt', 'parse'), ('pairs.tsv', 'pairs'), ('mul.tsv', 'mul'),
         ('json.txt', 'json')]
LIMIT = 'ulimit -v 3000000; exec "$0" "$1"'


def run(mode, data, timeout):
    p = subprocess.run(['bash', '-c', LIMIT, ORACLE, mode], input=data, capture_output=True, timeout=timeout)
    if p.returncode != 0:
        raise RuntimeError(p.stderr[-300:])
    return p.stdout


def esc(s):
    return ''.join('\\\\' if c == '\\' else c if 0x20 <= ord(c) <= 0x7E else ''.join('\\x%02x' % b for b in c.encode())
                   for c in s)


infeasible = []
for name, mode in MODES:
    lines = open(os.path.join(CORPUS, name), encoding='utf-8').read().splitlines()
    if name == 'realistic.txt':
        lines = [esc(l) for l in lines]
    data = ''.join(l + '\n' for l in lines).encode()
    try:
        out = run(mode, data, 600)
    except (RuntimeError, subprocess.TimeoutExpired):
        parts = []
        for l in lines:
            try:
                parts.append(run(mode, (l + '\n').encode(), 10))
            except subprocess.TimeoutExpired:
                infeasible.append((name, l, 'timeout>10s'))
            except RuntimeError as e:
                infeasible.append((name, l, 'oom>3GB' if b'out of memory' in str(e).encode() or 'memory' in str(e) else 'crash'))
        out = b''.join(parts)
    base = os.path.splitext(name)[0]
    with open(os.path.join(OUT, base + '.tsv'), 'wb') as f:
        f.write(out)
    print(f'{name}: {out.count(b"\n")} labeled')

with open(INFEASIBLE, 'w') as f:
    f.write('# corpus\trecord\twhy apimachinery v0.37.3 could not label it\n')
    for r in infeasible:
        f.write('\t'.join(r) + '\n')
print(f'infeasible: {len(infeasible)}')
