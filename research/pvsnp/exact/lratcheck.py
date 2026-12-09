#!/usr/bin/env python3
"""Small independent LRAT checker (RUP steps only), for the quick gate.

usage: lratcheck.py FORMULA.cnf PROOF.lrat   -> prints "s VERIFIED" or "s FAILED ..."

It shares no code with drat-trim's lrat-check. Every added clause must follow
by unit propagation along its hints, in order, ending in a conflict; deletion
lines only drop clauses. The proof must add the empty clause. RAT steps
(negative hints) are refused: CaDiCaL's LRAT output for these formulas has none.
"""
import sys


def parse_cnf(path):
    clauses = {}
    cid = 0
    cur = []
    with open(path) as fh:
        for line in fh:
            if not line.strip() or line[0] in "cp":
                continue
            for tok in line.split():
                x = int(tok)
                if x == 0:
                    cid += 1
                    clauses[cid] = cur
                    cur = []
                else:
                    cur.append(x)
    if cur:
        raise ValueError("unterminated clause in CNF")
    return clauses


def check(cnf_path, proof_path):
    db = parse_cnf(cnf_path)
    last_id = max(db) if db else 0
    with open(proof_path) as fh:
        for lineno, line in enumerate(fh, 1):
            toks = line.split()
            if not toks:
                continue
            cid = int(toks[0])
            if toks[1] == "d":
                for t in toks[2:]:
                    x = int(t)
                    if x == 0:
                        break
                    db.pop(x, None)
                continue
            if cid <= last_id:
                return f"line {lineno}: id {cid} not increasing"
            nums = [int(t) for t in toks[1:]]
            z = nums.index(0)
            lits, hints = nums[:z], nums[z + 1:]
            if not hints or hints[-1] != 0:
                return f"line {lineno}: hints not terminated"
            hints = hints[:-1]
            assign = {}
            for l in lits:
                if assign.get(-l):
                    break  # tautology: trivially implied
                assign[-l] = True
            else:
                conflict = False
                for h in hints:
                    if h <= 0:
                        return f"line {lineno}: RAT hint {h} not supported"
                    c = db.get(h)
                    if c is None:
                        return f"line {lineno}: hint {h} not in database"
                    unassigned = []
                    sat = False
                    for l in c:
                        if assign.get(l):
                            sat = True
                            break
                        if not assign.get(-l):
                            unassigned.append(l)
                    if sat:
                        return f"line {lineno}: hint {h} is satisfied"
                    if not unassigned:
                        conflict = True
                        break
                    if len(unassigned) > 1:
                        return f"line {lineno}: hint {h} is not unit"
                    assign[unassigned[0]] = True
                if not conflict:
                    return f"line {lineno}: no conflict for clause {cid}"
            db[cid] = lits
            last_id = cid
            if not lits:
                return "VERIFIED"
    return "empty clause not derived"


if __name__ == "__main__":
    r = check(sys.argv[1], sys.argv[2])
    print("s VERIFIED" if r == "VERIFIED" else "s FAILED " + r)
    sys.exit(0 if r == "VERIFIED" else 1)
