"""Drive a search program: for each (poly, weight) grow the bound N until the
shortest weight-w multiple is found, keep the log, and write the witness file.

    python3 run_search.py PROGRAM NAME POLY WIDTH W N0 [growth] [max_N]

PROGRAM is hdsearch, crtlog, zech or hdfast (by its file name). N0 is the
first bound tried; on "none below N" the bound grows by `growth` (default
1.15) up to max_N. The witness file witnesses/<NAME>_w<W>.txt gets the
exponent list of the minimum-degree multiple and the exhaustive bound.
Every run is appended to logs/<NAME>_w<W>.log, misses included: a miss is a
lower bound (no weight-W multiple of degree < N).

hdfast continues from what the log already proves (logcov.coverage): each
run enumerates only the new degrees [LO, N) with --lo LO, so a long search
is a chain of short runs that each leave a log entry. Its witness file is
written only when the logged runs together cover every degree below N.
A run's N is also capped (fast_cap) so that hdfast keeps a fast table split.
"""
import datetime
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
from logcov import coverage  # noqa: E402


def fast_split(w, lo, n, mem):
    """(a1, b1): the outer sizes hdfast's own table sizing picks for a run [lo, n) (see its
    main(): entries of 14 bytes; V, the inner table of Y, gets the largest size within 80%
    of --mem; Q, the inner table of X, the largest within what V leaves)."""
    from math import comb
    a = (w - 1) // 2
    b = w - 1 - a
    vlo = lo if lo > w - 1 else 0
    budget = mem * 1e9

    def count(m, low):
        return comb(n - 1, m) - (comb(low - 1, m) if low > 1 else 0)

    def fits(c, room):
        return c < 2**32 - 1 and c * 14 <= room

    b2 = b
    while b2 > 1 and not fits(count(b2, vlo), 0.8 * budget):
        b2 -= 1
    vbytes = count(b2, vlo) * 14
    a2 = a
    while a2 > 1 and not (a2 == b2 and vlo == 0) and not fits(count(a2, 0), budget - vbytes):
        a2 -= 1
    return a - a2, b - b2


def fast_cap(w, lo, n):
    """The largest N' <= n (but > lo) for which hdfast keeps at most two outer positions on
    each side (a1, b1 <= 2). With a third one every one of the 2^kbits partitions visits
    about C(N, 3) buckets instead of C(N, 2): the ECMA weight-16 run [107, 113) fell back
    to b1 = 3 and took 3,295 s, 3.7 times longer per probe than [101, 107), and [122, 125)
    to a1 = 3. Only the chunk size changes; the runs and the log are the same."""
    args = os.environ.get("HD_FAST_ARGS", "").split()
    mem = float(args[args.index("--mem") + 1]) if "--mem" in args else 11.0
    while n > lo + 1 and max(fast_split(w, lo, n, mem)) > 2:
        n -= 1
    return n


def main():
    exe, name, poly, width, w, n0 = sys.argv[1:7]
    growth = float(sys.argv[7]) if len(sys.argv) > 7 else 1.15
    nmax = int(float(sys.argv[8])) if len(sys.argv) > 8 else 10**12
    w = int(w)
    n = int(float(n0))
    log = os.path.join(here, "logs", f"{name}_w{w}.log")
    crt = os.path.basename(exe).startswith("crtlog")
    zech = os.path.basename(exe).startswith("zech")
    fast = os.path.basename(exe).startswith("hdfast")
    mode = "crtlog" if crt else "zech" if zech else "hdfast" if fast else ("tri" if w == 3 else "mitm")
    lo = w - 1
    if fast:
        lo, best = coverage(log, w)
        if best is not None and lo >= best:
            print(f"{name} w={w}: already exact in the log (L_w={best})", flush=True)
            return
        # resume with a full growth step, not a one-degree chunk [lo, lo + 1)
        n = max(n, int(lo * growth) + 1)
    while True:
        if fast:
            n = fast_cap(w, lo, n)
            cmd = [exe, poly, width, str(w), str(n)] + (["--lo", str(lo)] if lo > w - 1 else [])
            if os.environ.get("HD_FAST_ARGS"):
                cmd += os.environ["HD_FAST_ARGS"].split()
        elif zech:
            cmd = [exe, poly, str(w), str(n), "4"]
        elif mode == "tri":
            cmd = [exe, "tri", poly, width, str(n), "4", os.environ.get("HD_TRI_MEM", "3")]
        elif crt:
            from math import comb
            recs = comb(n - 1, (w - 2) // 2)
            passes = max(1, -(-recs * 24 // 3_500_000_000))
            cmd = [exe, poly, str(w), str(n), "4", str(passes), width]
        else:
            cmd = [exe, mode, poly, width, str(w), str(n)]
        start = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        p = subprocess.run(cmd, capture_output=True, text=True)
        with open(log, "a") as f:
            f.write(f"### {start} $ {' '.join(os.path.basename(c) if i == 0 else c for i, c in enumerate(cmd))}\n")
            f.write("".join(l + "\n" for l in p.stderr.splitlines() if not l.startswith("  ")))
            f.write(p.stdout)
        if p.returncode != 0:
            print(f"{name} w={w} N={n}: hdsearch failed ({p.returncode})", flush=True)
            sys.exit(1)
        res = [l for l in p.stdout.splitlines() if l.startswith("RESULT")][-1]
        print(f"{name} w={w}: {res}", flush=True)
        if "L_w=" in res:
            d = int(res.split("L_w=")[1].split()[0])
            hits = [l for l in p.stdout.splitlines() if l.startswith(f"HIT w={w} D={d} ")]
            secs = res.split("secs=")[1].split()[0]
            if fast:
                cov, best = coverage(log, w)
                assert best == d and cov == d, f"log coverage {cov} does not reach the found degree {d}"
            with open(os.path.join(here, "witnesses", f"{name}_w{w}.txt"), "w") as f:
                f.write(f"# {name}: shortest weight-{w} multiple of the CRC polynomial\n")
                f.write(f"# found by: {' '.join(os.path.basename(c) if i == 0 else c for i, c in enumerate(cmd))}  ({start}, {secs} s)\n")
                if fast and lo > w - 1:
                    f.write(f"# degrees below {lo} were covered by the earlier runs in logs/{name}_w{w}.log (none found there)\n")
                f.write(f"# exhaustive: every weight-{w} multiple with lowest term x^0 and degree < {n} was enumerated;\n")
                f.write(f"# the minimum degree among them is {d}, so a {w}-bit error is undetected from data length {d - int(width) + 1} bits\n")
                f.write(f"poly={poly} width={width} weight={w} degree={d} bound={n}\n")
                for h in hits:
                    f.write("exps=" + h.split("exps=")[1] + "\n")
            return
        if n >= nmax:
            print(f"{name} w={w}: stopped at N={n} (lower bound only)", flush=True)
            return
        if fast:
            lo = n
        n = min(nmax, int(n * growth) + 1)


main()
