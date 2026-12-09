#!/usr/bin/env python3
"""Large-neighbourhood search for SCA(N; 3, v): keep row 0 (the identity)
and all but k of the other rows of an annealing state, and ask a SAT solver
for the k free rows. A SAT answer is a complete array; UNSAT for every
choice of k rows means no array lies within k rows of that state.

  lns.py CNF_NOLEX STATE K [--limit SECONDS]

CNF_NOLEX comes from `sca_cnf.py N v --lex none`; STATE is an annealing
best state (SCA_WRITE_BEST=1 sca_anneal ...), row 0 the identity.
"""
import itertools
import json
import sys
import time

from pysat.formula import CNF
from pysat.solvers import Solver


def main():
    cnf_path, state_path, k = sys.argv[1], sys.argv[2], int(sys.argv[3])
    limit = float(sys.argv[sys.argv.index("--limit") + 1]) if "--limit" in sys.argv else 1e9
    meta = json.load(open(cnf_path + ".map"))
    N, v, X = meta["N"], meta["v"], meta["x"]
    rows = [list(map(int, l.split())) for l in open(state_path) if l.strip()]
    assert rows[0] == list(range(v)), "row 0 must be the identity"
    assert len(rows) == N
    s = Solver(name="cadical195", bootstrap_with=CNF(from_file=cnf_path).clauses)
    t0 = time.time()
    tried = 0
    for free in itertools.combinations(range(1, N), k):
        if time.time() - t0 > limit:
            print(f"stopped after {tried} neighbourhoods ({limit} s)")
            return 2
        assume = []
        for r in range(1, N):
            if r in free:
                continue
            pos = {e: i for i, e in enumerate(rows[r])}
            for a in range(v):
                for b in range(a + 1, v):
                    var = X[f"{r},{a},{b}"]
                    assume.append(var if pos[a] < pos[b] else -var)
        tried += 1
        if s.solve(assumptions=assume):
            m = s.get_model()
            print(f"SAT with free rows {free}")
            out = []
            for r in range(N):
                if r == 0:
                    out.append(list(range(v)))
                    continue
                cnt = [0] * v
                for a in range(v):
                    for b in range(a + 1, v):
                        if m[X[f"{r},{a},{b}"] - 1] > 0:
                            cnt[b] += 1
                        else:
                            cnt[a] += 1
                out.append(sorted(range(v), key=lambda e: cnt[e]))
            for r in out:
                print(" ".join(map(str, r)))
            return 0
    print(f"UNSAT for all {tried} choices of {k} free rows ({time.time() - t0:.1f} s)")
    return 1


if __name__ == "__main__":
    sys.exit(main())
