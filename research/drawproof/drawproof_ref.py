"""Reference implementation of drawproof (crates/drawproof/SPEC.md), in plain Python 3.

Written from SPEC.md alone, with hashlib for SHA-256 and unicodedata for NFC, so that the
Rust engine has an independent implementation to agree with (research/drawproof/oracle.py).

    python3 drawproof_ref.py verify RECORD       re-run a record: prints OK or what differs
    python3 drawproof_ref.py vectors             print SPEC.md's example records

Library use: Roster(text), announcement_text(...), seed(...), run(...), record(...).
"""
import hashlib
import sys
import unicodedata

WHITE = set('\t\n\x0b\x0c\r \x85\xa0     　') | {chr(c) for c in range(0x2000, 0x200B)}
MAX_ENTRIES = 1_000_000
MAX_LINE = 1000


def forbidden(c):
    o = ord(c)
    return o <= 0x08 or 0x0E <= o <= 0x1F or 0x7F <= o <= 0x84 or 0x86 <= o <= 0x9F


def clean(s):
    """SPEC 2.2: NFC, white space runs -> one space, trimmed."""
    if any(forbidden(c) for c in s):
        raise ValueError('control character')
    s = unicodedata.normalize('NFC', s)
    out, run = [], False
    for c in s:
        if c in WHITE:
            run = bool(out)
        else:
            if run:
                out.append(' ')
                run = False
            out.append(c)
    return ''.join(out)


def field(s):
    c = clean(s)
    if not c or len(c.encode()) > MAX_LINE:
        raise ValueError('bad field %r' % s)
    return c


def split_lines(text):
    return text.replace('\r\n', '\n').replace('\r', '\n').split('\n')


def parse_roster(text):
    """SPEC 2.4: entries of a roster or slot list."""
    if text.startswith('﻿'):
        text = text[1:]
    entries = [c for c in (clean(line) for line in split_lines(text)) if c]
    if not entries or len(entries) > MAX_ENTRIES or any(len(e.encode()) > MAX_LINE for e in entries):
        raise ValueError('bad roster')
    return entries


def canonical_list(entries):
    return ''.join(e + '\n' for e in entries)


def sha(b):
    return hashlib.sha256(b).hexdigest()


def list_hash(entries):
    return sha(canonical_list(entries).encode())


def check_secret(s):
    s = s.strip(''.join(WHITE))
    if not (1 <= len(s) <= 256) or any(not (0x21 <= ord(c) <= 0x7E) for c in s):
        raise ValueError('bad secret')
    return s


def canonical_beacon(fmt, value):
    """SPEC 5.2."""
    if fmt == 'numbers':
        if any(forbidden(c) for c in value):
            raise ValueError('control character')
        value = ''.join(chr(ord(c) - 0xFF10 + 0x30) if '０' <= c <= '９' else c for c in value)
        runs, cur = [], ''
        for c in value + ' ':
            if '0' <= c <= '9':
                cur += c
            elif cur:
                runs.append(cur.lstrip('0') or '0')
                cur = ''
        if not runs:
            raise ValueError('no numbers')
        out = ' '.join(runs)
    elif fmt == 'text':
        out = clean(value)
        if not out:
            raise ValueError('empty')
        out = ''.join(c.lower() if 'A' <= c <= 'Z' else c for c in out)
    else:
        raise ValueError('format none takes no value')
    if len(out.encode()) > MAX_LINE:
        raise ValueError('too long')
    return out


def announcement_text(title, notes, kind, params, roster, slots, commitment_hex, beacon_format, beacon):
    """SPEC 3.1. kind: order | pick (params=k) | groups (params=g) | tiers (params=[(size, label)])
    | assign (slots given)."""
    m = len(roster)
    L = ['drawproof: 1', 'title: ' + field(title)]
    L += ['note: ' + field(n) for n in notes]
    L.append('kind: ' + kind)
    if kind == 'pick':
        assert 1 <= params <= m
        L.append('count: %d' % params)
    elif kind == 'groups':
        assert 2 <= params <= m
        L.append('groups: %d' % params)
    elif kind == 'tiers':
        assert params and all(s >= 1 for s, _ in params) and sum(s for s, _ in params) <= m
        L += ['tier: %d %s' % (s, field(lab)) for s, lab in params]
    L.append('roster-count: %d' % m)
    L.append('roster-sha256: ' + list_hash(roster))
    if kind == 'assign':
        L.append('slots-count: %d' % len(slots))
        L.append('slots-sha256: ' + list_hash(slots))
    L.append('commitment: ' + commitment_hex)
    L.append('beacon-format: ' + beacon_format)
    if beacon_format != 'none':
        L.append('beacon: ' + field(beacon))
    return '\n'.join(L) + '\n'


