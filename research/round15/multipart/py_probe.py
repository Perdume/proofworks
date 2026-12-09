import json, sys
sys.path.insert(0, "/tmp/r2/py/lib")
from multipart import MultipartParser  # callback-based

data = json.load(open("/tmp/probe_r15/mp/cases.json"))
B = data["boundary"]
out = {}
for name, raw in data["cases"].items():
    rawb = raw.encode("latin1")
    parts = []
    cur = {}

    def on_part_begin():
        cur.clear()
        cur["headers"] = {}
        cur["data"] = b""

    def on_header_field(d, s, e):
        cur["_hf"] = d[s:e]

    def on_header_value(d, s, e):
        cur["headers"][cur.get("_hf", b"").decode("latin1", "replace")] = d[s:e].decode("latin1", "replace")

    def on_part_data(d, s, e):
        cur["data"] += d[s:e]

    def on_part_end():
        cd = cur["headers"].get("Content-Disposition", "")
        import re
        nm = re.search(r'name="([^"]*)"', cd)
        fn = re.search(r'filename="([^"]*)"', cd)
        parts.append({"name": nm.group(1) if nm else None,
                      "filename": fn.group(1) if fn else None,
                      "value": cur["data"].decode("latin1", "replace")[:60]})

    try:
        p = MultipartParser(B, callbacks={
            "on_part_begin": on_part_begin,
            "on_header_field": on_header_field,
            "on_header_value": on_header_value,
            "on_part_data": on_part_data,
            "on_part_end": on_part_end,
        })
        p.write(rawb)
        p.finalize()
        out[name] = parts
    except Exception as e:
        out[name] = "ERR:" + type(e).__name__ + ":" + str(e)[:30]
json.dump({"python-multipart 0.0.34": out}, open("/tmp/probe_r15/mp/o_py.json", "w"))
print("py done")
