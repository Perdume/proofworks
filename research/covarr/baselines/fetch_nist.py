#!/usr/bin/env python3
"""Re-fetches the NIST IPOG-F covering array size tables into nist_ipogf.tsv.

Source: https://math.nist.gov/coveringarrays/ipof/ipof-results.html (tables
table.<t>.<v>.html, t = 2..6, v = 2..6). Columns: t v k N.
"""
import re
import sys
import urllib.request

BASE = "https://math.nist.gov/coveringarrays/ipof/tables/table.%d.%d.html"
rows = []
for t in range(2, 7):
    for v in range(2, 7):
        try:
            html = urllib.request.urlopen(BASE % (t, v), timeout=60).read().decode("latin-1")
        except Exception as e:  # some (t, v) pages do not exist
            print("skip t=%d v=%d: %s" % (t, v, e), file=sys.stderr)
            continue
        for k, n in re.findall(r"<tr[^>]*>\s*<td[^>]*>\s*(\d+)\s*</td>\s*<td[^>]*>\s*(?:<a[^>]*>)?\s*(\d+)", html):
            rows.append((t, v, int(k), int(n)))
with open(sys.argv[1] if len(sys.argv) > 1 else "nist_ipogf.tsv", "w") as f:
    f.write("t\tv\tk\tN\n")
    for r in rows:
        f.write("%d\t%d\t%d\t%d\n" % r)
print("%d rows" % len(rows))
