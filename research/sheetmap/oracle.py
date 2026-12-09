#!/usr/bin/env python3
"""Second implementation of sheetmap's value normalizers, written from the rules in
crates/sheetmap/README.md (regular expressions instead of hand scanners), and the
generator of the corpus the Rust tests compare against.

    python3 -I research/sheetmap/oracle.py [OUTDIR]

writes OUTDIR/oracle-cases.jsonl (one case per line: ["phone","hyphen",input,expected],
expected null when the value is refused) and OUTDIR/oracle-digests.jsonl (FNV-1a 64 of
"input\\toutput\\n" over whole enumerated spaces, so millions of inputs are compared
without committing them). OUTDIR defaults to crates/sheetmap/tests/data. Standard
library only; deterministic (random.Random with a fixed seed).
"""
import json
import os
import random
import re
import sys

# ---------------------------------------------------------------- shared

def ascii_char(c):
    o = ord(c)
    if 0xFF10 <= o <= 0xFF19:
        return chr(ord('0') + o - 0xFF10)
    if c in '－−﹣' or 0x2010 <= o <= 0x2015:
        return '-'
    m = {'＋': '+', '（': '(', '）': ')', '．': '.', '，': ','}
    if c in m:
        return m[c]
    if c in ' 　 ' or 0x2002 <= o <= 0x200A:
        return ' '
    return c


def to_ascii(s):
    return ''.join(ascii_char(c) for c in s)


FLOAT_ZERO = re.compile(r'([0-9]+)\.0+')

# ---------------------------------------------------------------- phone

PHONE_RULES = [
    (r'02[2-9][0-9]{6}', 2, 3),
    (r'02[2-9][0-9]{7}', 2, 4),
    (r'010[0-9]{8}', 3, 4),
    (r'01[16-9][0-9]{7}', 3, 3),
    (r'01[16-9][0-9]{8}', 3, 4),
    (r'050[2-8][0-9]{7}', 4, 3),
    (r'050[2-8][0-9]{8}', 4, 4),
    (r'0(?:3[1-3]|4[1-4]|5[1-5]|6[1-4])[2-9][0-9]{6}', 3, 3),
    (r'0(?:3[1-3]|4[1-4]|5[1-5]|6[1-4])[2-9][0-9]{7}', 3, 4),
    (r'070[0-9]{8}', 3, 4),
    (r'080[0-9]{7}', 3, 3),
    (r'080[0-9]{8}', 3, 4),
    (r'1[568][0-9]{6}', 4, 0),
]
PHONE_RULES = [(re.compile(r), a, m) for r, a, m in PHONE_RULES]
PHONE_CHARS = re.compile(r'[ \-.()\t]*\+?[0-9 \-.()\t]*')


def phone(v, style):
    t = v.strip()
    if not t:
        return ''
    m = FLOAT_ZERO.fullmatch(t)
    if m:
        t = m.group(1)
    t = to_ascii(t)
    if not PHONE_CHARS.fullmatch(t):
        return None
    plus = '+' in t
    sep = any(c in ' -.()\t' for c in t)
    d = re.sub(r'[^0-9]', '', t)
    if len(d) > 16:
        return None
    nat = None
    if plus:
        if not d.startswith('82'):
            return None
        nat = d[2:]
    elif d.startswith('0082'):
        nat = d[4:]
    elif d.startswith('82') and len(d) >= 10:
        nat = d[2:]
    if nat is not None:
        nat = nat.lstrip('0')
        if not nat:
            return None
        d = '0' + nat
    elif not d.startswith('0'):
        mobile = re.fullmatch(r'1[016-9][0-9]{8}|1[16-9][0-9]{7}', d)
        landline = not sep and re.fullmatch(
            r'2[0-9]{7,8}|(?:3[1-3]|4[1-4]|5[1-5]|6[1-4]|70|80)[0-9]{7,8}|50[2-8][0-9]{7,8}', d)
        if mobile or landline:
            d = '0' + d
    for rx, a, mid in PHONE_RULES:
        if rx.fullmatch(d):
            if style == 'digits':
                return d
            if mid == 0:
                return d[:a] + '-' + d[a:]
            return d[:a] + '-' + d[a:a + mid] + '-' + d[a + mid:]
    return None

