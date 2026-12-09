#!/usr/bin/env python3
"""Independent checker and SAT-model decoder for sequence covering arrays.

  sca_check.py verify FILE [--t 3]
      FILE: one row per line, events separated by spaces or commas.
      Checks every row is a permutation of the same event set and that every
      ordered t-tuple of distinct events is a subsequence of some row.
  sca_check.py decode CNF.map SOLVER_OUTPUT [-o ROWS]
      Reads a kissat/cadical model ("v ..." lines) and prints the rows.

The verifier uses only position tables: for each row, pos[e]; a tuple is
covered iff positions are increasing in some row. Exit code 0 = valid.
"""
import itertools
import json
import sys


def read_rows(path):
    rows = []
    with open(path) as f:
        for line in f:
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            rows.append([tok for tok in line.replace(",", " ").split()])
    return rows


def verify(rows, t):
    if not rows:
        return False, "no rows"
    events = sorted(rows[0])
    if len(set(events)) != len(events):
        return False, "row 0 repeats an event"
    for i, r in enumerate(rows):
        if sorted(r) != events:
            return False, f"row {i} is not a permutation of row 0's events"
    pos = [{e: k for k, e in enumerate(r)} for r in rows]
    missing = 0
    first = None
    for tup in itertools.permutations(events, t):
        if not any(all(p[tup[i]] < p[tup[i + 1]] for i in range(t - 1))
                   for p in pos):
            missing += 1
            if first is None:
                first = tup
    if missing:
        return False, f"{missing} uncovered {t}-tuples, e.g. {first}"
    return True, f"N={len(rows)} v={len(events)} t={t}: all " \
                 f"{len(list(itertools.permutations(events, t)))} tuples covered"


def decode(mapfile, outfile):
    meta = json.load(open(mapfile))
    N, v = meta["N"], meta["v"]
    val = {}
    for line in open(outfile):
        if line.startswith("v "):
            for tok in line.split()[1:]:
                k = int(tok)
                if k:
                    val[abs(k)] = k > 0
    rows = [list(range(v))]
    for r in range(1, N):
        before_count = [0] * v
        for a in range(v):
            for b in range(a + 1, v):
                var = meta["x"][f"{r},{a},{b}"]
                if val.get(var, False):
                    before_count[b] += 1  # a before b
                else:
                    before_count[a] += 1
        row = sorted(range(v), key=lambda e: before_count[e])
        assert sorted(before_count) == list(range(v)), "not a linear order"
        rows.append(row)
    return rows


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        sys.exit(2)
    cmd = sys.argv[1]
    if cmd == "verify":
        t = 3
        if "--t" in sys.argv:
            t = int(sys.argv[sys.argv.index("--t") + 1])
        ok, msg = verify(read_rows(sys.argv[2]), t)
        print(("OK " if ok else "FAIL ") + msg)
        sys.exit(0 if ok else 1)
    if cmd == "decode":
        rows = decode(sys.argv[2], sys.argv[3])
        text = "\n".join(" ".join(map(str, r)) for r in rows) + "\n"
        if "-o" in sys.argv:
            open(sys.argv[sys.argv.index("-o") + 1], "w").write(text)
        sys.stdout.write(text)
        return
    print(__doc__)
    sys.exit(2)


if __name__ == "__main__":
    main()
