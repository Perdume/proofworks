#!/usr/bin/env python3
"""Run real urllib3 2.8.0 / requests 2.34.2 over the IDNA inputs and write
tests/data/pyclients-idna-record.tsv:

  input  u3.host u3.port  rq.host rq.port rq.addr  source

usage: record_idna.py <inputs.tsv | previous record> <out.tsv>"""
import os, subprocess, sys, tempfile

here = os.path.dirname(os.path.abspath(__file__))
inp, outp = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
tmp = os.path.join(tempfile.mkdtemp(prefix="urlguard-idna-"), "pc.tsv")
subprocess.run([sys.executable, "-E", "-P", os.path.join(here, "oracles", "pyclients_oracle.py"), inp, tmp], check=True)
irows = [l.rstrip("\n") for l in open(inp, encoding="utf-8")]
ih = [l for l in irows if l.startswith("# urllib3 IDNA inputs")]
irows = [l for l in irows if l and not l.startswith("#")]
crows = [l.rstrip("\n") for l in open(tmp, encoding="utf-8")]
ch = [l for l in crows if l.startswith("# ")]
crows = [l for l in crows if l and not l.startswith("# ")]
assert len(irows) == len(crows), (len(irows), len(crows))
with open(outp, "w", encoding="utf-8") as w:
    for h in ih + ch:
        w.write(h + "\n")
    w.write("# input\tu3.host\tu3.port\trq.host\trq.port\trq.addr\tsource\n")
    for i, c in zip(irows, crows):
        f = i.split("\t")
        w.write("\t".join((f[0], c, f[-1])) + "\n")
print(len(irows), "inputs recorded ->", outp)