# ---------------------------------------------------------------- zip5


def zip5(v):
    t = v.strip()
    if not t:
        return ''
    t = to_ascii(t)
    m = FLOAT_ZERO.fullmatch(t)
    if m:
        t = m.group(1)
    if not re.fullmatch(r'[0-9]+', t):
        return None
    if len(t) == 5:
        z = t
    elif len(t) == 4:
        z = '0' + t
    else:
        return None
    return z if 1 <= int(z[:2]) <= 63 else None

# ---------------------------------------------------------------- number


def number(v):
    if not v.strip():
        return ''
    t = ''.join(c for c in to_ascii(v) if c not in ', \t원₩￦')
    m = re.fullmatch(r'([+-]?)([0-9]*)(?:\.([0-9]+))?', t)
    if not m or (m.group(2) == '' and m.group(3) is None):
        return None
    neg = m.group(1) == '-'
    i = m.group(2).lstrip('0') or '0'
    f = (m.group(3) or '').rstrip('0')
    s = i + ('.' + f if f else '')
    return '-' + s if neg and s != '0' else s

# ---------------------------------------------------------------- date

TOKENS = [('YYYY', 'Y4'), ('YY', 'Y2'), ('MM', 'MoP'), ('M', 'Mo'), ('DD', 'DP'), ('D', 'D'),
          ('hh', 'H'), ('mm', 'Mi'), ('ss', 'S')]


def pattern(p):
    out, lit, i, seen_hour = [], '', 0, False
    while i < len(p):
        for s, t in TOKENS:
            if p.startswith(s, i):
                if lit:
                    out.append(('L', lit))
                    lit = ''
                if t == 'MoP' and seen_hour:
                    t = 'Mi'
                if t == 'H':
                    seen_hour = True
                out.append(('T', t))
                i += len(s)
                break
        else:
            lit += p[i]
            i += 1
    if lit:
        out.append(('L', lit))
    return out


_rx_cache = {}


def compile_pattern(p):
    if p in _rx_cache:
        return _rx_cache[p]
    items = pattern(p)
    rx, names = '[^0-9]*', []
    for k, (kind, t) in enumerate(items):
        if kind == 'L':
            rx += '[^0-9]+' if 0 < k < len(items) - 1 else '[^0-9]*'
            continue
        adjacent = (k + 1 < len(items) and items[k + 1][0] == 'T') or (k > 0 and items[k - 1][0] == 'T')
        width = {'Y4': '{4}', 'Y2': '{2}'}.get(t, '{2}' if adjacent else '{1,2}')
        rx += '([0-9]' + width + ')'
        names.append(t)
        if t == 'S':
            rx += '(?:[.,][0-9]+)?'
    rx += '[^0-9]*'
    _rx_cache[p] = (re.compile(rx), names)
    return _rx_cache[p]


def days_in(y, m):
    if m in (1, 3, 5, 7, 8, 10, 12):
        return 31
    if m in (4, 6, 9, 11):
        return 30
    if m == 2:
        return 29 if (y % 4 == 0 and y % 100 != 0) or y % 400 == 0 else 28
    return 0


def parse_with(v, p):
    rx, names = compile_pattern(p)
    m = rx.fullmatch(v)
    if not m:
        return None
    f = [0, 1, 1, 0, 0, 0]
    have_y = have_h = False
    for t, g in zip(names, m.groups()):
        n = int(g)
        if t == 'Y4':
            f[0], have_y = n, True
        elif t == 'Y2':
            f[0], have_y = (2000 + n if n < 70 else 1900 + n), True
        elif t in ('Mo', 'MoP'):
            f[1] = n
        elif t in ('D', 'DP'):
            f[2] = n
        elif t == 'H':
            f[3], have_h = n, True
        elif t == 'Mi':
            f[4] = n
        else:
            f[5] = n
    if not have_y:
        return None
    if not (f[0] >= 1 and 1 <= f[1] <= 12 and 1 <= f[2] <= days_in(f[0], f[1])
            and f[3] < 24 and f[4] < 60 and f[5] < 60):
        return None
    return f, have_h


