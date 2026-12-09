"""Turn run.py output into the committed record crates/robotsguard/tests/data/oracle.txt.

Two changes, both to keep the file small: Google's parse events on F lines
become their FNV-1a 64 digest (tests/oracle.rs computes the same), and the
hex bodies, user-agents and URLs become percent-encoded text (every byte
outside 0x21..0x7E, and '%' itself, as %XX). The answers are kept as run.py
wrote them.

  python3 -I record.py RUN_OUTPUT [out=../../crates/robotsguard/tests/data/oracle.txt]
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def fnv(s):
    h = 0xcbf29ce484222325
    for b in s.encode('ascii'):
        h ^= b
        h = (h * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return '%016x' % h


def pct(h):
    out = []
    for b in bytes.fromhex(h):
        out.append(chr(b) if 0x21 <= b <= 0x7E and b != 0x25 else '%%%02X' % b)
    return ''.join(out)


def main():
    src = sys.argv[1]
    out = sys.argv[2] if len(sys.argv) > 2 else os.path.join(HERE, '..', '..', 'crates', 'robotsguard', 'tests', 'data', 'oracle.txt')
    n = 0
    with open(src, encoding='ascii') as f, open(out, 'w', encoding='ascii', newline='\n') as g:
        for line in f:
            cols = line.rstrip('\n').split('\t')
            kind, _, rest = cols[0].partition(' ')
            if kind == 'F':
                cols[0] = 'F ' + pct(rest)
                cols[1] = fnv(cols[1])
            else:
                agent, _, url = rest.partition(' ')
                cols[0] = 'Q %s %s' % (pct(agent), pct(url))
            g.write('\t'.join(cols) + '\n')
            n += 1
    print('record.py: %d lines -> %s' % (n, out))


main()
