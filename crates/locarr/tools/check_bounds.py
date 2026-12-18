#!/usr/bin/env python3
"""Gate for research/locarr/bounds.tsv (the bounds table of OP-13).

Columns: spec levels lower lower_source upper upper_source prev_lower prev_upper prev_source status checked
  * lower <= upper; status is "exact" iff lower == upper, else "open";
  * every lower bound is at least the counting bound printed by `locarr bound`;
    a row whose lower_source is "counting" must equal it;
  * an upper_source that is a path (catalog/...) names a certificate in crates/locarr
    whose header has exactly `upper` rows and the row's levels;
  * an upper bound credited to this work (a catalog path) that is below prev_upper must
    also be listed in records.toml;
  * a lower_source sat:k<K>n<N> names an UNSAT claim for K columns and N rows in
    catalog/exact/claims.tsv (check_exact.py checks the claim itself), K is the row's k
    and lower is N + 1;
  * a lower_source monotone:<k'> names an earlier row of the same levels and t with
    k' < k and the same lower bound (an array with k columns contains one with k').

usage: check_bounds.py bounds.tsv path/to/locarr
"""
import os
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
crate = os.path.dirname(here)


def expand(levels):
    out = []
    for tok in levels.replace(",", " ").split():
        if "^" in tok:
            v, n = tok.split("^")
            out += [int(v)] * int(n)
        else:
            out.append(int(tok))
    return out


def main():
    table, binary = sys.argv[1], sys.argv[2]
    recs = open(os.path.join(crate, "records.toml"), encoding="utf-8").read()
    claims = set()
    for line in open(os.path.join(crate, "catalog", "exact", "claims.tsv"), encoding="utf-8"):
        c = line.rstrip("\n").split("\t")
        if len(c) > 3 and c[2] == "UNSAT" and c[0].isdigit():
            claims.add((int(c[0]), int(c[1])))
    lowers = {}
    fail, n = [], 0
    for line in open(table, encoding="utf-8"):
        if not line.strip() or line.startswith("#") or line.startswith("spec\t"):
            continue
        c = line.rstrip("\n").split("\t")
        if len(c) != 11:
            fail.append(f"bad line ({len(c)} columns): {line.strip()}")
            continue
        spec, levels, lower, lsrc, upper, usrc, plo, pup, psrc, status, checked = c
        n += 1
        lower, upper = int(lower), int(upper)
        tag = f"{spec} {levels}"
        if lower > upper:
            fail.append(f"{tag}: lower {lower} > upper {upper}")
        if (status == "exact") != (lower == upper) or status not in ("exact", "open"):
            fail.append(f"{tag}: status {status} with bounds {lower}..{upper}")
        t = spec.rsplit(",", 1)[1].rstrip(")")
        exact_flag = [] if "bar" in spec else ["--exact"]
        out = subprocess.run([binary, "bound", "--levels", levels, "-t", t] + exact_flag, capture_output=True, text=True)
        cb = int(out.stdout.split("at least ")[1].split()[0])
        if lower < cb:
            fail.append(f"{tag}: lower {lower} is below the counting bound {cb}")
        if lsrc == "counting" and lower != cb:
            fail.append(f"{tag}: lower {lower} credited to counting, but the counting bound is {cb}")
        lv_all = expand(levels)
        kcols, v = len(lv_all), (lv_all[0] if len(set(lv_all)) == 1 else None)
        if lsrc.startswith("sat:"):
            ck = lsrc[len("sat:"):]
            ok = ck.startswith("k") and "n" in ck and v == 2
            if ok:
                kk, nn = ck[1:].split("n", 1)
                ok = kk.isdigit() and nn.isdigit() and (int(kk), int(nn)) in claims \
                    and int(kk) == kcols and lower == int(nn) + 1
            if not ok:
                fail.append(f"{tag}: lower {lower} credited to {lsrc}, which is not an UNSAT claim for "
                            f"{kcols} columns and {lower - 1} rows in catalog/exact/claims.tsv")
        if lsrc.startswith("monotone:"):
            k2 = lsrc[len("monotone:"):]
            prev = lowers.get((spec, v, int(k2))) if k2.isdigit() else None
            if v is None or prev is None or int(k2) >= kcols or prev != lower:
                fail.append(f"{tag}: lower {lower} credited to {lsrc}, but no earlier row with "
                            f"{k2} columns has that lower bound")
        if v is not None:
            lowers[(spec, v, kcols)] = lower
        if usrc.startswith("catalog/"):
            p = os.path.join(crate, usrc)
            if not os.path.exists(p):
                fail.append(f"{tag}: certificate {usrc} missing")
                continue
            hdr = lv = None
            for l in open(p):
                tok = l.split("#")[0].split()
                if tok and tok[0] == "la":
                    hdr = tok
                if tok and tok[0] == "levels":
                    lv = [int(x) for x in tok[1:]]
                    break
            if hdr is None or int(hdr[1]) != upper or lv != expand(levels):
                fail.append(f"{tag}: certificate {usrc} is not a {upper}-row array for {levels}")
            if pup.isdigit() and upper < int(pup) and usrc not in recs:
                fail.append(f"{tag}: improves {pup} -> {upper} but {usrc} is not in records.toml")
    print(f"bounds: {n} rows")
    if fail:
        for f in fail:
            print("FAIL " + f)
        sys.exit(1)
    print("gate: bounds table consistent with certificates, counting bounds and records")


if __name__ == "__main__":
    main()