def seed(announcement_sha256_hex, secret, beacon_value):
    """SPEC 4.2."""
    msg = 'drawproof-seed-v1\n%s\n%s\n%s\n' % (announcement_sha256_hex, secret, beacon_value)
    return hashlib.sha256(msg.encode()).digest()


class Stream:
    """SPEC 6.1 and 6.2."""

    def __init__(self, seed_bytes):
        self.seed = seed_bytes
        self.c = 0

    def next(self):
        h = hashlib.sha256(self.seed + self.c.to_bytes(8, 'big')).digest()
        self.c += 1
        return int.from_bytes(h[:8], 'big')

    def uniform(self, n):
        limit = (1 << 64) - (1 << 64) % n
        while True:
            x = self.next()
            if x < limit:
                return x % n


def shuffle_prefix(n, length, stream):
    """SPEC 6.3."""
    a = list(range(n))
    for i in range(min(length, n - 1)):
        j = i + stream.uniform(n - i)
        a[i], a[j] = a[j], a[i]
    return a[:length]


def run(kind, params, m, n_slots, seed_bytes):
    """SPEC 7. Returns result lines as data: ('ranked', [i]) | ('groups', [(header, [i])]) |
    ('assign', pairs, waitlist, by_draw)."""
    s = Stream(seed_bytes)
    if kind == 'order':
        return ('ranked', shuffle_prefix(m, m, s))
    if kind == 'pick':
        return ('ranked', shuffle_prefix(m, params, s))
    if kind == 'tiers':
        p = shuffle_prefix(m, sum(sz for sz, _ in params), s)
        out, at = [], 0
        for t, (sz, lab) in enumerate(params):
            out.append(('tier %d: %s' % (t + 1, field(lab)), p[at:at + sz]))
            at += sz
        return ('groups', out)
    if kind == 'groups':
        p = shuffle_prefix(m, m, s)
        q, r = divmod(m, params)
        out, at = [], 0
        for g in range(params):
            sz = q + (1 if g < r else 0)
            out.append(('group %d' % (g + 1), p[at:at + sz]))
            at += sz
        return ('groups', out)
    if kind == 'assign':
        if n_slots >= m:
            p = shuffle_prefix(n_slots, m, s)
            return ('assign', [(i, p[i]) for i in range(m)], [], False)
        p = shuffle_prefix(m, m, s)
        return ('assign', [(p[r], r) for r in range(n_slots)], p[n_slots:], True)
    raise ValueError(kind)


def result_text(outcome, roster, slots):
    """SPEC 8.2."""
    who = lambda i: '#%d %s' % (i + 1, roster[i])
    L = []
    if outcome[0] == 'ranked':
        L = ['%d. %s' % (r + 1, who(i)) for r, i in enumerate(outcome[1])]
    elif outcome[0] == 'groups':
        for header, members in outcome[1]:
            L.append(header)
            L += ['%d. %s' % (r + 1, who(i)) for r, i in enumerate(members)]
    else:
        _, pairs, wait, by_draw = outcome
        for r, (i, j) in enumerate(pairs):
            L.append(('%d. ' % (r + 1) if by_draw else '') + '%s -> @%d %s' % (who(i), j + 1, slots[j]))
        L += ['%d. %s -> waitlist %d' % (len(pairs) + w + 1, who(i), w + 1) for w, i in enumerate(wait)]
    return ''.join(l + '\n' for l in L)


