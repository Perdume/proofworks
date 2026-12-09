"""Drive hdsearch: for each (poly, weight) grow the bound N until the shortest
weight-w multiple is found, keep the log, and write the witness file.

    python3 run_search.py HDSEARCH NAME POLY WIDTH W N0 [growth] [max_N]

N0 is the first bound tried; on "none below N" the bound grows by `growth`
(default 1.15) up to max_N. The witness file witnesses/<NAME>_w<W>.txt gets
the exponent list of the minimum-degree multiple and the exhaustive bound.
Every run is appended to logs/<NAME>_w<W>.log, misses included: a miss is a
lower bound (no weight-W multiple of degree < N).
"""
import datetime
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))


def main():
    exe, name, poly, width, w, n0 = sys.argv[1:7]
    growth = float(sys.argv[7]) if len(sys.argv) > 7 else 1.15
    nmax = int(float(sys.argv[8])) if len(sys.argv) > 8 else 10**12
    w = int(w)
    n = int(float(n0))
    log = os.path.join(here, "logs", f"{name}_w{w}.log")
    crt = os.path.basename(exe).startswith("crtlog")
    zech = os.path.basename(exe).startswith("zech")
    mode = "crtlog" if crt else "zech" if zech else ("tri" if w == 3 else "mitm")
    while True:
        if zech:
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
            with open(os.path.join(here, "witnesses", f"{name}_w{w}.txt"), "w") as f:
                f.write(f"# {name}: shortest weight-{w} multiple of the CRC polynomial\n")
                f.write(f"# found by: {' '.join(os.path.basename(c) if i == 0 else c for i, c in enumerate(cmd))}  ({start}, {secs} s)\n")
                f.write(f"# exhaustive: every weight-{w} multiple with lowest term x^0 and degree < {n} was enumerated;\n")
                f.write(f"# the minimum degree among them is {d}, so a {w}-bit error is undetected from data length {d - int(width) + 1} bits\n")
                f.write(f"poly={poly} width={width} weight={w} degree={d} bound={n}\n")
                for h in hits:
                    f.write("exps=" + h.split("exps=")[1] + "\n")
            return
        if n >= nmax:
            print(f"{name} w={w}: stopped at N={n} (lower bound only)", flush=True)
            return
        n = min(nmax, int(n * growth) + 1)


main()
