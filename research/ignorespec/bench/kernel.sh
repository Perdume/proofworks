#!/usr/bin/env bash
# Linux 6.19 .gitignore files and a 100,000-path list for the benchmark.
#   kernel.sh OUTDIR   ->  OUTDIR/tree/ (every .gitignore, at its place)  OUTDIR/paths.txt
# paths.txt: the 92,197 files of the release tarball, then build outputs
# (dir/x.o and dir/.x.o.cmd for the first .c files in tarball order) up to 100,000.
set -euo pipefail
out=$(realpath -m "$1")
sha=303079a8250b8f381f82b03f90463d12ac98d4f6b149b761ea75af1323521357
mkdir -p "$out/dl"
tarball="$out/dl/linux-6.19.tar.xz"
[ -f "$tarball" ] || curl -sSfL -o "$tarball" https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-6.19.tar.xz
echo "$sha  $tarball" | sha256sum -c --quiet
rm -rf "$out/tree" && mkdir -p "$out/tree"
tar -xJf "$tarball" -C "$out/tree" --strip-components=1 --wildcards '*.gitignore'
tar -tJf "$tarball" | sed 's#^linux-6.19/##' | grep -v '/$' | grep -v '^$' > "$out/files.txt"
python3 - "$out" <<'PY'
import sys
out = sys.argv[1]
files = open(f'{out}/files.txt').read().split('\n')[:-1]
extra = []
for f in files:
    if len(files) + len(extra) >= 100000:
        break
    if f.endswith('.c'):
        d, _, b = f.rpartition('/')
        pre = d + '/' if d else ''
        extra += [f'{pre}{b[:-2]}.o', f'{pre}.{b[:-2]}.o.cmd']
paths = (files + extra)[:100000]
open(f'{out}/paths.txt', 'w').write('\n'.join(paths) + '\n')
print(f'{len(files)} files + {len(paths) - len(files)} build outputs = {len(paths)} paths, '
      f'{sum(1 for _ in open(f"{out}/files.txt"))} in tarball')
PY
echo "$(find "$out/tree" -name .gitignore | wc -l) .gitignore files, $(cat $(find "$out/tree" -name .gitignore) | wc -l) lines"