def make_record(title, notes, kind, params, roster_text, slots_text, secret, beacon_format, beacon, beacon_value):
    """Everything from raw inputs to the record text (SPEC 8.1)."""
    roster = parse_roster(roster_text)
    slots = parse_roster(slots_text) if kind == 'assign' else None
    secret = check_secret(secret)
    ann = announcement_text(title, notes, kind, params, roster, slots, sha(secret.encode()), beacon_format, beacon)
    ah = sha(ann.encode())
    bv = canonical_beacon(beacon_format, beacon_value) if beacon_format != 'none' else ''
    sd = seed(ah, secret, bv)
    out = run(kind, params, len(roster), len(slots) if slots else 0, sd)
    rec = 'drawproof record 1\n== announcement ==\n' + ann + '== roster ==\n' + canonical_list(roster)
    if slots is not None:
        rec += '== slots ==\n' + canonical_list(slots)
    rec += '== reveal ==\nannouncement-sha256: %s\nsecret: %s\n' % (ah, secret)
    if beacon_format != 'none':
        rec += 'beacon-value: %s\n' % bv
    rec += 'seed: %s\n== result ==\n' % sd.hex()
    rec += result_text(out, roster, slots)
    return rec


def verify(record):
    """Re-runs a canonical record (no repair): returns (ok, message)."""
    lines = record.split('\n')
    if lines[-1] != '' or lines[:2] != ['drawproof record 1', '== announcement ==']:
        return False, 'not a drawproof record 1'
    lines = lines[:-1]
    i = lines.index('== roster ==')
    ann = lines[2:i]
    kv = [l.split(': ', 1) for l in ann]
    get = lambda k: [v for kk, v in kv if kk == k]
    m = int(get('roster-count')[0])
    roster = lines[i + 1:i + 1 + m]
    at = i + 1 + m
    kind = get('kind')[0]
    slots = None
    if kind == 'assign':
        n = int(get('slots-count')[0])
        assert lines[at] == '== slots =='
        slots = lines[at + 1:at + 1 + n]
        at += 1 + n
    assert lines[at] == '== reveal =='
    rv = dict(l.split(': ', 1) for l in lines[at + 1:lines.index('== result ==', at)])
    result = ''.join(l + '\n' for l in lines[lines.index('== result ==', at) + 1:])
    ann_text = ''.join(l + '\n' for l in ann)
    ah = sha(ann_text.encode())
    checks = [
        ('announcement-hash', ah == rv['announcement-sha256']),
        ('roster-hash', list_hash(roster) == get('roster-sha256')[0]),
        ('commitment', sha(rv['secret'].encode()) == get('commitment')[0]),
    ]
    if slots is not None:
        checks.append(('slots-hash', list_hash(slots) == get('slots-sha256')[0]))
    bf = get('beacon-format')[0]
    bv = rv.get('beacon-value', '')
    if bf != 'none':
        checks.append(('beacon-value', canonical_beacon(bf, bv) == bv))
    sd = seed(ah, rv['secret'], bv)
    checks.append(('seed', sd.hex() == rv['seed']))
    params = None
    if kind == 'pick':
        params = int(get('count')[0])
    elif kind == 'groups':
        params = int(get('groups')[0])
    elif kind == 'tiers':
        params = [(int(v.split(' ', 1)[0]), v.split(' ', 1)[1]) for v in get('tier')]
    out = run(kind, params, m, len(slots) if slots else 0, sd)
    checks.append(('result', result_text(out, roster, slots) == result))
    bad = [c for c, ok in checks if not ok]
    return (not bad), ('OK' if not bad else 'FAILED: ' + ', '.join(bad))


if __name__ == '__main__':
    if len(sys.argv) == 3 and sys.argv[1] == 'verify':
        with open(sys.argv[2], encoding='utf-8', newline='') as f:
            ok, msg = verify(f.read())
        print(msg)
        sys.exit(0 if ok else 1)
    if len(sys.argv) == 2 and sys.argv[1] == 'vectors':
        import vectors
        for name, rec in vectors.records():
            print('#', name)
            sys.stdout.write(rec)
        sys.exit(0)
    sys.stderr.write(__doc__)
    sys.exit(2)
