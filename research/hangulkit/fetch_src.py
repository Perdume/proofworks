#!/usr/bin/env python3
"""Download the es-hangul source tree (src/, package.json, LICENSE) for one git tag from jsDelivr's
GitHub mirror into DIR/es-hangul-src, and check it against the pinned tree digest.

    python3 fetch_src.py DIR [TAG] [DIGEST]

The tree digest is sha256 over the lines "<path>\\t<sha256 of file>\\n", sorted by path. jsDelivr
is used because the GitHub archive endpoint is not reachable from every sandbox; the digest makes
the mirror's answer checkable.
"""
import hashlib
import json
import os
import sys
import urllib.parse
import urllib.request

TAG = 'es-hangul@2.4.0'
DIGEST = 'c93a5bf6bc9bf4aedfdfb3c31ceded23cde98921f013e1ee5d9f446e6af33d23'


def tree_digest(base):
    lines = []
    for dp, _, fs in os.walk(base):
        for f in fs:
            p = os.path.join(dp, f)
            rel = os.path.relpath(p, base).replace(os.sep, '/')
            lines.append(f'{rel}\t{hashlib.sha256(open(p, "rb").read()).hexdigest()}\n')
    return hashlib.sha256(''.join(sorted(lines)).encode()).hexdigest(), len(lines)


def main():
    out = os.path.join(sys.argv[1], 'es-hangul-src')
    tag = sys.argv[2] if len(sys.argv) > 2 else TAG
    want = sys.argv[3] if len(sys.argv) > 3 else DIGEST
    if os.path.isdir(out):
        got, n = tree_digest(out)
        if got == want:
            print(f'fetch_src: {n} files present and verified in {out}')
            return
    q = urllib.parse.quote(tag, safe='')
    listing = json.load(urllib.request.urlopen(f'https://data.jsdelivr.com/v1/packages/gh/toss/es-hangul@{q}?structure=flat'))
    for f in listing['files']:
        name = f['name']
        if not (name.startswith('/src/') or name in ('/package.json', '/LICENSE')):
            continue
        dst = os.path.join(out, name.lstrip('/'))
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        with urllib.request.urlopen(f'https://cdn.jsdelivr.net/gh/toss/es-hangul@{tag}{name}') as r:
            open(dst, 'wb').write(r.read())
    got, n = tree_digest(out)
    if got != want:
        sys.exit(f'fetch_src: tree digest {got} != pinned {want} ({n} files)')
    print(f'fetch_src: {n} files downloaded and verified in {out}')


if __name__ == '__main__':
    if sys.argv[1:2] == ['digest']:
        print(*tree_digest(sys.argv[2]))
    else:
        main()
