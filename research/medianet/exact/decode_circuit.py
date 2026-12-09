#!/usr/bin/env python3
"""Turn a SAT model of maj_cnf.py into a medianet .mm program and check it independently.

usage: decode_circuit.py MAP.json MODEL.txt [-o OUT.mm]
MODEL.txt is solver stdout ("v ..." lines, kissat/cadical format).
The check runs every 0-1 input (2^n), not only the care rows, so it does not trust the encoding.
"""
import argparse, itertools, json, sys


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("map")
    ap.add_argument("model")
    ap.add_argument("-o", "--out")
    a = ap.parse_args()
    meta = json.load(open(a.map))
    pos = set()
    for line in open(a.model):
        if line.startswith("v "):
            pos.update(int(v) for v in line.split()[1:] if int(v) > 0)
    n, g = meta["n"], meta["g"]
    prog = []
    for i in range(n, n + g):
        li = [int(k) for k, v in meta["l"][str(i)].items() if v in pos]
        ri = [int(k) for k, v in meta["r"][str(i)].items() if v in pos]
        assert len(li) == 1 and len(ri) == 1, (i, li, ri)
        op = "max" if meta["t"][str(i)] in pos else "min"
        prog.append((op, i, li[0], ri[0]))
    # independent check on all 2^n inputs
    k = meta.get("k", (n + 1) // 2)
    for bits in itertools.product((0, 1), repeat=n):
        v = list(bits) + [0] * g
        for op, d, p, q in prog:
            v[d] = (v[p] | v[q]) if op == "max" else (v[p] & v[q])
        assert v[n + g - 1] == (sum(bits) >= k), bits
    what = f"MAJ_{n} / median-of-{n}" if 2 * k == n + 1 else f"THR_{k}^{n} (k-th largest of {n}, k = {k})"
    lines = [f"# {what} min/max program with {g} ops, found by SAT exact synthesis",
             "# (research/medianet/exact/maj_cnf.py); checked on all 2^%d 0-1 inputs" % n,
             "medianet 1", f"name median{n}-exact{g}" if 2 * k == n + 1 else f"thr{k}of{n}-exact{g}", f"n {n}", f"live {g}"]
    lines += [f"{op} {d} {p} {q}" for op, d, p, q in prog]
    lines.append(f"out {n + g - 1}")
    text = "\n".join(lines) + "\n"
    if a.out:
        open(a.out, "w").write(text)
    sys.stdout.write(text)


if __name__ == "__main__":
    main()
