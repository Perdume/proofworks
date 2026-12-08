#!/usr/bin/env python3
"""Write the baseline kernels in crates/medianet/kernels/ from published networks.

  sort3/5/7      optimal-size sorting networks (Knuth TAOCP 5.3.4; Dobbelaere list)
  median{3..25}  smallest-cost median networks from Dobbelaere's list (see data/)
  sel3x3         classic median of 3 sorted columns: med3(max lows, med3 mids, min highs)

Search results (sel5x5, sel7x7, exact programs) are written by their own tools.
Every file is checked here with the Python bitset verifier and again by `make verify`.
"""
import json, os, sys

HERE = os.path.dirname(__file__)
sys.path.insert(0, HERE)
from mmlib import Prog, from_ce  # noqa: E402
from selnet import SORTNETS  # noqa: E402

OUT = os.path.join(HERE, "..", "..", "..", "crates", "medianet", "kernels")
DATA = json.load(open(os.path.join(HERE, "..", "data", "dobbelaere_median.json")))


def write(name, p):
    # the Python bitset check enumerates the care set eagerly; n = 25 plain inputs is left
    # to the Rust verifier (make verify), which streams 2^25 vectors in ~0.1 s
    if p.pre is not None or p.n <= 16:
        assert p.verify(), name
    open(os.path.join(OUT, name + ".mm"), "w").write(p.to_text())
    print(f"{name}: n={p.n} live={p.live_ops()} instrs={len(p.instrs)}")


def main():
    for k in (3, 5, 7):
        write(f"sort{k}", from_ce(k, SORTNETS[k], f"sort{k}", spec="sort",
                                  comments=[f"Sorting network on {k} inputs, {len(SORTNETS[k])} compare-exchanges "
                                            "(optimal size; Knuth TAOCP 5.3.4, Dobbelaere's list)."]))
    for n in (3, 5, 7, 9, 25):
        nets = DATA["networks"][str(n)]
        net = min(nets, key=lambda x: (x["cost"], x["ce"]))
        write(f"median{n}", from_ce(n, [tuple(p) for p in net["pairs"]], f"median{n}-dobbelaere", comments=[
            f"Median network on {n} inputs: {net['ce']} CE, depth {net['depth']}, cost {net['cost']}.",
            f"Source: {DATA['source']} (page of {DATA['page_updated']}).",
        ] + (["Same network as OpenCV 4.x median_blur.simd.hpp 5x5 (\"146 min/max\")."] if n == 25 else [])))
    # sel3x3: inputs column-major, column c rank j = 3c + j
    I = []
    nxt = [9]

    def op(kind, a, b):
        d = nxt[0]; nxt[0] += 1
        I.append((a, b, d, None) if kind == "min" else (a, b, None, d))
        return d

    def med3(x, y, z):
        lo, hi = op("min", x, y), op("max", x, y)
        return op("max", lo, op("min", hi, z))

    lo = op("max", op("max", 0, 3), 6)
    hi = op("min", op("min", 2, 5), 8)
    mid = med3(1, 4, 7)
    out = med3(lo, mid, hi)
    write("sel3x3", Prog(9, I, [out], "sel3x3-classic", (3, 3), "median", [
        "Median of 3 sorted columns of height 3 (column-major, each column ascending):",
        "med3(max of column minima, med3 of column medians, min of column maxima).",
        "Classic construction (e.g. Smith, Xilinx Xcell 23, 1996)."]))


if __name__ == "__main__":
    main()
