#!/usr/bin/env python3
"""Independent reference for kpii's check digits (no shared code with the Rust crate).

Writes crates/kpii/tests/data/checkdigits.tsv: algorithm, digits, valid (0/1) for
seeded random inputs, half of them completed with a correct check digit.
`make verify-full.kpii` re-runs this and fails on any difference (oracle drift).
"""
import datetime, random, sys

def rrn(d, foreign):
    if len(d) != 13: return False
    s = sum(int(a) * w for a, w in zip(d, [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5]))
    c = (13 - s % 11) % 10 if foreign else (11 - s % 11) % 10
    return c == int(d[12])

def luhn(d):
    total = 0
    for i, ch in enumerate(reversed(d)):
        v = int(ch) * (2 if i % 2 else 1)
        total += v - 9 if v > 9 else v
    return total % 10 == 0

def ean13(d):
    if len(d) != 13: return False
    s = sum(int(ch) * (3 if i % 2 else 1) for i, ch in enumerate(d[:12]))
    return (10 - s % 10) % 10 == int(d[12])

def bizno(d):
    if len(d) != 10: return False
    w = [1, 3, 7, 1, 3, 7, 1, 3, 5]
    s = sum(int(a) * b for a, b in zip(d, w)) + int(d[8]) * 5 // 10
    return (10 - s % 10) % 10 == int(d[9])

def date_ok(s):
    y, m, d = int(s[:4]), int(s[4:6]), int(s[6:8])
    try:
        datetime.date(y, m, d); return True
    except ValueError:
        return False

ALGS = {
    'rrn': (13, lambda d: rrn(d, False)),
    'frn': (13, lambda d: rrn(d, True)),
    'luhn16': (16, luhn),
    'luhn15': (15, luhn),
    'ean13': (13, ean13),
    'bizno': (10, bizno),
}

def main():
    r = random.Random(20261209)
    out = ['# algorithm\tdigits\tvalid (research/kpii/checkdigits.py)']
    for name, (n, f) in ALGS.items():
        for k in range(2000):
            d = ''.join(r.choice('0123456789') for _ in range(n))
            if k % 2 == 0:  # complete with each possible last digit, keep the first valid one
                for c in '0123456789':
                    if f(d[:-1] + c):
                        d = d[:-1] + c
                        break
            out.append(f'{name}\t{d}\t{int(f(d))}')
    for k in range(4000):
        y = r.randrange(1800, 2100); m = r.randrange(0, 14); dd = r.randrange(0, 33)
        s = f'{y:04d}{m:02d}{dd:02d}'
        out.append(f'date\t{s}\t{int(date_ok(s))}')
    sys.stdout.write('\n'.join(out) + '\n')

if __name__ == '__main__':
    main()
