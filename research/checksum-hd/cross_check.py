"""Cross-check the Rust search (hdsearch) against two Python searches.

    python3 -I cross_check.py HDSEARCH [--full]

1. Brute force: for small CRCs (widths 8 to 16) every (w-1)-subset of
   [1, D] is enumerated with itertools for D up to 40 and w <= 5; the
   smallest D with a weight-w multiple must equal hdsearch's L_w.
2. Incremental table search in Python (not the Rust code): for the CRC-64
   polynomials and CRC-32, L_w for w <= 4 (w <= 5 with --full) below 2,000
   bits (and CRC-32's known 3006 for w = 4), compared with hdsearch.
3. Koopman's published values reproduced by hdsearch: CRC-32 and CRC-32C lists
   (and with --full Jones HD=6, ECMA HD=5).
4. The specialised engines (crtlog, zech) against hdsearch and Koopman.
5. hdfast against hdsearch on 32-bit CRCs, weights 4 to 12, and its --lo
   continuation: a run over [LO, N) finds what one run over [0, N) finds,
   and a run below the minimum finds nothing (hdfast_brute.py compares it
   with brute force on 12 small CRCs).
Exit 1 on any disagreement.
"""
import itertools
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gf2  # noqa: E402

EXE = sys.argv[1]
FULL = "--full" in sys.argv
fails = 0


def syndromes(poly, width, n):
    g = (1 << width) | poly
    out = [1]
    for _ in range(n - 1):
        v = out[-1] << 1
        if v >> width:
            v ^= g
        out.append(v)
    return out


def brute(poly, width, w, dmax):
    s = syndromes(poly, width, dmax + 1)
    for d in range(1, dmax + 1):
        t = 1 ^ s[d]
        for c in itertools.combinations(range(1, d), w - 2):
            v = t
            for i in c:
                v ^= s[i]
            if v == 0:
                return d
    return None


def incremental(poly, width, w, n):
    """Smallest D < n with a weight-w multiple {0} + X + Y + {D}, |X| = (w-1)//2."""
    s = syndromes(poly, width, n)
    a = (w - 1) // 2
    b = w - 1 - a
    table = {}
    if a == 0:
        table[1] = [()]
    for d in range(1, n):
        for ys in itertools.combinations(range(1, d), b - 1):
            v = s[d]
            for y in ys:
                v ^= s[y]
            for xs in table.get(v, ()):
                if not set(xs) & set(ys):
                    return d
        if a >= 1:
            for xs in itertools.combinations(range(1, d), a - 1):
                v = 1 ^ s[d]
                for x in xs:
                    v ^= s[x]
                table.setdefault(v, []).append(xs + (d,))
    return None


def rust(poly, width, w, n):
    mode = ["tri", hex(poly), str(width), str(n)] if w == 3 else ["mitm", hex(poly), str(width), str(w), str(n)]
    if w == 2:
        s = syndromes(poly, width, n)
        return next((i for i in range(1, n) if s[i] == 1), None)
    out = subprocess.run([EXE] + mode, capture_output=True, text=True).stdout
    res = [l for l in out.splitlines() if l.startswith("RESULT")][-1]
    return int(res.split("L_w=")[1].split()[0]) if "L_w=" in res else None


def same(label, got, want):
    global fails
    if got != want:
        fails += 1
        print(f"MISMATCH {label}: hdsearch {got}, reference {want}")
        return False
    return True


# 1. brute force
small = [(0x07, 8), (0x1D, 8), (0x9B, 8), (0x31, 8), (0x8005, 16), (0x1021, 16), (0x3D65, 16), (0x8BB7, 16), (0x80F, 12)]
n1 = 0
for poly, width in small:
    for w in range(3, 6):
        dmax = 40
        want = brute(poly, width, w, dmax)
        got = rust(poly, width, w, dmax + 1)
        n1 += same(f"brute poly={poly:#x}/{width} w={w}", got, want)
print(f"brute force: {n1}/{len(small) * 3} (poly, w) pairs agree (every subset up to degree 40)")

# 2. incremental table search in Python
big = [(0xAD93D23594C935A9, 64), (0xAD93D23594C93659, 64), (0x42F0E1EBA9EA3693, 64), (0x1B, 64), (0x04C11DB7, 32), (0x1EDC6F41, 32)]
n2 = 0
tot = 0
for poly, width in big:
    for w in range(2, 6 if FULL else 5):
        n = 2000 if w <= 4 else 600
        want = incremental(poly, width, w, n)
        got = rust(poly, width, w, n)
        tot += 1
        n2 += same(f"incremental poly={poly:#x} w={w} n={n}", got, want)
want = incremental(0x04C11DB7, 32, 4, 3100)
tot += 1
n2 += same("incremental crc32 w=4 n=3100", rust(0x04C11DB7, 32, 4, 3100), want)
print(f"python incremental: {n2}/{tot} agree (CRC-64 x4, CRC-32, CRC-32C; w<=4 below 2000 bits; CRC-32 w=4 = {want})")

