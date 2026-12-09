"""Generate the k8squantity differential corpora (inputs only).

    python3 -I gen_corpus.py OUT_DIR

Writes, one escaped record per line (see oracle/main.go for the escaping):
  random-r4.txt     round-4 probe corpus, regenerated from its seed (2,081)
  exhaustive4.txt   every string of length 1..4 over an 18-symbol alphabet
  boundary.txt      hand-built edge cases: precision/overflow/int32 limits,
                    nano rounding, cache conditions, suffix table edges
  fuzz.txt          structured random quantities (seeded)
  pairs.tsv         "a<TAB>b" for Cmp/Add/Sub
  mul.tsv           "a<TAB>y" for Mul
  json.txt          raw JSON tokens for UnmarshalJSON
Labels come from the Go oracle (label.py), never from the Rust crate.

    python3 -I gen_corpus.py --fresh SEED N OUT_FILE

writes N fresh structured-fuzz quantities and N/4 pairs from a seed that is
not in the checked-in corpus (verify-full).
"""
import itertools
import random
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 and sys.argv[1] != '--fresh' else None


def esc(s):
    out = []
    for b in s.encode('utf-8') if isinstance(s, str) else s:
        if b == 0x5C:
            out.append('\\\\')
        elif 0x20 <= b <= 0x7E:
            out.append(chr(b))
        else:
            out.append('\\x%02x' % b)
    return ''.join(out)


def write(name, items):
    with open(f'{OUT}/{name}', 'w') as f:
        for it in items:
            f.write(it + '\n')
    print(f'{name}: {len(items)}')



# ---------------------------------------------------------------- oracle feasibility
# apimachinery's inf.Dec path costs time proportional to the size of the
# power of ten it materializes (quadratically in String()). Records that
# would need more than these limits are kept out of the oracle-labeled
# corpora; crates/k8squantity/tests/beyond_oracle.rs covers them with
# hand-derived expectations. This mirrors ParseQuantity's fast-path test.
MAX_UP_SHIFT = 20000      # unscaled * 10^shift (String() is quadratic in it)
MAX_DOWN_SHIFT = 10 ** 6  # unscaled / 10^shift
MAX_PAIR_SCALE = 1000     # Cmp/Add/Sub align scales by 10^|difference|


def i32(x):
    x &= 0xFFFFFFFF
    return x - (1 << 32) if x >= 1 << 31 else x


def _split(b):
    """parseQuantityString on bytes: (value, num, denom, suffix) or None."""
    pos, end = 0, len(b)
    if pos < end and b[0:1] in (b'-', b'+'):
        pos += 1
    i = pos
    while True:
        if i >= end:
            return b'0', b'0', b'', b''
        if b[i:i + 1] == b'0':
            pos += 1
            i += 1
        else:
            break
    i = pos
    while True:
        if i >= end:
            return b[:end], b[pos:end], b'', b''
        if b[i:i + 1].isdigit():
            i += 1
        else:
            num, pos = b[pos:i], i
            break
    num = num or b'0'
    denom = b''
    if pos < end and b[pos:pos + 1] == b'.':
        pos += 1
        i = pos
        while True:
            if i >= end:
                return b[:end], num, b[pos:end], b''
            if b[i:i + 1].isdigit():
                i += 1
            else:
                denom, pos = b[pos:i], i
                break
    value, start, i = b[:pos], pos, pos
    while i < end and b[i:i + 1] in [bytes([c]) for c in b'eEinumkKMGTP']:
        i += 1
    if i >= end:
        return value, num, denom, b[start:end]
    pos = i
    if b[pos:pos + 1] in (b'-', b'+'):
        pos += 1
    i = pos
    while i < end and b[i:i + 1].isdigit():
        i += 1
    return (value, num, denom, b[start:end]) if i >= end else None


