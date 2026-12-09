import json
go = json.load(open("/tmp/probe_r16/qs/o_go.json"))["go net/url ParseQuery"]
py = json.load(open("/tmp/probe_r16/qs/o_py.json"))["python urllib.parse.parse_qs"]
nd = json.load(open("/tmp/probe_r16/qs/o_node.json"))["node querystring.parse"]
cases = json.load(open("/tmp/probe_r16/qs/cases.json"))["cases"]

def s(v):
    if isinstance(v, str):
        return v
    if isinstance(v, dict) and "err" in v:
        return "ERR[" + ";".join(f"{k}={vv}" for k, vv in sorted(v["partial"].items())) + "]"
    return ";".join(f"{k}={','.join(vv)}" for k, vv in sorted(v.items()))

print(f"{'case':<16}{'input':<16}{'Go':<22}{'Python':<20}{'Node':<20}DIV")
for name, q in cases.items():
    g, p, n = s(go[name]), s(py[name]), s(nd[name])
    div = "  <<<" if not (g == p == n) else ""
    print(f"{name:<16}{q:<16}{g[:20]:<22}{p[:18]:<20}{n[:18]:<20}{div}")
