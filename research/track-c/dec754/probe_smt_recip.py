"""Probe C2-d: prove that the reciprocal kernel q = (x * M) >> s equals x // 10^k for EVERY
x < 2^w (the core of every BID decimal library), two ways:
  BV : z3 bit-vector (bit-blasted multiplier) -- with a per-query timeout
  LIA: z3 linear integer arithmetic (M, 2^s, 10^k are constants, so the query is linear)
and refute a deliberately off-by-one constant (M-1) to show the checker bites.
Usage: python3 -I -u probe_smt_recip.py BV_TIMEOUT_SECONDS"""
import sys, time, z3
TMO = int(sys.argv[1]) * 1000
def magic(k, w):                                                  # Granlund-Montgomery style (M, s)
    d = 10 ** k
    for s in range(w, 3 * w):
        M = -(-(1 << s) // d)
        if M * d - (1 << s) <= (1 << (s - w)): return M, s
def bv(k, w, M, s):
    x = z3.BitVec('x', w); W = 2 * w + 2 + M.bit_length(); xd, d = z3.ZeroExt(W - w, x), z3.BitVecVal(10 ** k, W)
    q = z3.LShR(xd * z3.BitVecVal(M, W), s)
    return z3.Not(z3.And(z3.ULE(q * d, xd), z3.ULT(xd, q * d + d))), x
def lia(k, w, M, s):
    x, q = z3.Int('x'), z3.Int('q')                                # q = floor(x*M / 2^s) encoded linearly
    return z3.And(0 <= x, x < 2 ** w, q * 2 ** s <= x * M, x * M < (q + 1) * 2 ** s,
                  z3.Not(z3.And(q * 10 ** k <= x, x < (q + 1) * 10 ** k))), x
def run(enc, k, w, M, s):
    f, x = enc(k, w, M, s); slv = z3.Solver(); slv.set(timeout=TMO); slv.add(f)
    t0 = time.time(); r = slv.check(); dt = time.time() - t0
    tag = 'PROVED' if r == z3.unsat else 'REFUTED' if r == z3.sat else 'TIMEOUT'
    return f'{tag} {dt:7.2f}s' + (f' cex x={slv.model()[x].as_long()}' if r == z3.sat else '')
for w, ks in ((32, (1, 9)), (64, (1, 19)), (128, (1, 17, 34))):
    for k in ks:
        M, s = magic(k, w)
        print(f'u{w:<3}/10^{k:<2} M:{M.bit_length():3}b s={s:3} | LIA {run(lia, k, w, M, s):34} | mutant M-1 LIA {run(lia, k, w, M - 1, s)}')
        if w <= 64 and k == 1: print(f'u{w:<3}/10^{k:<2}             | BV  {run(bv, k, w, M, s):34} | mutant M-1 BV  {run(bv, k, w, M - 1, s)}')
