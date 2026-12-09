import json
from urllib.parse import parse_qs

data = json.load(open("/tmp/probe_r16/qs/cases.json"))
out = {}
for name, q in data["cases"].items():
    try:
        # defaults: keep_blank_values=False, strict_parsing=False, separator='&'
        d = parse_qs(q)
        out[name] = {k: v for k, v in sorted(d.items())}
    except Exception as e:
        out[name] = "ERR:" + type(e).__name__
json.dump({"python urllib.parse.parse_qs": out}, open("/tmp/probe_r16/qs/o_py.json", "w"))
print("py done")
