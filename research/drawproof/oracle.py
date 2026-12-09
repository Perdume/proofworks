"""Oracle corpora for crates/drawproof (Python hashlib, unicodedata and drawproof_ref.py).

Inputs come from a SplitMix64 stream that crates/drawproof/tests/common/mod.rs repeats step
for step, so only digests are committed:

    python3 oracle.py sha256 --cases 100000 --seed 1      > tests/data/sha256-100k.txt
    python3 oracle.py nfc    --cases 100000 --seed 1      > tests/data/nfc-100k.txt
    python3 oracle.py draws  --cases 10000  --seed 1      > tests/data/draws-10k.txt
    python3 oracle.py draws  --cases 10000  --seed 7 --per-case > /tmp/x   (one line per case)
    python3 oracle.py check  tests/data                   (re-derive all three, exit 1 on drift)

Block lines: `<kind> <block> <sha256 of the concatenated case digests or outputs>`.
"""
import hashlib
import os
import sys
import unicodedata

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import drawproof_ref as ref  # noqa: E402

M64 = (1 << 64) - 1


class SplitMix:
    def __init__(self, seed):
        self.s = seed & M64

    def next(self):
        self.s = (self.s + 0x9E3779B97F4A7C15) & M64
        z = self.s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & M64
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & M64
        return z ^ (z >> 31)

    def below(self, n):
        return self.next() % n


def sha_inputs(cases, seed):
    r = SplitMix(seed)
    for _ in range(cases):
        x = r.next()
        n = (x >> 8) % 1100 if x % 4 == 0 else (x >> 8) % 130
        out = bytearray()
        while len(out) < n:
            out += r.next().to_bytes(8, 'little')
        yield bytes(out[:n])


NFC_RANGES = [
    (0x41, 0x5A), (0x300, 0x36F), (0xC0, 0x24F), (0x1100, 0x11FF), (0xAC00, 0xD7A3), (0x3130, 0x318F),
    (0x900, 0x97F), (0xF00, 0xFFF), (0x1E00, 0x1EFF), (0x1F00, 0x1FFF), (0xF900, 0xFAFF), (0x2000, 0x206F),
    (0x1D150, 0x1D1CF), (0x0, 0x10FFFF), (0x590, 0x5FF), (0xB00, 0xB7F), (0x3040, 0x30FF), (0x300, 0x314),
    (0x1100, 0x1112), (0x1161, 0x1175), (0x11A8, 0x11C2), (0x2F800, 0x2FA1F), (0x11100, 0x1114F), (0x16D40, 0x16D7F),
]


def nfc_inputs(cases, seed):
    r = SplitMix(seed)
    for _ in range(cases):
        n = r.below(12)
        s = []
        for _ in range(n):
            x = r.next()
            lo, hi = NFC_RANGES[x % len(NFC_RANGES)]
            cp = lo + (x >> 16) % (hi - lo + 1)
            if 0xD800 <= cp <= 0xDFFF:
                cp = 0xFFFD
            s.append(chr(cp))
        yield ''.join(s)


