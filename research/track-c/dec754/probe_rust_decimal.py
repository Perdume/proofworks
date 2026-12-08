"""Probe C2-b (checker): is rust_decimal 1.43 correctly rounded? Model: value m/10^s, |m| < 2^96,
0 <= s <= 28. Correct result = exact rational rounded half-even at the largest scale that fits.
stdin: lines "op a b result" from the Rust emitter. Prints mismatch counts and samples."""
import sys, time
from fractions import Fraction as Q
from collections import Counter
def correct(x):
    for s in range(28, -1, -1):
        y = x * 10**s; f = y.numerator // y.denominator; r = y - f
        m = f + (1 if r > Q(1, 2) or (r == Q(1, 2) and f % 2) else 0)
        if abs(m) < 2**96: return Q(m, 10**s), s
    return None, None
t0 = time.time(); n = 0; bad = Counter(); ulps = Counter(); shown = 0
for line in sys.stdin:
    op, a, b, got = line.split(); A, B, G = Q(a), Q(b), Q(got); n += 1
    exact = {'*': A * B, '/': A / B if B else None, '+': A + B, '-': A - B}[op]
    want, s = correct(exact)
    if want is not None and G != want:
        bad[op] += 1; u = abs(G - want) * 10**s; ulps[(op, min(int(u), 10**6))] += 1
        if shown < 4: shown += 1; print(f'MISMATCH {a} {op} {b}: got {got} want {float(want)!r}~ (exact-dist {float(abs(G - exact) * 10**s):.3f} vs {float(abs(want - exact) * 10**s):.3f} ulp)')
print(f'checked={n} mismatches={dict(bad)} by(op,ulp)={dict(sorted(ulps.items())[:8])} {time.time() - t0:.1f}s')
