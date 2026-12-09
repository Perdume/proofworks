#!/usr/bin/env python3
"""Run the three real parsers over the differential inputs and merge their
readings into one record (tests/data/oracle-record.tsv):

  input  node.hostname node.port node.href  go.Hostname go.Port  py.hostname py.port
         u3.host u3.port  rq.host rq.port rq.addr  source

Requires node 22, go 1.24.7, CPython 3.13.18 and, in its user site,
urllib3 2.8.0 + requests 2.34.2 + idna 3.20 (the pinned versions the models
reproduce). usage: record.py <inputs.tsv | previous record> <out.tsv>
(a previous record works as input: the first and last columns are input and source)
"""
import os, subprocess, sys, tempfile

here = os.path.dirname(os.path.abspath(__file__))
orc = os.path.join(here, "oracles")
inp, outp = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
tmp = tempfile.mkdtemp(prefix="urlguard-record-")
gobin = os.path.join(tmp, "go_oracle")
subprocess.run(["go", "build", "-o", gobin, "."], cwd=os.path.join(orc, "go"), check=True,
               env=dict(os.environ, GOFLAGS="-mod=mod", GOTOOLCHAIN="local"))
subprocess.run(["node", os.path.join(orc, "node_oracle.js"), inp, os.path.join(tmp, "node.tsv")], check=True)
subprocess.run([gobin, inp, os.path.join(tmp, "go.tsv")], check=True)
subprocess.run([sys.executable, "-I", os.path.join(orc, "py_oracle.py"), inp, os.path.join(tmp, "py.tsv")], check=True)
# urllib3 / requests live in the user site: -E -P instead of -I
subprocess.run([sys.executable, "-E", "-P", os.path.join(orc, "pyclients_oracle.py"), inp, os.path.join(tmp, "pc.tsv")], check=True)


def body(path):
    rows = [l.rstrip("\n") for l in open(path, encoding="utf-8")]
    head = [l for l in rows if l.startswith("# ")]
    return head, [l for l in rows if l and not l.startswith("# ")]


ih, irows = body(inp)
ih = [h for h in ih if h.startswith("# differential inputs")]
nh, nrows = body(os.path.join(tmp, "node.tsv"))
gh, grows = body(os.path.join(tmp, "go.tsv"))
ph, prows = body(os.path.join(tmp, "py.tsv"))
ch, crows = body(os.path.join(tmp, "pc.tsv"))
assert len(irows) == len(nrows) == len(grows) == len(prows) == len(crows), (len(irows), len(nrows), len(grows), len(prows), len(crows))
with open(outp, "w", encoding="utf-8") as w:
    for h in ih + nh + gh + ph + ch:
        w.write(h + "\n")
    w.write("# input\tnode.hostname\tnode.port\tnode.href\tgo.Hostname\tgo.Port\tpy.hostname\tpy.port"
            "\tu3.host\tu3.port\trq.host\trq.port\trq.addr\tsource\n")
    for i, n, g, p, c in zip(irows, nrows, grows, prows, crows):
        f = i.split("\t")
        w.write("\t".join((f[0], n, g, p, c, f[-1] if len(f) > 1 else "?")) + "\n")
print(len(irows), "inputs recorded ->", outp)
