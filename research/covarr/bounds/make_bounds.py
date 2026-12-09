#!/usr/bin/env python3
"""Best-known upper bounds on CAN(t, k, v) for t = 3, 4 and v = 2, 3, 4.

usage: make_bounds.py ca_frame.csv ca_table.csv > research/covarr/bounds.tsv

Inputs (not committed; fetch them again with fetch.sh):
  ca_frame.csv  stair-step of the living covering array table maintained by
                Christopher Smolen (github.com/chrispbsmolen/ca-tools, table/).
                Its baseline is the November 2024 status of Colbourn's tables
                (preserved by U. Groemping in the R package CAs, colbournBigFrame),
                plus later verified arrays and published sizes.
  ca_table.csv  the append-only evidence table behind it; used here only to
                recover the November 2024 Colbourn value at every k.

Columns of the output:
  t v k       instance
  best_N      smallest N with a counted row (CITED or VERIFIED) for >= k columns
  lb          lower bound recorded in the frame
  snap2024_N  the same lookup restricted to the Colbourn November 2024 snapshot
  how         construction credited for best_N in the frame
  arxiv       what the arXiv papers named in GAPS.md G3 say about this instance
"""
import csv
import sys

RANGES = [(3, 2, 64), (3, 3, 50), (3, 4, 40), (4, 2, 64), (4, 3, 50), (4, 4, 30)]

# Facts from the arXiv papers (read from the PDFs, see README.md here).
ARXIV = {}
for k in (17, 18, 19, 20):
    ARXIV[(3, 2, k)] = "CAN=18 (arXiv:2510.17596)"
ARXIV[(4, 18, 2)] = None
ARXIV[(4, 2, 18)] = "CAN=36 (arXiv:2510.17596)"
ARXIV[(4, 2, 13)] = "CAN=32 (arXiv:1711.10040)"
ARXIV[(3, 3, 14)] = "CAN=45 (cited in arXiv:2510.17596)"
ARXIV[(3, 3, 6)] = "CAN=33 (cited in arXiv:2510.17596)"
ARXIV[(3, 3, 7)] = "CAN>=37 (arXiv:1711.10040)"
ARXIV[(3, 3, 9)] = "CAN>=40 (arXiv:1711.10040)"
ARXIV[(4, 3, 7)] = "CAN>=100 (arXiv:1711.10040)"
del ARXIV[(4, 18, 2)]
# arXiv:1509.03547 (2015), Tables 2-5: new 4-CA(n, k, 3) sizes (old sizes in brackets).
for k, new, old in [(21, 305, 315), (22, 307, 315), (27, 345, 378), (28, 360, 383), (30, 363, 393), (32, 387, 409),
                    (33, 387, 417), (34, 410, 423), (35, 411, 429), (36, 423, 441), (37, 433, 441), (39, 441, 453),
                    (41, 453, 465), (42, 465, 471), (46, 477, 483), (47, 483, 489), (48, 489, 495)]:
    ARXIV[(4, 3, k)] = "N=%d in 2015, was %d (arXiv:1509.03547)" % (new, old)


def main():
    frame = list(csv.DictReader(open(sys.argv[1], newline="", encoding="utf-8")))
    table = list(csv.DictReader(open(sys.argv[2], newline="", encoding="utf-8")))
    retracted = {(r["t"], r["v"], r["k"], r["N"], r["array_sha256"], r.get("family_sha256") or "") for r in table if r["tier"] == "RETRACTED"}
    snap = {}
    for r in table:
        if r["tier"] == "CITED" and r["snapshot_id"] == "colbourn-2024-11-ug":
            if (r["t"], r["v"], r["k"], r["N"], r["array_sha256"], r.get("family_sha256") or "") in retracted:
                continue
            snap.setdefault((int(r["t"]), int(r["v"])), []).append((int(r["k"]), int(r["N"])))
    steps = {}
    for r in frame:
        steps.setdefault((int(r["t"]), int(r["v"])), []).append(r)
    print("t\tv\tk\tbest_N\tlb\tsnap2024_N\thow\tarxiv")
    for t, v, kmax in RANGES:
        st = sorted(steps[(t, v)], key=lambda r: int(r["k"]))
        for k in range(t + 1, kmax + 1):
            row = next(r for r in st if int(r["k"]) >= k)
            s = min((n for kk, n in snap.get((t, v), []) if kk >= k), default="-")
            how = row["construction"].replace("\t", " ")[:90]
            print("\t".join(str(x) for x in (t, v, k, row["N"], row["lb"] or "-", s, how, ARXIV.get((t, v, k), "-"))))


if __name__ == "__main__":
    main()
