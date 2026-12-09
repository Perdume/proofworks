"""Type-directed HCL expression generator for the EVAL differential gate.

usage: python3 gen_eval.py SEED COUNT > docs.hex

Unlike gen_hcl.py (syntax coverage), this builds expressions that mostly
evaluate without errors under `Value(nil)`: arithmetic on numbers and
numeric strings, comparisons, logic with short circuits, templates with
interpolations/directives, conditionals whose branches need type
unification (tuple->list, object->map, number->string), for expressions
that use their iteration variables (incl. grouping and conditions), splats
over literal collections, and indexing/attribute access on literals.
"""
import random, sys

seed, count = int(sys.argv[1]), int(sys.argv[2])
R = random.Random(seed)

NUMS = ['0', '1', '2', '3', '7', '10', '-1', '0.5', '1.5', '2.25', '0.1', '0.2', '1e3', '1e-3', '2.5e2',
        '12345678901234567890', '9007199254740993', '0.3333333333333333333333', '1e30', '1e-30', '3.0', '100']
STRS = ['', 'a', 'abc', 'x y', '5', '1.5', '-2', 'true', 'false', '1e2', 'é', 'é', '́', 'Å',
        'Å', '한', '0x10', ' 1', 'null', 'Inf', 'inf', '-Inf', '1_0', '.5', '5.', 'TRUE', '1']
VARS = ['x', 'y', 'k', 'v', 'item', 'i']


def esc(s):
    return s.replace('\\', '\\\\').replace('"', '\\"').replace('${', '$${').replace('%{', '%%{')


def num(d, env):
    r = R.random()
    if r < 0.35 or d > 3:
        return R.choice(NUMS)
    if r < 0.45 and env:
        return R.choice(env)
    if r < 0.7:
        return '(' + num(d + 1, env) + R.choice([' + ', ' - ', ' * ', ' / ', ' % ']) + num(d + 1, env) + ')'
    if r < 0.75:
        return '-' + num(d + 1, env)
    if r < 0.82:
        return '"' + R.choice(['5', '1.5', '-2', '1e2', '0', '3']) + '"'
    if r < 0.9:
        return '(' + boolean(d + 1, env) + ' ? ' + num(d + 1, env) + ' : ' + num(d + 1, env) + ')'
    if r < 0.95:
        return '[' + ', '.join(num(d + 1, env) for _ in range(R.randint(1, 3))) + '][0]'
    return '{a = ' + num(d + 1, env) + '}.a'


def string(d, env):
    r = R.random()
    if r < 0.3 or d > 3:
        return '"' + esc(R.choice(STRS)) + '"'
    if r < 0.6:
        parts = []
        for _ in range(R.randint(1, 3)):
            q = R.random()
            if q < 0.4:
                parts.append(esc(R.choice(STRS)))
            elif q < 0.85:
                parts.append('${' + R.choice([num, string, boolean])(d + 1, env) + '}')
            elif q < 0.93:
                parts.append('%{ if ' + boolean(d + 1, env) + ' }' + esc(R.choice(STRS)) + '%{ else }' + esc(R.choice(STRS)) + '%{ endif }')
            else:
                v = R.choice(VARS)
                parts.append('%{ for ' + v + ' in ' + tup(d + 1, env) + ' }${' + v + '}%{ endfor }')
        return '"' + ''.join(parts) + '"'
    if r < 0.7 and env:
        return R.choice(env)
    if r < 0.8:
        return '(' + boolean(d + 1, env) + ' ? ' + string(d + 1, env) + ' : ' + R.choice([string, num, boolean])(d + 1, env) + ')'
    if r < 0.9:
        return '{"k" = ' + string(d + 1, env) + '}["k"]'
    return '<<EOT\n' + esc(R.choice(STRS)) + '${' + num(d + 1, env) + '}\nEOT\n'


