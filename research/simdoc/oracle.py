"""simdoc against an independent Python implementation (make verify-full).

usage: python3 -I oracle.py SIMDOC_BINARY [random-strings]

1. Normalization: random strings over every code point Python's unicodedata (15.1) has
   assigned, plus Hangul jamo, combining marks, full-width and upper-case letters, through
   `simdoc --normalize` (in files of 500 strings each, joined by line breaks, which never
   compose and are never kept) and through Python: width fold, str.lower, NFC, str.isalnum.
2. Fingerprints: the P25 corpus with its assignment excluded, `simdoc --fingerprints` against
   FNV-1a 64 + fmix64 k-gram hashes and winnowing (rightmost minimum, excluded k-grams
   skipped) written here from the definition.
3. Pairs: the shared-fingerprint count of every pair in `simdoc --json --min-shared 1` against
   set intersections of the Python fingerprints; every pair with 2+ shared fingerprints must
   be reported, every reported pair must share a fingerprint.
"""
import json
import os
import random
import subprocess
import sys
import tempfile
import unicodedata

K, W = 12, 8
BIN = sys.argv[1]
N = int(sys.argv[2]) if len(sys.argv) > 2 else 50000
HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE = os.path.join(HERE, '..', '..', 'crates', 'simdoc', 'tests', 'data', 'p25.tsv')


def fold_width(c):
    o = ord(c)
    if 0xFF01 <= o <= 0xFF5E:
        return chr(o - 0xFEE0)
    if o == 0x3000:
        return ' '
    return c


def normalize(t):
    t = ''.join(fold_width(c).lower() for c in t)
    return ''.join(c for c in unicodedata.normalize('NFC', t) if c.isalnum())


MASK = (1 << 64) - 1


def fmix64(h):
    h ^= h >> 33
    h = (h * 0xFF51AFD7ED558CCD) & MASK
    h ^= h >> 33
    h = (h * 0xC4CEB9FE1A85EC53) & MASK
    return h ^ (h >> 33)


def hash_text(s):
    h = 0xCBF29CE484222325
    for b in s.encode():
        h = ((h ^ b) * 0x100000001B3) & MASK
    return fmix64(h)


def winnow(s, excluded):
    hs = [hash_text(s[i:i + K]) for i in range(len(s) - K + 1)]
    m = len(hs)
    if m == 0:
        return []
    win = min(W, m)
    out, last = [], -1
    for i in range(m - win + 1):
        best = None
        for j in range(i, i + win):
            if hs[j] in excluded:
                continue
            if best is None or hs[j] <= hs[best]:
                best = j
        if best is not None and best != last:
            out.append((best, hs[best]))
            last = best
    return out


def run(args):
    p = subprocess.run([BIN] + args, capture_output=True, text=True)
    if p.returncode not in (0, 1):
        sys.exit('oracle: %s %s -> exit %d: %s' % (BIN, ' '.join(args[:3]), p.returncode, p.stderr))
    return p.stdout


def main():
    r = random.Random(2026)
    tmp = tempfile.mkdtemp(prefix='simdoc-oracle-')
    assigned = [c for c in range(0x110000)
                if not 0xD800 <= c <= 0xDFFF and unicodedata.category(chr(c)) not in ('Cn', 'Cs', 'Co')
                and chr(c) not in '\n\r\x85  \x0b\x0c\x1c\x1d\x1e']
    korean = [chr(c) for c in list(range(0xAC00, 0xD7A4, 7)) + list(range(0x1100, 0x1113)) + list(range(0x1161, 0x1176))
              + list(range(0x11A8, 0x11C3)) + list(range(0x3131, 0x318F))]
    marks = [chr(c) for c in range(0x300, 0x370)] + ['̣', 'ͅ', 'ְ', 'ཱི', 'ᴖ5']
    wide = [chr(c) for c in range(0xFF01, 0xFF5F)] + [chr(c) for c in range(0x41, 0x5B)] + ['İ', 'Σ', 'ß']
    strings = []
    for _ in range(N):
        pool = r.choice([assigned, korean, marks + korean, wide + marks, assigned + marks])
        s = ''.join(chr(x) if isinstance(x, int) else x for x in (r.choice(pool) for _ in range(r.randint(0, 24))))
        strings.append(s)
    bad = 0
    for i in range(0, N, 500):
        chunk = strings[i:i + 500]
        path = os.path.join(tmp, 'n%d.txt' % i)
        with open(path, 'w', encoding='utf-8', newline='') as f:
            f.write('\n'.join(chunk))
        got = run(['--normalize', path]).rstrip('\n')
        want = ''.join(normalize(s) for s in chunk)
        if got != want:
            # Find the first string that differs.
            pos = 0
            for s in chunk:
                n = normalize(s)
                if got[pos:pos + len(n)] != n:
                    print('normalize differs for %r: python %r, simdoc %r' % (s, n, got[pos:pos + len(n) + 4]))
                    break
                pos += len(n)
            bad += 1
    if bad:
        sys.exit('oracle: normalization differs in %d of %d files' % (bad, (N + 499) // 500))
    print('oracle: normalization of %d random strings identical to Python %s unicodedata %s (fold width, lower, NFC, isalnum)'
          % (N, sys.version.split()[0], unicodedata.unidata_version))

    prompt, docs = None, []
    for line in open(FIXTURE, encoding='utf-8'):
        f = line.rstrip('\n').split('\t')
        if f[0] == 'prompt':
            prompt = f[1]
        elif f[0] == 'doc':
            docs.append(f[2])
    pp = os.path.join(tmp, 'prompt.txt')
    open(pp, 'w', encoding='utf-8').write(prompt)
    paths = []
    for i, d in enumerate(docs):
        p = os.path.join(tmp, 'd%02d.txt' % i)
        open(p, 'w', encoding='utf-8').write(d)
        paths.append(p)
    pn = normalize(prompt)
    excluded = {hash_text(pn[i:i + K]) for i in range(len(pn) - K + 1)}
    fps = [winnow(normalize(d), excluded) for d in docs]
    got = {}
    for line in run(['--fingerprints', '--exclude', pp] + paths).splitlines():
        path, pos, h = line.split('\t')
        got.setdefault(path, []).append((int(pos), int(h, 16)))
    for p, want in zip(paths, fps):
        if got.get(p, []) != want:
            sys.exit('oracle: fingerprints of %s differ (python %d, simdoc %d)' % (p, len(want), len(got.get(p, []))))
    print('oracle: fingerprints of the 40 P25 essays, assignment excluded, identical (%d fingerprints, FNV-1a + fmix64, winnowing from the definition)'
          % sum(map(len, fps)))

    rep = json.loads(run(['--json', '--min-shared', '1', '--exclude', pp] + paths))
    sets = [{h for _, h in f} for f in fps]
    reported = {(q['a'], q['b']): q['shared_fingerprints'] for q in rep['pairs']}
    python = {}
    for a in range(40):
        for b in range(a + 1, 40):
            n = len(sets[a] & sets[b])
            if n:
                python[(a, b)] = n
    for key, n in reported.items():
        if python.get(key) != n:
            sys.exit('oracle: pair %s: simdoc %d shared fingerprints, python %s' % (key, n, python.get(key)))
    missing = [k for k, n in python.items() if n >= 2 and k not in reported]
    if missing:
        sys.exit('oracle: pairs with 2+ shared fingerprints not reported: %s' % missing)
    print('oracle: P25 pairs: %d share a fingerprint in Python, %d reported by simdoc with the same counts (none with 2+ missing)'
          % (len(python), len(reported)))


main()
