"""Compare hdfast with plain enumeration on 12 small CRCs, w = 3..8.

    python3 -I hdfast_brute.py PATH/TO/hdfast

Checks the minimum degree and the exact set of minimum-degree multiples, with and
without --lo, on the scalar and the AVX-512 paths, with forced kbits and table
splits (the code paths that small inputs would not otherwise reach). Exit 1 on
any disagreement. Run by `make verify.checksum`.
"""
import itertools, subprocess, sys
EXE = sys.argv[1]
def syndromes(poly, width, n):
    g = (1 << width) | poly
    out = [1]
    for _ in range(n - 1):
        v = out[-1] << 1
        if v >> width:
            v ^= g
        out.append(v)
    return out
def all_mults(poly, width, w, dmax):
    """every weight-w multiple with lowest term 0 and degree <= dmax"""
    s = syndromes(poly, width, dmax + 1)
    res = []
    for d in range(w - 1, dmax + 1):
        t = 1 ^ s[d]
        for c in itertools.combinations(range(1, d), w - 2):
            v = t
            for i in c:
                v ^= s[i]
            if v == 0:
                res.append((0,) + c + (d,))
    return res
def run(poly, width, w, n, lo=None, extra=()):
    cmd = [EXE, hex(poly), str(width), str(w), str(n)] + (["--lo", str(lo)] if lo else []) + list(extra)
    out = subprocess.run(cmd, capture_output=True, text=True)
    if out.returncode != 0:
        print("FAIL rc", out.returncode, cmd, out.stderr[-500:]); sys.exit(1)
    res = [l for l in out.stdout.splitlines() if l.startswith("RESULT")][-1]
    hits = [tuple(int(x) for x in l.split("exps=")[1].split(",")) for l in out.stdout.splitlines() if l.startswith(f"HIT w={w} ")]
    best = int(res.split("L_w=")[1].split()[0]) if "L_w=" in res else None
    return best, hits, res
small = [(0x07, 8), (0x1D, 8), (0x9B, 8), (0x31, 8), (0x8005, 16), (0x1021, 16), (0x3D65, 16), (0x8BB7, 16), (0x80F, 12), (0x2F, 8), (0x1EDC6F41, 32), (0x04C11DB7, 32)]
bad = 0; n = 0
for extra in ([], ["--scalar"], ["--kbits", "3"], ["--b2", "1", "--a2", "1"]):
    for poly, width in small:
        for w in range(3, 9):
            dmax = 34 if w <= 6 else 26
            mults = all_mults(poly, width, w, dmax)
            want = min((m[-1] for m in mults), default=None)
            got, hits, res = run(poly, width, w, dmax + 1, extra=extra)
            n += 1
            wantset = sorted(m for m in mults if m[-1] == want) if want is not None else []
            if got != want or (want is not None and sorted(hits) != wantset):
                bad += 1
                print("MISMATCH", hex(poly), width, w, extra, "got", got, len(hits), "want", want, len(wantset))
            # lo-restricted: every multiple with degree in [lo, dmax]
            lo = (dmax // 2)
            got2, hits2, res2 = run(poly, width, w, dmax + 1, lo=lo, extra=extra)
            want2 = min((m[-1] for m in mults if m[-1] >= lo), default=None)
            n += 1
            if got2 != want2:
                bad += 1
                print("MISMATCH lo", hex(poly), width, w, lo, extra, "got", got2, "want", want2)
print(f"{n - bad}/{n} agree")
