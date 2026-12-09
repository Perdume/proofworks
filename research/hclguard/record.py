"""Record the checked-in differential corpora and their oracle labels.

usage: python3 record.py OUT_DIR [--oracle PATH]

Writes, for every family, OUT_DIR/<family>.docs (each document as a 4-byte
little-endian length followed by its bytes) and OUT_DIR/<family>.labels (one
line per document: `<parse><eval> <fnv>`), where parse is A/R/P (accepted,
rejected, oracle panic), eval is V/E/P (value, error, oracle panic) and fnv
is the FNV-1a 64-bit hash of the oracle's full LEX<TAB>PARSE<TAB>EVAL line
(research/hclguard/oracle/oracle.go.txt).  tests/differential.rs recomputes
the same line with hclguard and compares hashes.

Families (all deterministic):
  c1500    research/round4/hcl/gen.py (seed 41): the CANDIDATES-4 corpus
  regress  regress.py: hand-written regressions and edge cases
  heredoc  gen_heredoc.py 51 10000: heredoc termination fuzz
  parse    gen_hcl.py 61: first 3000 documents of at most 400 bytes
  eval     gen_eval.py 71 3000: type-directed evaluation fuzz
"""
import argparse, json, os, struct, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
ap = argparse.ArgumentParser()
ap.add_argument('out')
ap.add_argument('--oracle', default=os.path.join(HERE, 'oracle', 'bin', 'hclo'))
a = ap.parse_args()


def run(*cmd, cwd=None):
    return subprocess.run(cmd, capture_output=True, check=True, cwd=cwd).stdout


def c1500():
    with tempfile.TemporaryDirectory() as d:
        run(sys.executable, os.path.join(ROOT, 'research/round4/hcl/gen.py'), cwd=d)
        return [s.encode() for s in json.load(open(os.path.join(d, 'docs.json')))]


def hexdocs(out):
    return [bytes.fromhex(l) for l in out.decode().splitlines()]


def parse_family():
    docs = hexdocs(run(sys.executable, os.path.join(HERE, 'gen_hcl.py'), '61', '12000'))
    return [d for d in docs if len(d) <= 400][:3000]


FAMILIES = {
    'c1500': c1500,
    'regress': lambda: hexdocs(run(sys.executable, os.path.join(HERE, 'regress.py'))),
    'heredoc': lambda: hexdocs(run(sys.executable, os.path.join(HERE, 'gen_heredoc.py'), '51', '10000')),
    'parse': parse_family,
    'eval': lambda: hexdocs(run(sys.executable, os.path.join(HERE, 'gen_eval.py'), '71', '3000')),
}


def fnv(b):
    h = 0xcbf29ce484222325
    for c in b:
        h = ((h ^ c) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return h


os.makedirs(a.out, exist_ok=True)
for name, make in FAMILIES.items():
    docs = make()
    inp = b''.join(d.hex().encode() + b'\n' for d in docs)
    lines = subprocess.run([a.oracle], input=inp, capture_output=True, check=True).stdout.split(b'\n')[:-1]
    assert len(lines) == len(docs), (name, len(lines), len(docs))
    with open(os.path.join(a.out, f'{name}.docs'), 'wb') as f:
        for d in docs:
            f.write(struct.pack('<I', len(d)) + d)
    with open(os.path.join(a.out, f'{name}.labels'), 'w') as f:
        for l in lines:
            _, p, e = l.split(b'\t')
            pc = chr(p[0])
            ec = {ord('{'): 'V', ord('E'): 'E', ord('P'): 'P'}.get(e[0], '?')
            f.write(f'{pc}{ec} {fnv(l):016x}\n')
    acc = sum(1 for l in lines if l.split(b'\t')[1][:1] == b'A')
    val = sum(1 for l in lines if l.split(b'\t')[2][:1] == b'{')
    print(f'{name}: {len(docs)} docs, {acc} accepted, {val} with values')
