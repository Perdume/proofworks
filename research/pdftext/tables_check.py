# Table cells against the tables the fixtures were made from (P27's measure, and merged cells).
#
#   python3 -I research/pdftext/tables_check.py <pdftext binary> <dump dir> <truth.json>
#
# truth.json entries with "table" (a list of rows) are checked: the rows pdftext finds with as many
# cells as the truth's first row, in page order, against the truth rows (cells NFKC-folded and
# stripped). Entries with "merged" (rows of [text, row_span, col_span] with covered cells as null)
# are checked cell by cell, spans included, against the first lattice table of the file.
# Entries with "tables" give the number of lattice tables expected on page 1.
# Exit 1 unless every cell matches.
import os, sys, json, subprocess, unicodedata


def N(s): return unicodedata.normalize("NFKC", s).strip()


def cells(r):
    return [c if isinstance(c, str) else c["text"] for c in r]


def main():
    binary, d, truth = sys.argv[1], sys.argv[2], json.load(open(sys.argv[3], encoding="utf-8"))
    bad = 0
    for name, tr in sorted(truth.items()):
        dump = os.path.join(d, name[:-4] + ".dump")
        if not any(k in tr for k in ("table", "merged", "tables")) or not os.path.exists(dump): continue
        out = json.loads(subprocess.run([binary, "tables", "--json", dump], capture_output=True, check=True).stdout)
        tabs = out["tables"]
        if "table" in tr:
            tt = tr["table"]; w = len(tt[0])
            rows = [cells(r) for t in tabs for r in t["rows"] if len(r) == w and any(N(c) for c in cells(r))]
            got = sum(N(a) == N(b) for rt, ro in zip(tt, rows) for a, b in zip(rt, ro)); total = sum(len(r) for r in tt)
            modes = "/".join(sorted({t["mode"] for t in tabs}))
            ok = got == total and len(rows) >= len(tt)
            bad += not ok
            print(f"{name:26} {modes:8} cells {got}/{total} ({got / total * 100:.1f}%), rows {len(rows)}/{len(tt)}{'' if ok else '  MISMATCH'}")
            if not ok:
                for rt, ro in zip(tt, rows):
                    if [N(c) for c in rt] != [N(c) for c in ro]: print("   want", rt, "\n   got ", ro); break
        if "merged" in tr:
            lat = [t for t in tabs if t["mode"] == "lattice"]
            want = tr["merged"]; got_rows = lat[0]["rows"] if lat else []
            ok = len(got_rows) == len(want)
            nm = 0
            for rw, rg in zip(want, got_rows):
                ok &= len(rw) == len(rg)
                for cw, cg in zip(rw, rg):
                    g = (cg, 1, 1) if isinstance(cg, str) else (cg["text"], cg["rows"], cg["cols"])
                    if cw is None:
                        ok &= g[1] == 0 and g[2] == 0
                    else:
                        ok &= N(g[0]) == N(cw[0]) and g[1] == cw[1] and g[2] == cw[2]
                        nm += cw[1] * cw[2] > 1
            bad += not ok
            print(f"{name:26} lattice merged cells: {nm} merged, {'match' if ok else 'MISMATCH'}")
            if not ok: print("   want", want[:3], "\n   got ", got_rows[:3])
        if "tables" in tr:
            n = len([t for t in tabs if t["mode"] == "lattice"])
            ok = n == tr["tables"]; bad += not ok
            print(f"{name:26} lattice tables on the page: {n} (want {tr['tables']}){'' if ok else '  MISMATCH'}")
    print("tables:", "ok" if bad == 0 else f"{bad} problems")
    sys.exit(1 if bad else 0)


main()