def _interpret(suf):
    table = {b'': 0, b'n': -9, b'u': -6, b'm': -3, b'k': 3, b'M': 6, b'G': 9, b'T': 12, b'P': 15, b'E': 18}
    if suf in table:
        return 10, table[suf]
    binary = {b'Ki': 10, b'Mi': 20, b'Gi': 30, b'Ti': 40, b'Pi': 50, b'Ei': 60}
    if suf in binary:
        return 2, binary[suf]
    if len(suf) > 1 and suf[0:1] in (b'e', b'E'):
        t = suf[1:]
        d = t[1:] if t[0:1] in (b'+', b'-') else t
        if d and d.isdigit():
            v = int(t)
            if -(1 << 63) <= v < (1 << 63):
                return 10, i32(v)
    return None


def internal_scale(q):
    """None if the oracle cannot finish q, else |scale| of its representation."""
    b = q.encode('utf-8') if isinstance(q, str) else q
    if not b or b == b'0':
        return 0
    sp = _split(b)
    if sp is None:
        return 0
    value, num, denom, suf = sp
    it = _interpret(suf)
    if it is None:
        return 0
    base, exp = it
    if base == 10:
        scale, precision = exp, i32(18 - (len(num) + len(denom)))
    else:
        scale = 0
        precision = 15 - len(num) - (3 * exp) // 10 - 1 if not denom else -1
    if precision >= 0:
        scale = i32(scale - len(denom))
        if scale >= -9:
            v = int(num + denom) * ((1 << exp) if base == 2 else 1)
            if v < (1 << 63):
                if v == 0 and scale > 10 ** 7:
                    return None  # Value() loops `scale` times on 0
                return abs(scale)
    digits = value.lstrip(b'+-').replace(b'.', b'')
    if not digits:
        return 0  # ErrNumeric
    s0 = len(value.split(b'.', 1)[1]) if b'.' in value else 0
    scale1 = i32(s0 - exp) if base == 10 else s0
    if digits.strip(b'0'):
        shift = i32(9 - scale1)
        if shift == -(1 << 31):
            return 0  # Go panics (index out of range) at once
        if shift > MAX_UP_SHIFT or -shift > MAX_DOWN_SHIFT:
            return None
        return 9
    if scale1 > MAX_DOWN_SHIFT:
        return None  # Value() of this zero divides by 10^scale
    return abs(scale1)


def feasible(q):
    return internal_scale(q) is not None


# ---------------------------------------------------------------- round-4 corpus
def random_r4():
    R = random.Random(31)
    SUF = ['', '', 'Ki', 'Mi', 'Gi', 'Ti', 'Pi', 'Ei', 'n', 'u', 'm', 'k', 'M', 'G', 'T', 'P', 'E', 'e3', 'E-2',
           'e+1', 'e0', 'K', 'mi', 'Gb', 'i', 'e']

    def num():
        k = R.random()
        if k < .5:
            s = str(R.choice([0, 1, 2, 5, 10, 100, 128, 250, 512, 1000, 1024, 1500, 999999999, 12345678901234567890]))
        elif k < .8:
            s = f'{R.randint(0, 999)}.{R.choice(["5", "25", "125", "0", "1", "001", "333333333333333333"])}'
        else:
            s = R.choice(['.5', '5.', '0.0001', '00012', '1_000', ' 1', '', '+1', '-1', '1.5.5'])
        if R.random() < .15:
            s = R.choice(['+', '-']) + s
        return s

    return sorted({num() + R.choice(SUF) for _ in range(4000)})


# ---------------------------------------------------------------- exhaustive
ALPHABET = list('015.+-eEikKmMGnuT ')


def exhaustive():
    out = []
    for n in range(1, 5):
        for t in itertools.product(ALPHABET, repeat=n):
            out.append(''.join(t))
    return out


# ---------------------------------------------------------------- boundary
DEC = ['', 'n', 'u', 'm', 'k', 'M', 'G', 'T', 'P', 'E']
BIN = ['Ki', 'Mi', 'Gi', 'Ti', 'Pi', 'Ei']


