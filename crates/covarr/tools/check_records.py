#!/usr/bin/env python3
"""Gate 7: every [[record]] in records.toml names a certificate that exists,
has the claimed shape, verifies (tools/verify_ca.py), and is strictly smaller
than the cited previous bound. Minimal TOML subset: [[record]] tables with
key = value lines (strings in double quotes, integers).

usage: check_records.py records.toml
"""
import os
import subprocess
import sys

path = sys.argv[1]
base = os.path.dirname(os.path.abspath(path))
recs, cur = [], None
for raw in open(path):
    line = raw.split("#", 1)[0].strip() if not raw.strip().startswith("source") else raw.strip()
    if not line:
        continue
    if line == "[[record]]":
        cur = {}
        recs.append(cur)
        continue
    k, v = [x.strip() for x in line.split("=", 1)]
    if v.startswith('"'):
        v = v[1 : v.rindex('"')]
    else:
        v = int(v.split("#")[0].strip())
    cur[k] = v
fail = []
for r in recs:
    need = ["t", "k", "v", "n", "previous", "source", "certificate"]
    miss = [x for x in need if x not in r]
    if miss:
        fail.append("record %s: missing %s" % (r, miss))
        continue
    name = "CA(%d;%d,%d,%d)" % (r["n"], r["t"], r["k"], r["v"])
    if not r["n"] < r["previous"]:
        fail.append("%s: not below the cited bound %d" % (name, r["previous"]))
    cert = os.path.join(base, r["certificate"])
    if not os.path.exists(cert):
        fail.append("%s: certificate %s missing" % (name, r["certificate"]))
        continue
    hdr = None
    for l in open(cert):
        tok = l.split("#")[0].split()
        if tok:
            hdr = tok
            break
    if hdr[:5] != ["ca", str(r["n"]), str(r["t"]), str(r["k"]), str(r["v"])]:
        fail.append("%s: certificate header %s does not match" % (name, " ".join(hdr)))
    out = subprocess.run([sys.executable, os.path.join(base, "tools", "verify_ca.py"), cert], capture_output=True, text=True)
    if out.returncode != 0:
        fail.append("%s: %s" % (name, out.stdout.strip()))
print("records: %d entries" % len(recs))
if fail:
    for f in fail:
        print("FAIL " + f)
    sys.exit(1)
print("gate: records verified")