def boolean(d, env):
    r = R.random()
    if r < 0.2 or d > 3:
        return R.choice(['true', 'false'])
    if r < 0.45:
        return '(' + num(d + 1, env) + R.choice([' < ', ' > ', ' <= ', ' >= ', ' == ', ' != ']) + num(d + 1, env) + ')'
    if r < 0.6:
        g = R.choice([num, string, boolean, tup, obj])
        h = R.choice([g, num, string, boolean, tup, obj, lambda d, e: 'null'])
        return '(' + g(d + 1, env) + R.choice([' == ', ' != ']) + h(d + 1, env) + ')'
    if r < 0.8:
        return '(' + boolean(d + 1, env) + R.choice([' && ', ' || ']) + R.choice([boolean, lambda d, e: R.choice(['null', 'x', 'nope()'])])(d + 1, env) + ')'
    if r < 0.9:
        return '!' + boolean(d + 1, env)
    return '"' + R.choice(['true', 'false', '1', '0']) + '"'


def anyv(d, env):
    return R.choice([num, string, boolean, tup, obj, num, string])(d, env)


def tup(d, env):
    r = R.random()
    if r < 0.5 or d > 2:
        return '[' + ', '.join(anyv(d + 1, env) if R.random() < 0.4 else num(d + 1, env) for _ in range(R.randint(0, 3))) + ']'
    if r < 0.75:
        v = R.choice(VARS)
        k = R.choice([x for x in VARS if x != v])
        hdr = ('for ' + k + ', ' + v if R.random() < 0.5 else 'for ' + v) + ' in ' + R.choice([tup, obj])(d + 1, env) + ' : '
        env2 = env + [v, k] if 'for ' + k in hdr else env + [v]
        body = R.choice([num, string, anyv])(d + 1, env2)
        cond = (' if ' + boolean(d + 1, env2)) if R.random() < 0.3 else ''
        return '[' + hdr + body + cond + ']'
    if r < 0.85:
        return '(' + boolean(d + 1, env) + ' ? ' + tup(d + 1, env) + ' : ' + tup(d + 1, env) + ')'
    if r < 0.95:
        return '[' + ', '.join(obj(d + 1, env) for _ in range(R.randint(0, 3))) + ']' + R.choice(['[*].a', '.*.a', '[*]'])
    return obj(d + 1, env) + '[*]'


def obj(d, env):
    r = R.random()
    if r < 0.5 or d > 2:
        keys = R.sample(['a', 'b', 'c', '"d"', '"é"', '"é"', '(' + string(9, env) + ')', 'null', 'true', '1'], R.randint(0, 3))
        return '{' + ', '.join(k + ' = ' + (anyv(d + 1, env) if R.random() < 0.4 else num(d + 1, env)) for k in keys) + '}'
    if r < 0.8:
        v = R.choice(VARS)
        k = R.choice([x for x in VARS if x != v])
        two = R.random() < 0.5
        env2 = env + ([v, k] if two else [v])
        hdr = ('for ' + k + ', ' + v if two else 'for ' + v) + ' in ' + R.choice([tup, obj])(d + 1, env) + ' : '
        key = R.choice([string, num, lambda d, e: R.choice(e)])(d + 1, env2)
        grp = '...' if R.random() < 0.25 else ''
        cond = (' if ' + boolean(d + 1, env2)) if R.random() < 0.3 else ''
        return '{' + hdr + key + ' => ' + anyv(d + 1, env2) + grp + cond + '}'
    return '(' + boolean(d + 1, env) + ' ? ' + obj(d + 1, env) + ' : ' + obj(d + 1, env) + ')'


n = 0
while n < count:
    lines = []
    names = R.sample(['a', 'b', 'c', 'x', 'res', 'tags', 'z'], R.randint(1, 3))
    for nm in names:
        g = R.choice([num, string, boolean, tup, obj, anyv])
        lines.append(nm + ' = ' + g(0, []) + '\n')
    sys.stdout.write(''.join(lines).encode().hex() + '\n')
    n += 1
