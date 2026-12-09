"""Grammar-driven HCL document generator for the parse/eval differential gates.

usage: python3 gen_hcl.py SEED COUNT [--mode parse|eval] [--mutate P] > docs.hex

Generates mostly-valid native-syntax documents that exercise every expression
form (templates, heredocs, for/splat, operators, traversals, calls, comments,
newline handling inside brackets) and then, with probability P, applies a
token-level mutation so the reject path is exercised too.  `--mode eval`
biases towards literal-only expressions so that `Expr.Value(nil)` succeeds
often (no variables, no function calls).
"""
import random, re, sys, argparse

ap = argparse.ArgumentParser()
ap.add_argument('seed', type=int)
ap.add_argument('count', type=int)
ap.add_argument('--mode', default='parse')
ap.add_argument('--mutate', type=float, default=0.25)
a = ap.parse_args()
R = random.Random(a.seed)
EVAL = a.mode == 'eval'

IDENTS = ['a', 'b', 'x', 'foo', 'bar_baz', 'k-1', 'count', 'each', 'self', 'var', 'local',
          'null', 'true', 'false', 'for', 'in', 'if', 'endif', 'endfor', 'else', 'éa', '_u']
NUMS = ['0', '1', '2', '3', '10', '007', '1.5', '0.1', '2.50', '1e3', '1E3', '1e+2', '1e-2',
        '12345678901234567890', '3.14159265358979323846264338327950288', '0.000001',
        '1e400', '9007199254740993', '18446744073709551616', '1.0e0', '5e-324', '100', '255']
STRCHARS = ['a', 'b', ' ', 'z', '\\n', '\\t', '\\"', '\\\\', '\\u00e9', '\\U0001F600', '\u00e9',
            'e\u0301', '$${', '%%{', '\\r', '\ud55c', 'A\u030a', '\\u0041\\u030a', 'x y', '0']
HAZARD = ['$', '%', '{', '}', '~', '$$', '%%', '\\', '\\u12', '\\q']
KEYWORDS = ['for', 'in', 'if', 'endif', 'endfor', 'else']


def ident():
    if R.random() < 0.08:
        return R.choice(KEYWORDS)
    return R.choice([i for i in IDENTS if i not in KEYWORDS] + ['id', 'name', 'tags', 'v2'])


def fresh(used):
    for _ in range(20):
        n = ident()
        if n not in used or R.random() < 0.03:
            used.add(n)
            return n
    return 'z%d' % len(used)


def ws():
    r = R.random()
    if r < 0.6:
        return ' '
    if r < 0.75:
        return ''
    if r < 0.85:
        return '  '
    if r < 0.9:
        return ' /* c */ '
    return '\t'


def nl_in_brackets():
    r = R.random()
    if r < 0.7:
        return ws()
    if r < 0.85:
        return '\n'
    if r < 0.93:
        return ' # c\n'
    return ' // c\n  '


def number():
    n = R.choice(NUMS)
    if R.random() < 0.15:
        n = str(R.randint(0, 10 ** R.randint(1, 30)))
    if R.random() < 0.1:
        n = f"{R.randint(0, 999)}.{R.randint(0, 999)}e{R.choice(['', '+', '-'])}{R.randint(0, 40)}"
    return n


def strlit(depth, quoted=True):
    parts = []
    for _ in range(R.randint(0, 4)):
        r = R.random()
        if r < 0.65 or depth > 2:
            c = R.choice(HAZARD if R.random() < 0.015 else STRCHARS)
            parts.append(c if quoted else c.replace('\\', ''))
        elif r < 0.85:
            lt = '~' if R.random() < 0.15 else ''
            rt = '~' if R.random() < 0.15 else ''
            parts.append('${' + lt + ws() + expr(depth + 1) + ws() + rt + '}')
        else:
            parts.append(directive(depth + 1, quoted))
    return ''.join(parts)


