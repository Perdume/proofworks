"""Which Terraform-valid constructs do the Python HCL parsers used by IaC
scanners reject (or read differently)?  Evidence for hclguard's lint rules.

usage: python3 -I scanners.py SITE_DIR PROBES.txt  (run once per parser)

PROBES.txt: blocks separated by lines of `----`; the first line of each
block is `ID: description`, the rest is the document.  Prints one line per
probe: `ID<TAB>OK|REJECT|<value>`.

The parsers are installed into private target dirs (they share the module
name `hcl2`):
    pip install --target /tmp/py/bc bc-python-hcl2==0.4.5   # Checkov 3.4.x
    pip install --target /tmp/py/p8 python-hcl2==8.2.0
"""
import json
import sys

sys.path.insert(0, sys.argv[1])
import hcl2  # noqa: E402

src = open(sys.argv[2], encoding='utf-8').read()
for block in src.split('\n----\n'):
    head, _, doc = block.partition('\n')
    pid = head.split(':', 1)[0].strip()
    if not pid:
        continue
    try:
        v = hcl2.loads(doc)
        print(f'{pid}\tOK\t{json.dumps(v, default=str, ensure_ascii=False)[:200]}')
    except Exception as e:  # any failure means the scanner skips the file
        print(f'{pid}\tREJECT\t{type(e).__name__}')
