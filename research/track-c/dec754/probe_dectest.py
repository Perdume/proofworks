"""Probe C2-a: run the official General Decimal Arithmetic dectest suite (dd*=decimal64,
dq*=decimal128) against a reference engine (CPython _decimal = libmpdec) to size the
conformance gate and measure harness throughput. Usage: python3 -I probe_dectest.py DIR"""
import decimal as D, glob, re, sys, time
OPS = {'add': 'add', 'subtract': 'subtract', 'multiply': 'multiply', 'divide': 'divide',
 'divideint': 'divide_int', 'remainder': 'remainder', 'remaindernear': 'remainder_near',
 'fma': 'fma', 'quantize': 'quantize', 'compare': 'compare', 'comparesig': 'compare_signal',
 'comparetotal': 'compare_total', 'comparetotmag': 'compare_total_mag', 'max': 'max',
 'maxmag': 'max_mag', 'min': 'min', 'minmag': 'min_mag', 'abs': 'abs', 'minus': 'minus',
 'plus': 'plus', 'reduce': 'normalize', 'tointegral': 'to_integral_value', 'tointegralx':
 'to_integral_exact', 'nextminus': 'next_minus', 'nextplus': 'next_plus', 'nexttoward':
 'next_toward', 'scaleb': 'scaleb', 'logb': 'logb', 'rotate': 'rotate', 'shift': 'shift',
 'and': 'logical_and', 'or': 'logical_or', 'xor': 'logical_xor', 'invert': 'logical_invert',
 'copyabs': 'copy_abs', 'copynegate': 'copy_negate', 'copysign': 'copy_sign', 'copy': 'copy_decimal',
 'class': 'number_class', 'canonical': 'canonical', 'samequantum': 'same_quantum'}
SIG = {'clamped': D.Clamped, 'division_by_zero': D.DivisionByZero, 'inexact': D.Inexact,
 'overflow': D.Overflow, 'rounded': D.Rounded, 'subnormal': D.Subnormal, 'underflow': D.Underflow}
INV = {'conversion_syntax', 'division_impossible', 'division_undefined', 'invalid_context', 'invalid_operation'}
TOK = re.compile(r"'(?:[^']|'')*'|\"(?:[^\"]|\"\")*\"|\S+")
unq = lambda t: t[1:-1].replace(t[0] * 2, t[0]) if t[0] in "'\"" else t
stats = {}; t0 = time.time()
for path in sorted(glob.glob(sys.argv[1] + '/d[dq]*.decTest')):
    fam = path.split('/')[-1][:2]; ctx = D.Context(traps=[])
    for line in open(path, encoding='latin-1'):
        toks = TOK.findall(line.split('--')[0] if not "'--" in line else line)
        if not toks: continue
        if toks[0].endswith(':'):
            k, v = toks[0][:-1].lower(), unq(toks[1])
            if k == 'precision': ctx.prec = int(v)
            elif k == 'rounding': ctx.rounding = 'ROUND_' + v.upper().replace('05UP', '05UP')
            elif k == 'maxexponent': ctx.Emax = int(v)
            elif k == 'minexponent': ctx.Emin = int(v)
            elif k == 'clamp': ctx.clamp = int(v)
            continue
        if '->' not in toks: continue
        a = toks.index('->'); op, args = toks[1].lower(), [unq(t) for t in toks[2:a]]
        want, conds = unq(toks[a + 1]), {c.lower() for c in toks[a + 2:]}
        s = stats.setdefault(fam, [0, 0, 0]); 
        if op not in OPS or want == '?' or any(x.startswith('#') for x in args + [want]): s[2] += 1; continue
        ctx.clear_flags()
        try: r = getattr(ctx, OPS[op])(*[D.Decimal(x) for x in args])
        except Exception: s[2] += 1; continue
        got = ('1' if r else '0') if isinstance(r, bool) else str(r)
        exp_sig = {SIG[c] for c in conds if c in SIG} | ({D.InvalidOperation} if conds & INV else set())
        got_sig = {k for k, v in ctx.flags.items() if v and k is not D.FloatOperation}
        if got == want and got_sig == exp_sig: s[0] += 1
        else:
            s[1] += 1
            if s[1] <= 3: print('FAIL', toks[0], op, args, 'want', want, sorted(conds), 'got', got, sorted(x.__name__ for x in got_sig))
dt = time.time() - t0; n = sum(sum(v) for v in stats.values())
for fam, (p, f, k) in stats.items(): print(f'{fam}: pass={p} fail={f} skipped={k}')
print(f'total cases={n} in {dt:.2f}s = {n / dt:.0f} cases/s (libmpdec {D.__libmpdec_version__})')
