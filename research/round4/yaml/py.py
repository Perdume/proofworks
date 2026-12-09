import json, yaml

docs = json.load(open("/tmp/probe_r4/yaml/docs.json"))
out = []
for d in docs:
    try:
        v = yaml.safe_load(d)
        out.append(json.loads(json.dumps(v, default=str, sort_keys=True)))
    except Exception as e:
        out.append("ERR:" + type(e).__name__)
json.dump({"pyyaml 6.0.3 safe_load": out}, open("/tmp/probe_r4/yaml/o_py.json", "w"))
print("py done")