# 3. Koopman's published lists
known = {
    (0x04C11DB7, 32): [4294967263, 91607, 2974, 268, 171, 91, 57, 34, 21, 12, 10, 10, 10],
    (0x1EDC6F41, 32): [2147483615, 2147483615, 5243, 5243, 177, 177, 47, 47, 20, 20, 8, 8, 6, 6, 1, 1],
}
n3 = 0
tot3 = 0
for (poly, width), lst in known.items():
    g = (1 << width) | poly
    even_only = bin(g).count("1") % 2 == 0  # (x+1) divides g: no odd-weight multiple
    best = gf2.order(g)  # weight 2: x^order + 1
    for h in range(3, 3 + len(lst)):
        w = h - 1
        if w >= 3 and not (even_only and w % 2 == 1):
            lw = rust(poly, width, w, min(lst[h - 3] + width + 2, best))
            if lw is not None:
                best = min(best, lw)
        tot3 += 1
        n3 += same(f"koopman poly={poly:#x} HD={h}", best - width, lst[h - 3])
if FULL:
    for label, poly, w, n, want in (("Jones HD=6", 0xAD93D23594C935A9, 5, 76500, 76349), ("ECMA HD=5", 0x42F0E1EBA9EA3693, 4, 126800, 126701)):
        tot3 += 1
        lw = rust(poly, 64, w, n)
        n3 += same(label, None if lw is None else lw - 64, want)
print(f"koopman lists: {n3}/{tot3} entries reproduced")

# 4. the two specialised engines against hdsearch (and Koopman)
bindir = os.path.dirname(EXE)
crt = os.path.join(bindir, "crtlog")
zech = os.path.join(bindir, "zech")


def run_l(cmd):
    out = subprocess.run(cmd, capture_output=True, text=True).stdout
    res = [l for l in out.splitlines() if l.startswith("RESULT")][-1]
    return int(res.split("L_w=")[1].split()[0]) if "L_w=" in res else None


n4 = 0
tot4 = 0
# (x+1)^2 * two primitive degree-15 factors, width 32 (crtlog needs factors <= 24)
for poly in (0x402D00FF, 0x40690A5F):
    for w, n in ((4, 3000), (6, 400), (8, 120), (10, 80)):
        tot4 += 1
        n4 += same(f"crtlog poly={poly:#x} w={w}", run_l([crt, hex(poly), str(w), str(n), "4", "1", "32"]), rust(poly, 32, w, n))
# ECMA's weight-4 length, Koopman HD=5: 126701 (+64)
tot4 += 1
n4 += same("crtlog ECMA w=4", run_l([crt, "0x42f0e1eba9ea3693", "4", "126800", "4", "1"]), 126701 + 64)
# Jones weight-4 length by GF(2^64) logarithms, Koopman HD=5: 1626758 (+64)
tot4 += 1
n4 += same("zech Jones w=4", run_l([zech, "0xad93d23594c935a9", "4", "1626900", "4"]), 1626758 + 64)
print(f"specialised engines: {n4}/{tot4} agree (crtlog vs hdsearch on 32-bit (x+1)^2*p15*q15, ECMA HD=5, zech Jones HD=5)")

# 5. hdfast against hdsearch, and the --lo continuation
fast = os.path.join(bindir, "hdfast")


def fast_l(poly, width, w, n, lo=None):
    return run_l([fast, hex(poly), str(width), str(w), str(n)] + (["--lo", str(lo)] if lo else []))


n5 = 0
tot5 = 0
# bounds just above the minimum (Koopman's CRC-32 and CRC-32C rows give L_w), so
# every run is short and finds few multiples; odd weights of CRC-32C do not exist
cases = [(0x04C11DB7, 32, w, n) for w, n in ((4, 3010), (5, 303), (6, 206), (7, 126), (8, 92), (9, 69), (10, 56), (11, 47), (12, 45))]
cases += [(0x1EDC6F41, 32, w, n) for w, n in ((4, 5280), (6, 212), (8, 82), (10, 55), (12, 43))]
cases += [(0x402D00FF, 32, w, n) for w, n in ((4, 3000), (6, 400), (8, 120), (10, 80))]
for poly, width, w, n in cases:
    want = rust(poly, width, w, n)
    tot5 += 1
    n5 += same(f"hdfast poly={poly:#x} w={w} n={n}", fast_l(poly, width, w, n), want)
    if want is not None and want - 8 > w:
        tot5 += 3
        n5 += same(f"hdfast --lo poly={poly:#x} w={w} [{want - 8}, {want + 3})", fast_l(poly, width, w, want + 3, want - 8), want)
        n5 += same(f"hdfast one-degree chunk poly={poly:#x} w={w} [{want}, {want + 1})", fast_l(poly, width, w, want + 1, want), want)
        n5 += same(f"hdfast below the minimum poly={poly:#x} w={w} n={want}", fast_l(poly, width, w, want), None)
print(f"hdfast: {n5}/{tot5} agree (vs hdsearch on CRC-32, CRC-32C, (x+1)^2*p15*q15; --lo continuation)")
sys.exit(1 if fails else 0)