def directive(depth, quoted=True):
    lt = lambda: '~' if R.random() < 0.15 else ''
    if R.random() < 0.5:
        s = '%{' + lt() + ' if ' + expr(depth) + ' ' + lt() + '}' + strlit(depth + 1, quoted)
        if R.random() < 0.5:
            s += '%{' + lt() + ' else ' + lt() + '}' + strlit(depth + 1, quoted)
        return s + '%{' + lt() + ' endif ' + lt() + '}'
    v = ident() if R.random() < 0.8 else ident() + ', ' + ident()
    return ('%{' + lt() + ' for ' + v + ' in ' + expr(depth) + ' ' + lt() + '}'
            + strlit(depth + 1, quoted) + '%{' + lt() + ' endfor ' + lt() + '}')


def heredoc(depth):
    marker = R.choice(['EOT', 'EOF', 'END', 'X'])
    flush = R.random() < 0.4
    lines = []
    ind = R.choice(['', '  ', '    ', '\t', ' \t'])
    for _ in range(R.randint(0, 4)):
        lines.append((ind if R.random() < 0.8 else R.choice(['', ' ', '      '])) + strlit(depth + 1, quoted=False))
    body = ''.join(l + '\n' for l in lines)
    close = (R.choice(['', '  ', '\t']) if flush or R.random() < 0.1 else '') + marker
    return ('<<-' if flush else '<<') + marker + '\n' + body + close + '\n'


def traversal_tail(depth):
    s = ''
    for _ in range(R.choice([0, 0, 1, 1, 2, 3])):
        r = R.random()
        if r < 0.4:
            s += '.' + ident()
        elif r < 0.6:
            s += '[' + nl_in_brackets() + expr(depth + 1) + nl_in_brackets() + ']'
        elif r < 0.7:
            s += '.' + str(R.randint(0, 3))
        elif r < 0.8:
            s += '.*'
        elif r < 0.9:
            s += '[*]'
        else:
            s += '[' + R.choice(['0', '"k"', '1.5', 'true', 'null', '-1']) + ']'
    return s


def term(depth):
    r = R.random()
    if depth > 4:
        r = R.random() * 0.45
    if r < 0.15:
        return number()
    if r < 0.25:
        return R.choice(['true', 'false', 'null'])
    if r < 0.4:
        return '"' + strlit(depth) + '"'
    if r < 0.45 and not EVAL:
        return ident() + traversal_tail(depth)
    if r < 0.55:
        sep = ',' + nl_in_brackets()
        items = [expr(depth + 1) for _ in range(R.randint(0, 4))]
        tr = ',' if items and R.random() < 0.3 else ''
        return '[' + nl_in_brackets() + sep.join(items) + tr + nl_in_brackets() + ']' + (traversal_tail(depth) if R.random() < 0.3 else '')
    if r < 0.65:
        items = []
        for _ in range(R.randint(0, 4)):
            k = R.choice([ident(), '"' + strlit(depth + 2) + '"', '(' + expr(depth + 1) + ')', number(), ident() + '.x'])
            items.append(k + ws() + R.choice(['=', ':']) + ws() + expr(depth + 1))
        seps = [R.choice([',', ',' + nl_in_brackets(), '\n']) for _ in items]
        body = ''.join(i + s for i, s in zip(items, seps))
        if R.random() < 0.3 and body.endswith(','):
            body = body[:-1]
        return '{' + nl_in_brackets() + body + nl_in_brackets() + '}' + (traversal_tail(depth) if R.random() < 0.3 else '')
    if r < 0.72:
        return '(' + nl_in_brackets() + expr(depth + 1) + nl_in_brackets() + ')' + (traversal_tail(depth) if R.random() < 0.2 else '')
    if r < 0.8:
        k = ident()
        v = ident()
        hdr = ('for ' + (k + ', ' if R.random() < 0.5 else '') + v + ' in ' + expr(depth + 1) + ' :' + ws())
        cond = (' if ' + expr(depth + 1)) if R.random() < 0.3 else ''
        if R.random() < 0.5:
            return '[' + hdr + expr(depth + 1) + cond + ']'
        grp = '...' if R.random() < 0.2 else ''
        return '{' + hdr + expr(depth + 1) + ' => ' + expr(depth + 1) + grp + cond + '}'
    if r < 0.88:
        h = heredoc(depth)
        return '(' + h + ')' if R.random() < 0.6 else h
    if r < 0.93 and not EVAL:
        name = ident() if R.random() < 0.85 else ident() + '::' + ident()
        args = [expr(depth + 1) for _ in range(R.randint(0, 3))]
        tail = R.choice(['', '', ',', '...']) if args else ''
        return name + '(' + nl_in_brackets() + (',' + ws()).join(args) + tail + nl_in_brackets() + ')' + traversal_tail(depth)
    return '-' + term(depth + 1) if R.random() < 0.5 else '!' + term(depth + 1)


