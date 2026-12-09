import json, re
cases = []
for f in ("mime-types.json", "generated-mime-types.json"):
    for e in json.load(open("/tmp/probe_r7/mime/" + f)):
        if not isinstance(e, dict) or "input" not in e:
            continue
        out = e.get("output")
        # WHATWG essence = substring before first ';' of output (lowercased), or None.
        essence = None
        charset = None
        if out is not None:
            essence = out.split(";", 1)[0]
            m = re.search(r';charset=([^;]*)', out)
            if m:
                charset = m.group(1).strip('"')
        cases.append({"input": e["input"], "whatwg_out": out,
                      "essence": essence, "charset": charset})
json.dump(cases, open("/tmp/probe_r7/mime/cases.json", "w"))
print(len(cases), "cases;", sum(1 for c in cases if c["whatwg_out"] is None), "WHATWG failures")
