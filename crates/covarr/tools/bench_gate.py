#!/usr/bin/env python3
"""Gate 3: the benchmark table must show covarr at or below the best greedy
baseline (NIST IPOG-F table, AETG greedy, allpairspy) on every instance where
one exists, a geometric-mean size ratio of at most 0.90 over those instances,
and every covarr number backed by an artifact:
  unconstrained -> CERT_DIR/<id>.ca whose header row count equals the table
  constrained   -> bench/constrained/<id>.tsv, re-checked here by the
                   independent tools/check_constrained.py (0 invalid rows,
                   every valid t-tuple covered)

usage: bench_gate.py results.tsv CERT_DIR
"""
import math
import os
import subprocess
import sys

MIN_INSTANCES = 30
MAX_GEOMEAN = 0.90

path, cert_dir = sys.argv[1], sys.argv[2]
lines = [l.rstrip("\n").split("\t") for l in open(path) if l.strip()]
head, rows = lines[0], lines[1:]
col = {h: i for i, h in enumerate(head)}
fail = []
ratios = []
lat = []
for r in rows:
    iid = r[col["id"]]
    cv = r[col["covarr"]]
    if cv == "-":
        fail.append("%s: no covarr result" % iid)
        continue
    cv = int(cv)
    if r[col["constrained"]] == "no":
        cert = os.path.join(cert_dir, iid + ".ca")
        if not os.path.exists(cert):
            fail.append("%s: certificate missing" % iid)
        else:
            n = None
            for l in open(cert):
                t = l.split("#")[0].split()
                if t:
                    n = int(t[1])
                    break
            if n != cv:
                fail.append("%s: certificate has %s rows, table says %d" % (iid, n, cv))
    else:
        tsv = os.path.join(os.path.dirname(path), "constrained", iid + ".tsv")
        model = os.path.join(os.path.dirname(path), "constrained", iid + ".model")
        if not os.path.exists(tsv) or not os.path.exists(model):
            fail.append("%s: constrained output or model missing" % iid)
        else:
            chk = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "check_constrained.py"), model, tsv, r[col["t"]]], capture_output=True, text=True)
            if chk.returncode != 0:
                fail.append("%s: independent constraint/coverage check failed: %s" % (iid, chk.stdout.strip().splitlines()[-1:] or chk.stderr.strip()))
            rows_tsv = sum(1 for l in open(tsv) if l.strip()) - 1
            if rows_tsv != cv:
                fail.append("%s: output has %d rows, table says %d" % (iid, rows_tsv, cv))
    g = r[col["gate_min"]]
    if g != "-":
        g = int(g)
        if cv > g:
            fail.append("%s: covarr %d > best greedy baseline %d" % (iid, cv, g))
        ratios.append(cv / g)
    if r[col["lattice-engine"]] != "-":
        lat.append(cv / int(r[col["lattice-engine"]]))
gm = math.exp(sum(math.log(x) for x in ratios) / len(ratios)) if ratios else 1.0
gl = math.exp(sum(math.log(x) for x in lat) / len(lat)) if lat else 1.0
print("bench: %d instances, %d with a greedy baseline; geomean covarr/best-greedy = %.3f (gate <= %.2f); vs lattice-engine = %.3f (informational)" % (len(rows), len(ratios), gm, MAX_GEOMEAN, gl))
if len(rows) < MIN_INSTANCES:
    fail.append("only %d instances (need %d)" % (len(rows), MIN_INSTANCES))
if gm > MAX_GEOMEAN:
    fail.append("geomean ratio %.3f > %.2f" % (gm, MAX_GEOMEAN))
if fail:
    for f in fail:
        print("FAIL " + f)
    sys.exit(1)
print("gate: benchmark passed")