OPS = ['+', '-', '*', '/', '%', '==', '!=', '<', '>', '<=', '>=', '&&', '||']


def expr(depth=0):
    e = term(depth)
    for _ in range(R.choice([0, 0, 0, 1, 1, 2])):
        e += ws() + R.choice(OPS) + ws() + term(depth + 1)
    if R.random() < 0.08 and depth < 4:
        e = e + ' ? ' + expr(depth + 1) + ' : ' + expr(depth + 1)
    return e


def label():
    return R.choice(['"' + strlit(5) + '"', ident(), '"aws_s3_bucket"', '"x"'])


def body(depth, n):
    out = []
    used = set()
    for _ in range(n):
        r = R.random()
        if r < 0.65 or depth > 2:
            out.append(fresh(used) + ws() + '=' + ws() + expr() + R.choice(['', '', ' # c', ' // c', ' /* c */']) + '\n')
        elif r < 0.9:
            labs = ''.join(' ' + label() for _ in range(R.randint(0, 2)))
            if R.random() < 0.2:
                inner = ident() + ' = ' + expr() if R.random() < 0.7 else ''
                out.append(ident() + labs + ' { ' + inner + ' }\n')
            else:
                out.append(ident() + labs + ' {\n' + body(depth + 1, R.randint(0, 3)) + '}\n')
        elif r < 0.95:
            out.append(R.choice(['# comment\n', '// comment\n', '/* multi\nline */\n', '\n']))
        else:
            out.append(fresh(used) + ' = ' + heredoc(0).rstrip('\n') + '\n')
    return ''.join(out)


def mutate(s):
    b = s.encode()
    for _ in range(R.randint(1, 2)):
        r = R.random()
        if not b:
            break
        i = R.randrange(len(b))
        if r < 0.3:
            b = b[:i] + b[i + 1:]
        elif r < 0.6:
            b = b[:i] + R.choice([b'{', b'}', b'"', b'\n', b'$', b'%', b'~', b'[', b']', b'(', b')', b',', b'=', b'<<', b'\\', b'.', b'*', b'?', b':']) + b[i:]
        elif r < 0.8:
            j = R.randrange(len(b))
            b = b[:i] + b[j:j + R.randint(1, 6)] + b[i:]
        else:
            b = b[:i] + b[i:][::-1][:0] + b[R.randrange(i, len(b) + 1):]
    return b


# Exponents with 5+ digits make the oracle render millions of digits (Go
# needs seconds to minutes per value); those are covered by a dedicated
# corpus instead.
HUGE_EXP = re.compile(rb'[eE][+-]?0*[0-9]{5,}')

done = 0
while done < a.count:
    if EVAL:
        used = set()
        doc = ''.join(fresh(used) + ' = ' + expr() + '\n' for _ in range(R.randint(1, 3)))
    else:
        doc = body(0, R.randint(1, 5))
    d = mutate(doc) if R.random() < a.mutate else doc.encode()
    if HUGE_EXP.search(d):
        continue
    done += 1
    sys.stdout.write(d.hex() + '\n')