def boundary():
    s = set()
    # precision boundary of the int64 fast path: 18 vs 19 digits
    for d in range(15, 23):
        for suf in DEC + BIN + ['e0', 'e3', 'e-3', 'e-9', 'e-10']:
            s.add('9' * d + suf)
            s.add('1' + '0' * (d - 1) + suf)
            s.add('1' + '0' * (d - 2) + '1' + suf)
            s.add('0.' + '0' * (d - 1) + '1' + suf)
            s.add('1.' + '5' * d + suf)
            s.add('-' + '9' * d + suf)
    # BinarySI fast-path precision (15 - len - 3k - 1) and int64 overflow
    for k, suf in enumerate(BIN, start=1):
        lim = (1 << 63) >> (10 * k)
        for v in [lim - 1, lim, lim + 1, lim * 2, 7, 8, 9, 1023, 1024, 1025, 4095, 4096]:
            s.add(f'{v}{suf}')
            s.add(f'-{v}{suf}')
            s.add(f'{v}.0{suf}')
            s.add(f'{v}.5{suf}')
        for width in range(10, 17):
            s.add('1' * width + suf)
    # int64 limits
    for v in ['9223372036854775807', '9223372036854775808', '9223372036854775806', '18446744073709551615',
              '18446744073709551616', '170141183460469231731687303715884105727']:
        for suf in ['', 'm', 'n', 'k', 'E', 'Ki', 'Ei', 'e-3', 'e3']:
            s.add(v + suf)
            s.add('-' + v + suf)
    # nano rounding
    for v in ['0.1n', '0.5n', '0.9n', '1.1n', '1.5n', '1.0000000001n', '0.0000000001', '0.0000000015', '1e-10',
              '15e-10', '1.000000000001', '0.000000000999', '999.9999999999u', '0.0001u', '0.0000001m', '1e-18',
              '1e-30', '123456789e-18', '1.000000001', '1.0000000001', '0.000000001']:
        s.add(v)
        s.add('-' + v)
    # suffix table edges (DecimalSI has no suffix above E or below n)
    for v in ['1000E', '999E', '1500E', '1000000E', '0.001E', '1000000000E', '1e21', '1e24', '1000P', '1000000P',
              '12E', '1.5E', '0.5E', '1e18', '1e19', '1e20', '1000e18', '1000Ei', '8Ei', '7.99Ei', '0.5Ei']:
        s.add(v)
        s.add('-' + v)
    # exponent spellings and int32 / int64 limits on the exponent
    for e in ['0', '+0', '-0', '1', '+1', '-1', '00', '01', '9', '-9', '-10', '18', '19', '21', '-21', '30', '-30',
              '2147483647', '2147483648', '4294967295', '4294967296', '4294967297', '-4294967296', '-4294967295',
              '9223372036854775807', '9223372036854775808', '-9223372036854775808', '-9223372036854775809',
              '+2147483647', '6442450944', '8589934592', '00000000000000000000003', '-2147483641', '-2147483640']:
        for m in ['1', '0', '1.5', '15', '1000', '123.456', '-1', '0.5', '.5', '5.']:
            s.add(f'{m}e{e}')
        s.add(f'1E{e}')
    # int32 wrap-around cases that stay on the int64 fast path
    for v in ['1.5e-2147483648', '15e2147483647', '1000e2147483647', '1e2147483645', '100e2147483646',
              '1.5e2147483648', '1.55e-2147483647', '12.3e-2147483646', '0.1e-2147483648', '1e-2147483638',
              '10e2147483646', '1e-2147483639', '1.e-2147483648',
              # inf.Dec path whose rounding shift wraps to MinInt32: Go panics in exp10
              '1000000000000000000e2147483639', '1234567890123456789e2147483639', '9999999999999999999e2147483639',
              '1.0000000000000000000e2147483658', '1Ki0']:
        s.add(v)
        s.add('-' + v)
    # cache (String() echoes input) conditions
    for v in ['+1', '001', '1.500', '1.G', '+3Ki', '03Ki', '8Ki', '9Ki', '1.Ki', '0.5', '-0', '-.5', '.5', '5.',
              '+.5e1', '1.0', '1.00', '1.000', '1.000k', '10', '100', '1000', '1500', '15000', '00', '0.0', '+0',
              '-0.0', '0e5', '0.000', '1e3', '1e-3', '1e0', '+1e3', '010e3', '1.5e3', '15e2', '7Mi', '16Mi',
              '1.25', '0.25', '125m', '1250m', '100m', '1Ki', '1024Ki', '1000Ki', '1025Ki', '0Ki', '0.5Ki',
              '1.5Ki', '1.1Ki', '1023.5Ki', '0.001Ki', '0.0000000001Ki', '-1.5Ki', '-0.5Ki', '.Ki', '-.Ki', '.e-10',
              '.e-9', '+.', '-.', '.', '+', '-', '0', '+e3', '-k', '.m', '1Ki1', '1Kii', '1KiB', '1kB', '1e', 'e',
              'E', '1e+', '1e-', '1ee3', '1eE3', '1E+3', '1e+3', '1Ee', '1Mm', '1mM', 'Ki', '1 ', ' 1', '1\t',
              '1\n', ' 1', '1　', '１', '1٫5', '1_000', '0x10', '1,5', '1.5.5', '1..5', '--1', '+-1',
              '-+1', '1-', '1+', '1e1.5', '∞', 'NaN', 'inf', '1i', '1in', '1nn', '1mu', '1uk']:
        s.add(v)
    # FINDINGS.md reproducers
    s.update(['-1.1Ki', '-1.0000000001', '-0.0000000005', '-2.5Ki', '99103911906000029766Ti', '12000E',
              '-1.5', '1000000E', '0.5Ki', '1.1Ki'])
    return sorted(q for q in s if feasible(q))


