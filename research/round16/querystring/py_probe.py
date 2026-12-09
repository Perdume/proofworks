import json
from urllib.parse import parse_qs
import os
HERE = os.path.dirname(os.path.abspath(__file__))

data = json.load(open(os.path.join(HERE, "cases.json")))
out = {}
for name, q in data["cases"].items():
    try:
        # defaults: keep_blank_values=False, strict_parsing=False, separator='&'
        d = parse_qs(q)
        out[name] = {k: v for k, v in sorted(d.items())}
    except Exception as e:
        out[name] = "ERR:" + type(e).__name__
json.dump({"python urllib.parse.parse_qs": out}, open(os.path.join(HERE, "o_py.json"), "w"))
print("py done")
