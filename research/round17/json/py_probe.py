import json
import math
import os
HERE = os.path.dirname(os.path.abspath(__file__))
data = json.load(open(os.path.join(HERE, "cases.json")))
out = {}
def render(v):
    if isinstance(v, dict):
        return "{" + ",".join(f"{k}:{render(val)}" for k, val in v.items()) + "}"
    if isinstance(v, float):
        if v == 0:  # as Go and Node write it, which have one kind of number
            return "i:-0" if math.copysign(1, v) < 0 else "i:0"
        return "f:" + repr(v)
    if isinstance(v, int) and not isinstance(v, bool):
        return "i:" + repr(v)
    if isinstance(v, str):
        return "s:" + v.encode("unicode_escape").decode("ascii")
    return repr(v)
for name, doc in data["cases"].items():
    try:
        v = json.loads(doc)  # defaults: allow_nan=True
        out[name] = render(v)
    except Exception as e:
        out[name] = "ERR:" + type(e).__name__
json.dump({"python json.loads": out}, open(os.path.join(HERE, "o_py.json"), "w"))
print("py done")