EPOCH_ORDINAL = 693594  # datetime.date(1899, 12, 30).toordinal()


def from_ordinal(n):
    # proleptic Gregorian, without the datetime module so this stays a second derivation
    n -= 1
    n400, n = divmod(n, 146097)
    n100, n = divmod(n, 36524)
    n4, n = divmod(n, 1461)
    n1, n = divmod(n, 365)
    year = n400 * 400 + n100 * 100 + n4 * 4 + n1 + 1
    if n1 == 4 or n100 == 4:
        return year - 1, 12, 31
    m = 1
    while n >= days_in(year, m):
        n -= days_in(year, m)
        m += 1
    return year, m, n + 1


def excel_serial(t):
    m = re.fullmatch(r'([0-9]{5})(?:\.([0-9]+))?', t)
    if not m or int(m.group(1)) < 10000:
        return None
    days, frac = int(m.group(1)), (m.group(2) or '')[:12]
    secs = 0
    if frac:
        num, den = int(frac), 10 ** len(frac)
        secs = (num * 86400 * 2 + den) // (den * 2)
    if secs >= 86400:
        days, secs = days + 1, 0
    y, mo, d = from_ordinal(EPOCH_ORDINAL + days)
    return [y, mo, d, secs // 3600, secs // 60 % 60, secs % 60]


def drop_zone(t):
    if t[-1:] in ('Z', 'z') and re.search(r'[0-9]$', t[:-1]) and ':' in t[:-1]:
        return t[:-1]
    m = re.search(r'[+-](?:[0-9]{2}:[0-9]{2}|[0-9]{4})$', t)
    if m:
        head = t[:m.start()]
        if ':' in head and re.search(r'[0-9]$', head):
            return head
    return t


DEFAULTS = ['YYYY-MM-DD hh:mm:ss', 'YYYY-MM-DD hh:mm', 'YYYY-MM-DD', 'YYYYMMDDhhmmss', 'YYYYMMDD', 'YY-MM-DD']


def date(v, frm, to):
    t = v.strip()
    if not t:
        return ''
    t = drop_zone(to_ascii(t))
    low = t.lower()
    pm = '오후' in t or 'pm' in low or 'p.m.' in low
    am = '오전' in t or 'am' in low or 'a.m.' in low
    found = None
    for p in (frm or DEFAULTS):
        found = parse_with(t, p)
        if found:
            break
    if found is None and not frm:
        s = excel_serial(t)
        found = (s, False) if s else None
    if found is None:
        return None
    f, have_h = found
    if have_h and (am or pm):
        h = f[3]
        if am and pm:
            return None
        if h >= 13:
            return None
        if am and h == 12:
            f[3] = 0
        elif pm and h == 0:
            return None
        elif pm and h < 12:
            f[3] = h + 12
    out = ''
    for kind, t in pattern(to):
        if kind == 'L':
            out += t
        else:
            out += {'Y4': '%04d' % f[0], 'Y2': '%02d' % (f[0] % 100), 'MoP': '%02d' % f[1], 'Mo': str(f[1]),
                    'DP': '%02d' % f[2], 'D': str(f[2]), 'H': '%02d' % f[3], 'Mi': '%02d' % f[4],
                    'S': '%02d' % f[5]}[t]
    return out

# ---------------------------------------------------------------- digests


def fnv(lines):
    h = 0xcbf29ce484222325
    n = 0
    for inp, out in lines:
        for b in (inp + '\t' + ('!' if out is None else out) + '\n').encode():
            h ^= b
            h = (h * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
        n += 1
    return n, '%016x' % h

# The enumerations below are mirrored in crates/sheetmap/tests/oracle.rs.

FILLER = '2345678901234'


def phone_space(spell):
    for n in range(7, 14):
        for p in range(100000):
            d = '%05d' % p + FILLER[:n - 5]
            yield spell(d)


def spell_plain(d):
    return d


def spell_hyphen(d):
    return d[:3] + '-' + d[3:-4] + '-' + d[-4:]


def spell_plus(d):
    return '+82 ' + d


def zip_space():
    for n in range(1, 7):
        for k in range(10 ** n):
            yield '%0*d' % (n, k)
    for k in range(100000):
        yield '%d.0' % k


NUM_ALPHABET = ['0', '1', '9', '-', '+', '.', ',', ' ', '원', 'a']


def number_space():
    def rec(prefix, left):
        yield prefix
        if left:
            for c in NUM_ALPHABET:
                yield from rec(prefix + c, left - 1)
    yield from rec('', 5)


def date_space(spell):
    for y in range(1900, 2101):
        for m in range(0, 14):
            for d in range(0, 33):
                yield spell(y, m, d)


DATE_SPELLINGS = [
    ('dash', lambda y, m, d: '%04d-%02d-%02d' % (y, m, d)),
    ('dot', lambda y, m, d: '%d.%d.%d' % (y, m, d)),
    ('compact', lambda y, m, d: '%04d%02d%02d' % (y, m, d)),
    ('short', lambda y, m, d: '%02d.%02d.%02d' % (y % 100, m, d)),
    ('korean', lambda y, m, d: '%d년 %d월 %d일' % (y, m, d)),
]


def serial_space():
    for k in range(9990, 100010):
        yield str(k)
    for k in range(9990, 100010, 7):
        yield '%d.%d' % (k, k % 1000)


def clock_space():
    for h in range(0, 25):
        for mi in range(0, 61, 1):
            for mark in ('', '오전 ', '오후 ', 'AM ', 'PM '):
                yield '2026-12-09 %s%d:%02d' % (mark, h, mi)


def digests():
    out = []
    for name, spell in (('plain', spell_plain), ('hyphen', spell_hyphen), ('plus', spell_plus)):
        n, h = fnv((s, phone(s, 'hyphen')) for s in phone_space(spell))
        out.append(['digest', 'phone-' + name, n, h])
    n, h = fnv((s, zip5(s)) for s in zip_space())
    out.append(['digest', 'zip5', n, h])
    n, h = fnv((s, number(s)) for s in number_space())
    out.append(['digest', 'number', n, h])
    for name, spell in DATE_SPELLINGS:
        n, h = fnv((s, date(s, [], 'YYYY-MM-DD')) for s in date_space(spell))
        out.append(['digest', 'date-' + name, n, h])
    n, h = fnv((s, date(s, [], 'YYYY-MM-DD hh:mm:ss')) for s in serial_space())
    out.append(['digest', 'date-serial', n, h])
    n, h = fnv((s, date(s, [], 'YYYY-MM-DD hh:mm')) for s in clock_space())
    out.append(['digest', 'date-clock', n, h])
    return out

# ---------------------------------------------------------------- sampled cases


def phone_cases(rnd):
    def digits(k):
        return ''.join(rnd.choice('0123456789') for _ in range(k))

    def local(k):
        return rnd.choice('23456789') + digits(k - 1)

    shapes = []  # (prefix, middle length, last length)
    shapes += [('02', 3, 4), ('02', 4, 4), ('010', 4, 4)]
    shapes += [(p, m, 4) for p in ('011', '016', '017', '018', '019') for m in (3, 4)]
    shapes += [('0%d' % a, m, 4) for a in (31, 32, 33, 41, 42, 43, 44, 51, 52, 53, 54, 55, 61, 62, 63, 64) for m in (3, 4)]
    shapes += [('070', 4, 4), ('080', 3, 4), ('080', 4, 4)]
    shapes += [('050%d' % k, m, 4) for k in range(2, 9) for m in (3, 4)]
    cases = []
    for pre, mid, last in shapes:
        for _ in range(6):
            a = local(mid) if pre.startswith('0') and pre[1] in '23456' else digits(mid)
            b = digits(last)
            nat = pre + a + b
            hy = '%s-%s-%s' % (pre, a, b)
            intl = pre[1:]
            spellings = [nat, hy, '%s %s %s' % (pre, a, b), '%s.%s.%s' % (pre, a, b),
                         '(%s) %s-%s' % (pre, a, b), '%s)%s-%s' % (pre, a, b),
                         '+82 %s-%s-%s' % (intl, a, b), '+82-%s-%s-%s' % (intl, a, b),
                         '+82 (0)%s %s %s' % (intl, a, b), '82%s%s%s' % (intl, a, b),
                         '0082-%s-%s-%s' % (intl, a, b), ' %s ' % hy, hy.replace('-', '–'),
                         to_fullwidth(hy), hy.replace('-', ' '), nat[1:], nat[1:] + '.0',
                         '%s-%s-%s' % (pre[1:], a, b)]
            for s in spellings:
                for style in ('hyphen', 'digits'):
                    cases.append(['phone', style, s, phone(s, style)])
    for pre in ('15', '16', '18'):
        for _ in range(6):
            n = pre + digits(6)
            for s in (n, n[:4] + '-' + n[4:], n[:4] + ' ' + n[4:]):
                cases.append(['phone', 'hyphen', s, phone(s, 'hyphen')])
    bad = ['010-1234-567', '010-1234-56789', '02-012-3456', '02-123-456', '031-123-4567', '099-123-4567',
           '012-345-6789', '0501-234-5678', '0509-234-5678', '060-123-4567', '1234-5678', '1700-1234',
           '+1 555 123 4567', '+82', '+', '010-1234-5678 / 02-312-3456', '010 1234 5678 내선 2', '없음',
           '-', '010-12a4-5678', '++82 10 1234 5678', '82 10', '0', '00000000000', '0101234567890123',
           '1'*17, '010-1234-5678.', '01012345678.5', '.0']
    for s in bad:
        for style in ('hyphen', 'digits'):
            cases.append(['phone', style, s, phone(s, style)])
    for _ in range(3000):
        n = rnd.randrange(5, 15)
        s = digits(n)
        if rnd.random() < 0.3:
            k = rnd.randrange(1, n)
            s = s[:k] + rnd.choice(['-', ' ', '.', ')', '+']) + s[k:]
        cases.append(['phone', 'hyphen', s, phone(s, 'hyphen')])
    return cases


def to_fullwidth(s):
    return ''.join(chr(0xFF10 + int(c)) if c.isdigit() else ('－' if c == '-' else c) for c in s)


def zip_cases(rnd):
    cases = []
    for _ in range(400):
        k = rnd.randrange(0, 100000)
        for s in ('%05d' % k, str(k), '%d.0' % k, ' %05d ' % k, to_fullwidth('%05d' % k)):
            cases.append(['zip5', '', s, zip5(s)])
    for s in ['135-080', '135080', '06236-', '0623', '1', '', '  ', '6236.5', '06 236', '우06236', '63999',
              '64000', '00999', '01000']:
        cases.append(['zip5', '', s, zip5(s)])
    return cases


def number_cases(rnd):
    fixed = ['1,200원', '₩ 12,500', '￦3,000', '-0.50', '+5', '007', '.5', '5.', '-', '+', '1.2.3', '1e3', '１,２００',
             '1 200', '−3', '0.000', '-0', '12,345,678.90', '두 개', '3개', '', ' ', '0x10', '1,200 원 ']
    cases = [['number', '', s, number(s)] for s in fixed]
    for _ in range(1500):
        s = ''.join(rnd.choice('0123456789,.-+ 원') for _ in range(rnd.randrange(1, 9)))
        cases.append(['number', '', s, number(s)])
    return cases


def date_cases(rnd):
    cases = []
    tos = ['YYYY-MM-DD', 'YYYYMMDD', 'YYYY.M.D', 'YY/MM/DD', 'YYYY년 M월 D일', 'YYYY-MM-DD hh:mm:ss', 'MM/DD/YYYY']
    for _ in range(800):
        y = rnd.randrange(1950, 2100)
        m = rnd.randrange(1, 13)
        d = rnd.randrange(1, days_in(y, m) + 1)
        h, mi, s = rnd.randrange(24), rnd.randrange(60), rnd.randrange(60)
        h12 = h % 12 or 12
        ampm = '오전' if h < 12 else '오후'
        spellings = [
            ([], '%04d-%02d-%02d' % (y, m, d)), ([], '%d.%d.%d' % (y, m, d)), ([], '%d. %d. %d.' % (y, m, d)),
            ([], '%04d/%02d/%02d %02d:%02d:%02d' % (y, m, d, h, mi, s)),
            ([], '%04d-%02d-%02dT%02d:%02d:%02d.%03dZ' % (y, m, d, h, mi, s, rnd.randrange(1000))),
            ([], '%04d-%02d-%02dT%02d:%02d:%02d+09:00' % (y, m, d, h, mi, s)),
            ([], '%d년 %d월 %d일 %s %d:%02d' % (y, m, d, ampm, h12, mi)),
            ([], '%04d-%02d-%02d %d:%02d %s' % (y, m, d, h12, mi, 'AM' if h < 12 else 'PM')),
            ([], '%04d%02d%02d' % (y, m, d)), ([], '%04d%02d%02d%02d%02d%02d' % (y, m, d, h, mi, s)),
            ([], '%02d.%02d.%02d' % (y % 100, m, d)), ([], '%04d-%02d-%02d(수)' % (y, m, d)),
            (['MM/DD/YYYY'], '%02d/%02d/%04d' % (m, d, y)), (['M/D/YYYY'], '%d/%d/%d' % (m, d, y)),
            (['DD.MM.YYYY'], '%02d.%02d.%04d' % (d, m, y)), (['YYMMDD'], '%02d%02d%02d' % (y % 100, m, d)),
            (['YYYY년 M월 D일'], '%d년 %d월 %d일' % (y, m, d)), (['M/D/YY hh:mm'], '%d/%d/%02d %d:%02d' % (m, d, y % 100, h, mi)),
            (['DD.MM.YYYY', 'YYYY-MM-DD'], '%04d-%02d-%02d' % (y, m, d)),
        ]
        for frm, v in spellings:
            to = rnd.choice(tos)
            cases.append(['date', json.dumps([frm, to], ensure_ascii=False), v, date(v, frm, to)])
    bad = ['2026-02-29', '2026-13-01', '2026-00-10', '2026-12-32', '12/09/2026', '2026', '2026129', '20261309',
           '2026-12-09 24:00', '2026-12-09 오후 13:00', '2026-12-09 오전 오후 1:00', '2026-12-09 오후 0:30',
           '어제', '', '9999', '46000.', '100000', '09999', '2026-12-09 14:05:00+0900', '2026-12-09T14:05Z',
           '0000-01-01', '1900-02-29', '2000-02-29', '2100-02-29', '60', '46000.99999999', '46000.999999999999']
    for v in bad:
        for to in ('YYYY-MM-DD', 'YYYY-MM-DD hh:mm:ss'):
            cases.append(['date', json.dumps([[], to], ensure_ascii=False), v, date(v, [], to)])
    return cases


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, '..', '..', 'crates', 'sheetmap', 'tests', 'data')
    os.makedirs(out, exist_ok=True)
    rnd = random.Random(20261209)
    cases = phone_cases(rnd) + zip_cases(rnd) + number_cases(rnd) + date_cases(rnd)
    with open(os.path.join(out, 'oracle-cases.jsonl'), 'w', encoding='utf-8', newline='\n') as f:
        for c in cases:
            f.write(json.dumps(c, ensure_ascii=False) + '\n')
    ds = digests()
    with open(os.path.join(out, 'oracle-digests.jsonl'), 'w', encoding='utf-8', newline='\n') as f:
        for d in ds:
            f.write(json.dumps(d, ensure_ascii=False) + '\n')
    print('oracle: %d sampled cases, %d digests over %d enumerated inputs' % (len(cases), len(ds), sum(d[2] for d in ds)),
          file=sys.stderr)


if __name__ == '__main__':
    main()
