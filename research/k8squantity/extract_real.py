"""Extract real quantity strings from Kubernetes manifests inside Go module zips.

    python3 -I extract_real.py OUT_DIR ZIP...

Reads .yaml/.yml/.json members (no extraction to disk), keeps the values of
quantity fields (cpu, memory, storage, ephemeral-storage, hugepages-*,
requests.*, limits.*, sizeLimit); from .go members keeps the string literals
passed to resource.MustParse / ParseQuantity / NewQuantity-free helpers
(`MustParse("...")`, `ParseQuantity("...")`). Writes OUT_DIR/realistic.txt (unique
values, sorted) and OUT_DIR/realistic-sources.tsv (value, count, first file).
"""
import re
import sys
import zipfile
from collections import Counter

KEY = r'(?:cpu|memory|storage|ephemeral-storage|hugepages-[0-9A-Za-z]+|sizeLimit|(?:requests|limits)\.[A-Za-z0-9./_-]+)'
GO = re.compile(r'(?:MustParse|ParseQuantity)\(\s*"((?:[^"\\\n]|\\.)*)"\s*\)')
PAT = re.compile(r'["\']?(' + KEY + r')["\']?\s*:\s*(?:"([^"\n]*)"|\'([^\'\n]*)\'|([^\s,}#\'"]+))')

def main():
    out_dir, zips = sys.argv[1], sys.argv[2:]
    count, first = Counter(), {}
    for zp in zips:
        with zipfile.ZipFile(zp) as z:
            for name in sorted(z.namelist()):
                if '/vendor/' in name:
                    continue
                if name.endswith('.go'):
                    text = z.read(name).decode('utf-8', 'replace')
                    for m in GO.finditer(text):
                        v = m.group(1)
                        if '\\' in v or not v:
                            continue
                        count[v] += 1
                        first.setdefault(v, name)
                    continue
                if not name.endswith(('.yaml', '.yml', '.json')):
                    continue
                text = z.read(name).decode('utf-8', 'replace')
                for m in PAT.finditer(text):
                    v = next(g for g in m.groups()[1:] if g is not None)
                    if not v or v.startswith(('{', '$', '<', '[', '|', '>')) or '\\' in v or '\t' in v:
                        continue
                    if not re.search(r'\d', v):
                        continue
                    count[v] += 1
                    first.setdefault(v, name)
    vals = sorted(count)
    with open(f'{out_dir}/realistic.txt', 'w') as f:
        f.write(''.join(v + '\n' for v in vals))
    with open(f'{out_dir}/realistic-sources.tsv', 'w') as f:
        f.write('# value\tcount\tfirst file (module zip member)\n')
        for v in sorted(vals, key=lambda v: (-count[v], v)):
            f.write(f'{v}\t{count[v]}\t{first[v]}\n')
    print(f'{len(vals)} unique values, {sum(count.values())} occurrences')

main()
