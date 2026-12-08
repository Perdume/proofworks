"""Probe C1-c (checker): verify g_math Q32.32 (or Q16.16 with argv[1]=16) results are correctly rounded (nearest, ties -> +inf)
against mpmath at 300 bits. stdin: "fn raw result_raw" lines."""
import sys, time, mpmath as mp
from collections import Counter
FB = int(sys.argv[1]) if len(sys.argv) > 1 else 32
mp.mp.prec = 300; F = {"sin": mp.sin, "exp": mp.exp, "ln": mp.log, "atan": mp.atan, "sqrt": mp.sqrt}
n = Counter(); bad = Counter(); t0 = time.time()
for line in sys.stdin:
    f, raw, got = line.split(); y = F[f](mp.mpf(int(raw)) / 2**FB) * 2**FB
    want = int(mp.floor(y + mp.mpf(1) / 2)); n[f] += 1
    if int(got) != want:
        bad[f] += 1
        if bad[f] <= 3: print(f'MISMATCH {f} raw={raw} got={got} want={want} dist={mp.nstr(abs(y - int(got)), 8)} ulp')
print(f'checked={dict(n)} mismatches={dict(bad)} {time.time() - t0:.1f}s')
