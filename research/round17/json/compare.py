import json
go = json.load(open("/tmp/probe_r17/js/o_go.json"))["go encoding/json"]
py = json.load(open("/tmp/probe_r17/js/o_py.json"))["python json.loads"]
nd = json.load(open("/tmp/probe_r17/js/o_node.json"))["node JSON.parse"]
cases = json.load(open("/tmp/probe_r17/js/cases.json"))["cases"]
def sh(v): return (v[:30]) if isinstance(v, str) else str(v)
print(f"{'case':<20}{'Go':<32}{'Python':<26}{'Node':<22}DIV")
for name in cases:
    g, p, n = go[name], py[name], nd[name]
    # ERR vs OK is the divergence axis; also compare rendered values
    gk = "ERR" if g.startswith("ERR") else g
    pk = "ERR" if p.startswith("ERR") else p
    nk = "ERR" if n.startswith("ERR") else n
    div = "  <<<" if not (gk == pk == nk) else ""
    print(f"{name:<20}{sh(g):<32}{sh(p):<26}{sh(n):<22}{div}")