# ---------------------------------------------------------------- fuzz
def fuzz(n=20000, seed=20261209):
    R = random.Random(seed)
    sufs = DEC + BIN + ['K', 'mi', 'Gb', 'i', 'e', 'E', 'Ki ', 'ki', 'KI', 'MB', 'Ei2']
    out = set()
    while len(out) < n:
        sign = R.choice(['', '', '', '+', '-'])
        lead = '0' * R.choice([0, 0, 0, 1, 2, 5])
        il = R.choice([0, 1, 1, 2, 3, 3, 4, 6, 9, 12, 15, 17, 18, 19, 20, 25])
        ip = ''.join(R.choice('0123456789') for _ in range(il))
        dot = R.random() < .45
        fl = R.choice([0, 1, 2, 3, 6, 9, 10, 12, 18, 20]) if dot else 0
        fp = ''.join(R.choice('0123456789') for _ in range(fl))
        if R.random() < .3:
            fp = fp.rstrip('123456789') + '0' * R.choice([0, 3])
        num = sign + lead + ip + ('.' if dot else '') + fp
        k = R.random()
        if k < .6:
            suf = R.choice(sufs)
        else:
            e = R.choice([R.randint(-12, 21), R.randint(-40, 40), R.randint(-400, 400)])
            suf = R.choice(['e', 'E']) + R.choice(['', '+' if e >= 0 else '']) + str(e)
        q = num + suf
        if R.random() < .04 and q:
            i = R.randrange(len(q) + 1)
            q = q[:i] + R.choice(' .+-xeEi0_,') + q[i:]
        if q and '\n' not in q and feasible(q):
            out.add(q)
    return sorted(out)


