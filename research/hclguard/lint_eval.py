"""Measure hclguard's lint rules against a scanner's HCL parser.

usage: python3 lint_eval.py SITE_DIR FAMILY [RULES]

SITE_DIR holds the parser: Checkov's virtualenv site-packages, or
`pip install --target SITE_DIR bc-python-hcl2==0.4.5`. FAMILY names a
recorded corpus in crates/hclguard/tests/data (c1500 is the CANDIDATES-4
corpus); its labels say which documents Terraform accepts, and only those
count. RULES (default HG001,HG002) are the rule ids that target the parser.
Needs `cargo build --release -p hclguard --examples` (examples/lintcorpus).

Reports:
  blind      Terraform accepts, the scanner's parser rejects (the scan skips the file)
  caught     blind and hclguard reports at least one targeted rule
  false-pos  the parser accepts but a targeted rule fired
  repaired   blind documents the parser accepts after `hclguard fix`

Exit status 1 unless every blind document is caught and repaired.
"""
import os, struct, subprocess, sys

site, family = sys.argv[1:3]
rules = set((sys.argv[3] if len(sys.argv) > 3 else 'HG001,HG002').split(','))
sys.path.insert(0, site)
import hcl2  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DATA = os.path.join(ROOT, 'crates', 'hclguard', 'tests', 'data')
raw = open(os.path.join(DATA, family + '.docs'), 'rb').read()
docs, i = [], 0
while i < len(raw):
    (n,) = struct.unpack_from('<I', raw, i)
    docs.append(raw[i + 4:i + 4 + n])
    i += 4 + n
labels = open(os.path.join(DATA, family + '.labels')).read().splitlines()
assert len(labels) == len(docs)
lc = subprocess.run([os.path.join(ROOT, 'target/release/examples/lintcorpus')],
                    input=b''.join(d.hex().encode() + b'\n' for d in docs),
                    capture_output=True, check=True).stdout.decode().splitlines()


def ok(b):
    try:
        hcl2.loads(b.decode('utf-8'))
        return True
    except Exception:
        return False


n = blind = caught = fp = repaired = 0
missed = []
for src, label, l in zip(docs, labels, lc):
    if label[0] != 'A':
        continue
    n += 1
    ids, fixed = l.split('\t')
    hit = bool(rules & set(filter(None, ids.split(','))))
    if ok(src):
        fp += hit
        continue
    blind += 1
    if hit:
        caught += 1
    elif len(missed) < 5:
        missed.append(src[:120])
    if ok(bytes.fromhex(fixed)):
        repaired += 1
print(f'scanner parser on {family}: terraform-accepted={n} blind={blind} caught={caught} '
      f'false-pos={fp} repaired-by-fix={repaired}')
for m in missed:
    print('  missed:', m)
sys.exit(0 if caught == blind == repaired else 1)
