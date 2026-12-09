"""Checkov's actual HCL parser (bc-python-hcl2 0.4.5, pinned by checkov 3.4.14)."""
import json
import hcl2

docs = json.load(open("/tmp/probe_r4/hcl/docs.json"))
out = []
for d in docs:
    try:
        out.append(hcl2.loads(d))
    except Exception:
        out.append("ERR")
json.dump({"bc-python-hcl2 0.4.5 (checkov 3.4.14)": out}, open("/tmp/probe_r4/hcl/o_bc.json", "w"), default=str)
G = list(json.load(open("/tmp/probe_r4/hcl/o_go.json")).values())[0]
a = b = 0
causes = {}
for d, g, x in zip(docs, G, out):
    if g != "ERR" and x == "ERR":
        b += 1
        for line in d.splitlines():
            try:
                hcl2.loads(line + "\n")
            except Exception:
                causes[line[:40]] = causes.get(line[:40], 0) + 1
    elif g == "ERR" and x != "ERR":
        a += 1
print(f"bc-python-hcl2: terraform rejects but accepts={a}  terraform accepts but rejects={b} of {len(docs)}")
for k, v in sorted(causes.items(), key=lambda kv: -kv[1])[:12]:
    print(f"  {v:4d}  {k!r}")
