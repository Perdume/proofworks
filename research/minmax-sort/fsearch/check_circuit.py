#!/usr/bin/env python3
"""Independent check of a min/max program found by msearch (shares no code with it).

Input: the stdout of `msearch n N -k ranks` ("FOUND g" then one gate truth table per line, hex,
bit x = value on the 0-1 input whose bit i is input i). The script
  1. rebuilds each gate as min(a, b) or max(a, b) of two earlier values (inputs or gates),
  2. runs the program on every permutation of n distinct numbers and checks that, for every
     requested rank k, some gate returns the k-th largest value,
  3. prints the program.
usage: check_circuit.py n ranks FILE   (ranks: comma list, "all" = 1..n)
exit 0 iff the program is valid.
"""
import itertools, sys


def main():
    n = int(sys.argv[1])
    ranks = list(range(1, n + 1)) if sys.argv[2] == "all" else [int(k) for k in sys.argv[2].split(",")]
    lines = [ln.strip() for ln in open(sys.argv[3]) if ln.strip()]
    assert lines[0].startswith("FOUND"), "no circuit in file"
    gates = [int(h, 16) for h in lines[1:]]
    assert len(gates) == int(lines[0].split()[1])
    pts = 1 << n
    full = (1 << pts) - 1
    inputs = [sum(1 << x for x in range(pts) if x >> i & 1) for i in range(n)]
    vals = inputs[:]
    names = [f"x{i}" for i in range(n)]
    prog = []
    for gi, f in enumerate(gates):
        assert 0 < f < full, f"gate {gi} is constant"
        assert f not in vals, f"gate {gi} repeats an earlier value"
        how = None
        for a in range(len(vals)):
            for b in range(a + 1, len(vals)):
                if vals[a] & vals[b] == f:
                    how = ("min", a, b)
                elif vals[a] | vals[b] == f:
                    how = ("max", a, b)
                if how:
                    break
            if how:
                break
        assert how, f"gate {gi} is not min/max of two earlier values"
        prog.append(how)
        vals.append(f)
        names.append(f"g{gi + 1}")
    # run on all permutations of distinct values
    out = {}
    for perm in itertools.permutations(range(n)):
        v = list(perm)
        for op, a, b in prog:
            v.append(min(v[a], v[b]) if op == "min" else max(v[a], v[b]))
        srt = sorted(perm, reverse=True)
        for k in ranks:
            ok = {i for i in range(n, len(v)) if v[i] == srt[k - 1]}
            out[k] = ok if k not in out else out[k] & ok
    for k in ranks:
        assert out[k], f"no gate returns the {k}-th largest on every permutation"
    for gi, (op, a, b) in enumerate(prog):
        tag = [f"rank {k}" for k in ranks if n + gi in out[k]]
        print(f"g{gi + 1} = {op}({names[a]}, {names[b]})" + (f"   # {', '.join(tag)}" if tag else ""))
    print(f"OK: {len(prog)} min/max ops return ranks {ranks} of {n} values on all {len(list(itertools.permutations(range(n))))} orders")


if __name__ == "__main__":
    main()
