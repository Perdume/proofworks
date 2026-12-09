"""Heredoc-termination fuzz corpus (gate 4).

usage: python3 gen_heredoc.py SEED COUNT > docs.hex

Every document is `a = <<[-]M ... ` followed by more attributes, built from
the pieces where heredoc scanners disagree: empty and blank bodies,
body lines that share a prefix with the marker (`EOTX`, `EOT_`, `XEOT`),
indented / tab-indented closing markers, trailing spaces or comments after
the closing marker, CRLF, missing final newline, interpolations and
directives that span lines, nested heredocs inside interpolations, and
markers that differ only in case.
"""
import random, sys

seed, count = int(sys.argv[1]), int(sys.argv[2])
R = random.Random(seed)
MARKERS = ['EOT', 'EOF', 'END', 'X', 'eot', 'EOT2', 'E_O_T', 'Ω']


def body_line(m):
    return R.choice([
        '', ' ', '\t', 'x', '  x', '\tx', m + 'X', m + '_', 'X' + m, ' ' + m + 'X', m.lower() if m != m.lower() else m.upper(),
        '${1}', '${"' + m + '"}', 'a ${b} c', '%{ if true }y%{ endif }', '$${' + m + '}', '%%{x}', '~', m + ' x',
        '${<<' + m + '2\ninner\n' + m + '2\n}', '%{ for v in [1,2] ~}\n${v}\n%{~ endfor }', 'é', 'é',
        m[:-1] if len(m) > 1 else 'Y', '  ' + m + '  x',
    ])


def doc():
    m = R.choice(MARKERS)
    flush = R.random() < 0.4
    lines = [body_line(m) for _ in range(R.choice([0, 0, 1, 1, 2, 3, 4]))]
    close_pre = R.choice(['', '', '', ' ', '  ', '\t', '    '])
    close_post = R.choice(['', '', '', ' ', '  ', ' # c', '\t'])
    nl = '\r\n' if R.random() < 0.1 else '\n'
    s = 'a = <<' + ('-' if flush else '') + m + nl
    for l in lines:
        s += l + nl
    s += close_pre + m + close_post
    tail = R.random()
    if tail < 0.15:
        pass  # EOF right after the marker
    elif tail < 0.6:
        s += nl + 'b = 1' + nl
    elif tail < 0.8:
        s += nl + m + ' = 2' + nl
    else:
        s += nl + 'c = <<' + m + nl + R.choice(['', 'y' + nl]) + m + nl
    if R.random() < 0.08:
        s = 'x = [' + s.replace('a = ', '', 1) + ']\n'
    return s


for _ in range(count):
    sys.stdout.write(doc().encode().hex() + '\n')
