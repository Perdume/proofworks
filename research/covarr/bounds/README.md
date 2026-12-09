# Best-known covering array sizes for t = 3, 4 and v = 2, 3, 4

`../bounds.tsv` lists, for t = 3, 4, v = 2, 3, 4 and every k from t + 1 to
64 (v = 2), 50 (v = 3) or 40 / 30 (v = 4 at t = 3 / 4):

| column | meaning |
|---|---|
| `best_N` | smallest N for which a CA(N; t, k', v) with k' >= k is recorded (stair-step) |
| `lb` | lower bound recorded with it |
| `snap2024_N` | the same lookup in the November 2024 status of Colbourn's tables |
| `how` | construction credited for `best_N` |
| `arxiv` | what the arXiv papers named in GAPS.md G3 add (exact values, lower bounds, 2015 sizes) |

## Where the numbers come from

* **Colbourn's tables** (public.asu.edu/~ccolbou/src/tabby) answer with a
  Cloudflare Access sign-in page from this container, and the Wayback Machine
  is blocked by the egress policy (checked 2026-12-09).
* **The November 2024 status of those tables** is preserved by U. Groemping
  in the R package CAs (`data/colbournBigFrame.rda`, documented in
  `man/colbournBigFrame.Rd` of github.com/ugroempi/CAs). That page points to
  the living table below, which carries the same 13,641 rows as its baseline
  (tier CITED, source S1, `snapshot_id = colbourn-2024-11-ug`).
* **The living table** by Christopher Smolen
  (github.com/chrispbsmolen/ca-tools, `table/`) adds verified arrays and
  published sizes since then (18,020 rows, latest entry 2026-12-09).
  `best_N` is read from its stair-step frame `table/ca_frame.csv`;
  `snap2024_N` from the S1 rows of `table/ca_table.csv`.
  Files used: `ca_frame.csv` sha256 29a6e739c22c689f…6e326,
  `ca_table.csv` sha256 1787649c45b11b92…7849d (fetched 2026-12-09).
* **arXiv papers** (read from the PDFs):
  * arXiv:2510.17596 (Hiess, Kampel 2025): CAN(3, k, 2) = 18 for k = 17..20,
    CAN(4, 18, 2) = 36; cites CAN(3, 6, 3) = 33 and CAN(3, 14, 3) = 45.
  * arXiv:1711.10040 (Torres-Jimenez, Izquierdo-Marquez): CAN(4, 13, 2) = 32,
    CAN(3, 7, 3) >= 37, CAN(3, 9, 3) >= 40, CAN(4, 7, 3) >= 100.
  * arXiv:1509.03547: 4-CA(n, k, 3) sizes for k = 21..74 as of 2015 (all
    since improved; the column shows how far).
  These papers hold exact values for small k only; none of them has a table
  of upper bounds for medium k, which is why the living table is the
  reference here.

Regenerate with `fetch.sh` (downloads the two CSV files to a temporary
directory and rewrites `../bounds.tsv`).
