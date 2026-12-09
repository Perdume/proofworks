"""Random numeric cases for numo.go.txt / examples/numcheck.rs.

usage: python3 gen_num.py SEED COUNT > cases.txt
"""
import random
import sys

PRECS = [1, 2, 3, 24, 53, 63, 64, 65, 100, 127, 128, 129, 191, 192, 255, 256, 511, 512, 513, 576, 640, 1000]


def num(r):
    k = r.random()
    if k < 0.1:
        return r.choice(['0', '1', '2', '10', '0.1', '0.2', '0.3', '0.5', '3', '7', '1e3', '1E-2', '007', '9007199254740993',
                         '1.0', '1.', '.5', '123456789012345678901234567890', '0.000001', '1e-300', '1e300', '-0', '-1.5'])
    intpart = ''.join(r.choice('0123456789') for _ in range(r.randint(1, r.choice([3, 20, 60, 200]))))
    s = intpart
    if r.random() < 0.6:
        s += '.' + ''.join(r.choice('0123456789') for _ in range(r.randint(0, r.choice([3, 20, 80, 200]))))
    if r.random() < 0.5:
        s += r.choice('eE') + r.choice(['', '+', '-']) + str(r.randint(0, r.choice([5, 30, 400, 3000])))
    if r.random() < 0.2:
        s = '-' + s
    return s


def bad(r):
    return r.choice(['', '.', 'e5', '1e', '1e+', '1x', '0x10', '1_000', '--1', '+', 'Inf', '-inf', '+Inf', 'INF', '1..2', '1.2.3', '1p3', '1P-2',
                     '1e99999999999999999999', '1e2147483647', '1e-2147483700', ' 1', '1 ', '١'])


def main():
    seed, n = int(sys.argv[1]), int(sys.argv[2])
    r = random.Random(seed)
    out = []
    for _ in range(n):
        k = r.random()
        if k < 0.25:
            out.append('P ' + (bad(r) if r.random() < 0.1 else num(r)))
        else:
            op = r.choice(['add', 'sub', 'mul', 'quo', 'quo', 'cmp', 'int'])
            a, b = num(r), num(r)
            if r.random() < 0.05:
                b = r.choice(['0', '-0'])
            out.append(f'B {op} {r.choice(PRECS)} {a} {r.choice(PRECS)} {b}')
    # drop parse cases whose argument is empty (field splitting)
    sys.stdout.write('\n'.join(l for l in out if len(l.split()) in (2, 6)) + '\n')


if __name__ == '__main__':
    main()
