"""Random byte-level documents aimed at the scanner's mode switches.

usage: python3 gen_lex.py SEED COUNT > docs.hex
"""
import random
import sys

FRAG = [
    b'"', b'$', b'%', b'{', b'}', b'~', b'${', b'%{', b'~}', b'${~', b'%{~', b'$${', b'%%{',
    b'<<EOT\n', b'<<-EOT\n', b'<<EOT\r\n', b'EOT', b'EOT\n', b'  EOT\n', b'\n', b'\r', b'\r\n',
    b' ', b'\t', b'#', b'//', b'/*', b'*/', b'\\', b'\\n', b'\\u00e9', b'\\U0001F600', b'\\u12',
    b'0', b'1', b'9', b'.', b'e', b'E', b'+', b'-', b'a', b'b1', b'_x', b'x-y', b'if', b'for',
    b'in', b'endif', b'else', b'endfor', 'é'.encode(), b'\xc3', b'\x80', b'\xff',
    b'\xed\xa0\x80', b'\xc0\x80', b'\xf4\x90\x80\x80', '€'.encode(), '“'.encode(),
    ' '.encode(), '　'.encode(), '́'.encode(), ' '.encode(),
    '\u0085'.encode(), '日本'.encode(), b'=', b'==', b'<', b'>', b'!', b'&', b'|', b':', b'::',
    b'...', b'=>', b'(', b')', b'[', b']', b',', b'?', b';', b"'", b'`', b'^', b'*', b'\x00',
    b'\x0b', b'1e3', b'1.5', b'a = ', b'\na = ', b'true', b'null',
]
HEAVY = {b'"', b'${', b'}', b'\n', b'<<EOT\n', b'EOT\n', b'$', b'a = '}
W = [3 if f in HEAVY else 1 for f in FRAG]
STARTS = [b'a = ', b'a = "', b'a = <<EOT\n', b'a = <<-EOT\n', b'b "l" {\n', b'a = [']


def doc(r):
    parts = []
    if r.random() < 0.03:
        parts.append(b'\xef\xbb\xbf')
    if r.random() < 0.7:
        parts.append(r.choice(STARTS))
    for _ in range(r.randint(1, 30)):
        parts.append(r.choices(FRAG, W)[0])
    return b''.join(parts)


def main():
    seed, n = int(sys.argv[1]), int(sys.argv[2])
    r = random.Random(seed)
    w = sys.stdout.write
    for _ in range(n):
        w(doc(r).hex() + '\n')


if __name__ == '__main__':
    main()
