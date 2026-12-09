#!/usr/bin/env python3
"""Write record certificates into crates/covarr/catalog/records and print their
records.toml entries.

usage: mkrec.py CA_TOOLS FETCHED SPEC...
  CA_TOOLS  clone of github.com/chrispbsmolen/ca-tools the record is measured against
  FETCHED   the date of that clone, e.g. 2026-12-09
  SPEC      CERTIFICATE|START|METHOD: the found array, the table array the search
            started from (CA_TOOLS/table/arrays/...), and how it was found
            (one sentence, ending with a full stop)

Each certificate gets a header naming the previous bound (with the table's
construction for it), the start file with its sha256, and the method. Append
the printed entries to crates/covarr/records.toml, then run
crates/covarr/tools/check_records.py and lean/scripts/gen_covarr_catalog.py.
"""
import csv
import hashlib
import os
import subprocess
import sys

if len(sys.argv) < 4:
    sys.exit(__doc__)
cat, fetched = sys.argv[1], sys.argv[2]
root = subprocess.run(["git", "-C", os.path.dirname(os.path.abspath(__file__)), "rev-parse", "--show-toplevel"],
                      capture_output=True, text=True).stdout.strip()
out = os.path.join(root, "crates", "covarr", "catalog", "records")
table = {}
for r in csv.DictReader(open(os.path.join(cat, "table", "ca_frame.csv"))):
    table.setdefault((int(r["t"]), int(r["v"])), {})[int(r["k"])] = (int(r["N"]), r["construction"])
for spec in sys.argv[3:]:
    path, start, method = spec.split("|")
    lines = [l for l in open(path) if not l.startswith("#") and l.strip()]
    n, t, k, v = map(int, lines[0].split()[1:5])
    d = table[(t, v)]
    kb = min(x for x in d if x >= k)
    prev, how = d[kb]
    prevsrc = "%s (table entry k=%d)" % (how.replace('"', "'")[:90], kb)
    sha = hashlib.sha256(open(start, "rb").read()).hexdigest()
    name = "CA_%d_%d_%d_%d.ca" % (n, t, k, v)
    head = ["# CA(%d;%d,%d,%d): below the best known size %d, %s, in the living covering array table" % (n, t, k, v, prev, prevsrc),
            "# (github.com/chrispbsmolen/ca-tools, table/ca_frame.csv and ca_table.csv, fetched %s)." % fetched,
            "# Start: table/arrays/%s (sha256 %s)." % (os.path.basename(start), sha),
            "# Method: %s" % method]
    assert n < prev, spec
    open(os.path.join(out, name), "w").write("\n".join(head) + "\n" + "".join(lines))
    print('[[record]]\nt = %d\nk = %d\nv = %d\nn = %d\nprevious = %d\nsource = "living covering array table '
          '(chrispbsmolen/ca-tools, %s): %s"\ncertificate = "catalog/records/%s"\n' % (t, k, v, n, prev, fetched, prevsrc, name))
