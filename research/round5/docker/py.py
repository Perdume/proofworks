import json, sys, tempfile, os
sys.path.insert(0, "/tmp/r2/py/lib")
from dockerfile_parse import DockerfileParser  # noqa

docs = json.load(open("/tmp/probe_r5/docker/docs.json"))
out = []
for d in docs:
    try:
        td = tempfile.mkdtemp()
        dfp = DockerfileParser(path=td)
        dfp.content = d
        rows = []
        for ins in dfp.structure:
            rows.append([ins["instruction"], ins.get("value", "")])
        out.append(rows)
    except Exception as e:
        out.append("ERR:" + type(e).__name__ + ":" + str(e)[:30])
json.dump({"python dockerfile-parse 2.0.1 (atomic-reactor)": out},
          open("/tmp/probe_r5/docker/o_py.json", "w"))
print("py done")
