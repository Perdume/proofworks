import json
data = json.load(open("/tmp/probe_r17/js/cases.json"))
out = {}
def render(v):
    if isinstance(v, dict):
        return "{" + ",".join(f"{k}:{render(val)}" for k, val in v.items()) + "}"
    if isinstance(v, float):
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
json.dump({"python json.loads": out}, open("/tmp/probe_r17/js/o_py.json", "w"))
print("py done")