def hangul_nfd(cp):
    s = cp - 0xAC00
    out = [0x1100 + s // 588, 0x1161 + (s % 588) // 28]
    if s % 28:
        out.append(0x11A7 + s % 28)
    return ''.join(map(chr, out))


def draw_case(r, i):
    """One random draw, as raw inputs (exactly as the Rust tests build them)."""
    if r.below(10) != 0:
        m = 1 + r.below(40)
    else:
        m = 1 + r.below(1500)
    sep = ['\n', '\r\n', '\r'][r.below(3)]
    bom = r.below(20) == 0
    lines = []
    prev = None
    for k in range(m):
        if r.below(12) == 0:
            lines.append(['', '  ', '\t　'][r.below(3)])
        nsyl = 1 + r.below(4)
        syl = [0xAC00 + r.below(11172) for _ in range(nsyl)]
        form = r.below(16)
        name = ''.join(map(chr, syl))
        if form == 0:
            name = ''.join(hangul_nfd(c) for c in syl)
        elif form == 1:
            name = name + 'é'
        elif form == 2:
            name = '  ' + name + '\t'
        elif form == 3:
            name = '　' + name + ' '
        elif form == 4:
            name = ' \t '.join(map(chr, syl))
        elif form == 5 and prev is not None:
            name = prev
        prev = name
        lines.append(name)
    roster_text = ('﻿' if bom else '') + sep.join(lines) + (sep if r.below(2) else '')
    kk = r.below(5)
    kind, params, slots_text = 'order', None, None
    if kk == 1:
        kind, params = 'pick', 1 + r.below(m)
    elif kk == 2:
        t = 1 + r.below(min(4, m))
        params, total = [], 0
        for j in range(t):
            mx = (m - total) - (t - j - 1)
            sz = 1 + r.below(mx)
            total += sz
            label = '%d등' % (j + 1)
            if r.below(2):
                label += ' 상품권  5만원'
            params.append((sz, label))
        kind = 'tiers'
    elif kk == 3:
        if m >= 2:
            kind, params = 'groups', 2 + r.below(min(m, 12) - 1)
    elif kk == 4:
        kind = 'assign'
        n = 1 + r.below(2 * m + 1)
        slots_text = '\n'.join('B%d-%03d' % (1 + r.below(3), j + 1) for j in range(n))
    nn = r.below(3)
    notes = ['메모 %d  끝' % j for j in range(nn)]
    sl = 1 + r.below(40)
    secret = ''.join(chr(0x21 + r.below(94)) for _ in range(sl))
    bf = r.below(3)
    if bf == 0:
        bformat, bdesc, bvalue = 'none', '', None
    elif bf == 1:
        bformat, bdesc = 'numbers', '로또 번호'
        cnt = 1 + r.below(7)
        parts = []
        for j in range(cnt):
            v = r.below(46)
            txt = '%02d' % v if r.below(2) else '%d' % v
            if j:
                parts.append([', ', ',', ' ', ' + ', '·', '　'][r.below(6)])
            parts.append(txt)
        bvalue = ''.join(parts)
        if r.below(5) == 0:
            bvalue = ''.join(chr(ord(c) - 0x30 + 0xFF10) if '0' <= c <= '9' else c for c in bvalue)
    else:
        bformat, bdesc = 'text', '블록 해시'
        bvalue = '%016x' % r.next()
        if r.below(2):
            bvalue = bvalue.upper()
        bvalue = '  ' + bvalue + ' '
    return dict(title='추첨 %d' % i, notes=notes, kind=kind, params=params, roster_text=roster_text,
                slots_text=slots_text, secret=secret, beacon_format=bformat, beacon=bdesc, beacon_value=bvalue)


def draw_records(cases, seed):
    r = SplitMix(seed)
    for i in range(cases):
        c = draw_case(r, i)
        yield ref.make_record(c['title'], c['notes'], c['kind'], c['params'], c['roster_text'], c['slots_text'],
                              c['secret'], c['beacon_format'], c['beacon'], c['beacon_value'] or '')


def blocks(kind, items, per_block):
    h = hashlib.sha256()
    n = 0
    out = []
    for it in items:
        h.update(it)
        n += 1
        if n % per_block == 0:
            out.append('%s %d %s' % (kind, n // per_block - 1, h.hexdigest()))
            h = hashlib.sha256()
    if n % per_block:
        out.append('%s %d %s' % (kind, n // per_block, h.hexdigest()))
    return out


def produce(kind, cases, seed, per_case=False):
    if kind == 'sha256':
        items = (hashlib.sha256(b).digest() for b in sha_inputs(cases, seed))
        per = 1000
    elif kind == 'nfc':
        items = (unicodedata.normalize('NFC', s).encode() + b'\xff' for s in nfc_inputs(cases, seed))
        per = 1000
    elif kind == 'draws':
        items = (hashlib.sha256(rec.encode()).digest() for rec in draw_records(cases, seed))
        per = 100
    else:
        raise SystemExit('unknown corpus ' + kind)
    head = ['# drawproof oracle: %s, %d cases, seed %d, Python %s, unicodedata %s'
            % (kind, cases, seed, sys.version.split()[0], unicodedata.unidata_version)]
    if per_case:
        return head + ['%d %s' % (i, d.hex()) for i, d in enumerate(items)]
    return head + blocks(kind, items, per)


CORPORA = [('sha256', 'sha256-100k.txt', 100000), ('nfc', 'nfc-100k.txt', 100000), ('draws', 'draws-10k.txt', 10000)]


def main(argv):
    if len(argv) >= 2 and argv[0] == 'check':
        bad = 0
        for kind, name, cases in CORPORA:
            path = os.path.join(argv[1], name)
            with open(path, encoding='utf-8') as f:
                old = f.read().split('\n')
            new = produce(kind, cases, 1)
            # The first line names the Python version; the digests must not change.
            if old[1:] != new[1:] + ['']:
                print('oracle %s: DRIFT (%s)' % (kind, path))
                bad = 1
            else:
                print('oracle %s: %d cases re-derived, identical (%s)' % (kind, cases, new[0][2:]))
        return bad
    kind = argv[0]
    cases = int(argv[argv.index('--cases') + 1])
    seed = int(argv[argv.index('--seed') + 1])
    sys.stdout.write('\n'.join(produce(kind, cases, seed, '--per-case' in argv)) + '\n')
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