# ---------------------------------------------------------------- pairs, mul, json
def pairs(pool, n=12000, seed=7):
    R = random.Random(seed)
    out = set()
    while len(out) < n:
        out.add(R.choice(pool) + '\t' + R.choice(pool))
    # explicit cases: equal values in different spellings, overflow, int32 wrap
    extra = [('1Gi', '1073741824'), ('1G', '1000M'), ('1k', '1000'), ('1000m', '1'), ('1Ki', '1024'),
             ('9223372036854775807', '1'), ('-9223372036854775807', '-1'), ('8Ei', '1'), ('1e18', '1e18'),
             ('1e2147483647', '1n'), ('1n', '1e2147483647'), ('1e2147483647', '-1n'), ('1.5e-2147483648', '1m'),
             ('0', '1Ki'), ('0', '1e3'), ('0.0', '1Mi'), ('1Ki', '-1Ki'), ('1.5Ki', '-1.5Ki'),
             ('100m', '-100m'), ('5e3', '5k'), ('999999999999999999', '1'), ('999999999999999999', '999999999999999999'),
             ('4611686018427387904', '4611686018427387904'), ('-9223372036854775807', '-2')]
    for a, b in extra:
        out.add(esc(a) + '\t' + esc(b))
    return sorted(out)


def mul(pool, n=4000, seed=11):
    R = random.Random(seed)
    ys = [0, 1, -1, 2, 3, 7, 10, 1000, 1024, 1 << 31, 1 << 62, (1 << 63) - 1, -(1 << 63), 999999999, -1000]
    out = set()
    while len(out) < n:
        y = R.choice(ys) if R.random() < .7 else R.randint(-(1 << 63), (1 << 63) - 1)
        out.add(R.choice(pool) + '\t' + str(y))
    return sorted(out)


def json_tokens():
    toks = ['null', 'NULL', '"null"', '""', '"', '"""', '"1"', '1', '1.5', '-2', '1e3', '"100m"', '100m', '" 1 "',
            '"\t1\n"', '"\u00a01"', '"1\u00a0"', '"\u20001"', '"\u30001\u3000"', '"\u00851"', '"\u20281"',
            '"\\u0031"', '"1\\n"', '" "', '"0"', '0', '"-0"', '"+1"', '"1Ki"', '" 1Ki"', '"1.5Gi"', "'1'", '"1',
            '1"', '"\x0b1\x0c"', '"\r\n1"', '"\u200b1"', '"1.500"', ' "1"', '"1" ', '{"a":1}', '[1]', 'true',
            '"\u200a1\u200a"', '"\u202f1"', '"\u205f1"', '"\u16801"', '"\u180e1"', '"\ufeff1"']
    out = [esc(t) for t in toks]
    # raw bytes that are not valid UTF-8 (Go strings can hold them)
    for b in [b'"1\x85"', b'"\x851"', b'"1\xc2"', b'"\xc21"', b'"\xa01"', b'"1\xe3\x80"', b'\xff"1"']:
        out.append(esc(b))
    return out


if __name__ == '__main__' and sys.argv[1] == '--fresh':
    seed, n, out = int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    fz = fuzz(n, seed)
    with open(out, 'w') as f:
        f.write(''.join(esc(q) + '\n' for q in fz))
    acc = [esc(q) for q in fz[::7] + random_r4() if feasible(q) and (internal_scale(q) or 0) <= MAX_PAIR_SCALE]
    with open(out + '.pairs', 'w') as f:
        f.write(''.join(l + '\n' for l in pairs(acc, n // 4, seed + 1)))
    print(f'fresh: {len(fz)} quantities, {n // 4} pairs (seed {seed})')
elif __name__ == '__main__':
    r4 = random_r4()
    write('random-r4.txt', [esc(q) for q in r4])
    write('exhaustive4.txt', [esc(q) for q in exhaustive()])
    write('boundary.txt', [esc(q) for q in boundary()])
    fz = fuzz()
    write('fuzz.txt', [esc(q) for q in fz])
    real = [l.rstrip('\n') for l in open(f'{OUT}/realistic.txt')]
    small = lambda q: (internal_scale(q) or 0) <= MAX_PAIR_SCALE and feasible(q)
    pool = [esc(q) for q in real + r4 + fz[::10] if small(q)]
    write('pairs.tsv', pairs(pool))
    write('mul.tsv', mul(pool))
    write('json.txt', json_tokens())
