import json, tomllib, datetime

docs = json.load(open("/tmp/probe_r11/toml/docs.json"))


def norm(v):
    if isinstance(v, dict):
        return {k: norm(x) for k, x in sorted(v.items())}
    if isinstance(v, list):
        return [norm(x) for x in v]
    if isinstance(v, (datetime.datetime, datetime.date, datetime.time)):
        return "DT:" + v.isoformat()
    if isinstance(v, float):
        if v != v:
            return "nan"
        return "f:" + repr(v)
    if isinstance(v, bool):
        return v
    if isinstance(v, int):
        return "i:" + str(v)
    return v


out = []
for d in docs:
    try:
        out.append({"ok": True, "val": norm(tomllib.loads(d))})
    except Exception:
        out.append({"ok": False})
json.dump({"python tomllib": out}, open("/tmp/probe_r11/toml/o_py.json", "w"))
print("py done")
