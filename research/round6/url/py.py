import json
from urllib.parse import urlsplit, urljoin

cases = json.load(open("/tmp/probe_r6/url/cases.json"))
conf = json.load(open("/tmp/probe_r6/url/conf.json"))


def host(inp, base):
    try:
        if base:
            inp = urljoin(base, inp)
        h = urlsplit(inp).hostname
        return h if h is not None else "ERR"
    except Exception:
        return "ERR"


out = [host(c["input"], c.get("base")) for c in cases]
outc = [host(s, None) for s in conf]
json.dump({"cases": out, "conf": outc}, open("/tmp/probe_r6/url/o_py.json", "w"))
print("py done")
