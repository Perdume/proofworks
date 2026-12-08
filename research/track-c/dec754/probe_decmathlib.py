"""Probe C2-c (driver): run dectest dq* (IEEE decimal128) add/subtract/multiply/divide/fma/quantize
through decmathlib-rs (evaluator binary = argv[2]) and classify every disagreement with the suite.
Usage: python3 -I probe_decmathlib.py DECTEST_DIR EVAL_BIN"""
import decimal as D, glob, re, subprocess, sys, time
from collections import Counter
TOK = re.compile(r"'(?:[^']|'')*'|\"(?:[^\"]|\"\")*\"|\S+")
unq = lambda t: t[1:-1].replace(t[0] * 2, t[0]) if t[0] in "'\"" else t
OPS = {'add', 'subtract', 'multiply', 'divide', 'fma', 'quantize'}
IEEE = {'invalid_operation': 1, 'conversion_syntax': 1, 'division_impossible': 1, 'division_undefined': 1,
        'division_by_zero': 4, 'overflow': 8, 'underflow': 16, 'inexact': 32}
cases = []
for path in sorted(glob.glob(sys.argv[1] + '/dq*.decTest')):
    rnd = 'half_even'; std = True
    for line in open(path, encoding='latin-1'):
        toks = TOK.findall(line.split('--')[0] if "'--" not in line else line)
        if not toks: continue
        if toks[0].endswith(':'):
            k, v = toks[0][:-1].lower(), unq(toks[1]).lower()
            if k == 'rounding': rnd = v
            if k in ('precision', 'maxexponent', 'minexponent', 'clamp'): std = v in ('34', '6144', '-6143', '1')
            continue
        if '->' not in toks or toks[1].lower() not in OPS: continue
        a = toks.index('->'); args = [unq(t) for t in toks[2:a]]; want = unq(toks[a + 1])
        if not std or rnd not in ('half_even', 'floor', 'ceiling', 'down', 'half_up') or want == '?' or any('#' in x for x in args + [want]): continue
        conds = {c.lower() for c in toks[a + 2:]}
        cases.append((toks[0], toks[1].lower(), rnd, args, want, sum({IEEE[c] for c in conds if c in IEEE})))
t0 = time.time()
out = subprocess.run([sys.argv[2]], input=''.join(f'{op} {r} {" ".join(x)}\n' for _, op, r, x, _, _ in cases),
                     capture_output=True, text=True).stdout.splitlines()
dt = time.time() - t0; kinds = Counter(); per_op = Counter(); shown = Counter()
for (tid, op, r, args, want, wfl), line in zip(cases, out):
    got, gfl = line.rsplit(' ', 1); gfl = int(gfl)
    if got == 'PANIC': k = 'panic'
    else:
        g, w = D.Decimal(got), D.Decimal(want)
        if g.is_nan() or w.is_nan(): k = 'ok' if g.is_nan() == w.is_nan() and g.is_snan() == w.is_snan() else 'value'
        elif g.compare_total(w) == 0: k = 'ok'
        elif g == w: k = 'exponent(cohort)'
        else: k = 'value'
        if k == 'ok' and gfl != wfl: k = 'flags'
    kinds[k] += 1
    if k != 'ok':
        per_op[op] += 1
        if shown[k] < 3: shown[k] += 1; print(f'{k.upper():>16} {tid} {op} {r} {args} want={want} flags={wfl} got={got} flags={gfl}')
print(f'dq cases={len(cases)} by-op={dict(Counter(c[1] for c in cases))}')
print(f'results={dict(kinds)} failing-by-op={dict(per_op)} eval {len(cases) / dt:.0f} cases/s')
