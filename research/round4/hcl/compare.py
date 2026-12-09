"""Compare HCL evaluators against hashicorp/hcl v2 (Terraform's parser).

python-hcl2 does not evaluate; it returns literal values for plain literals and
"${...}" strings for expressions. We therefore compare it only on attributes
whose Go value is a plain string/number/bool and whose python output is not a
"${...}" wrapper, after unquoting python's quoted-string form.
"""
import json, sys
from decimal import Decimal

D = json.load(open("docs.json"))
G = list(json.load(open("o_go.json"), parse_float=Decimal).values())[0]
R = list(json.load(open("o_rs.json"), parse_float=Decimal).values())[0]
P = list(json.load(open("o_py.json"), parse_float=Decimal).values())[0]


def norm(v):
    if isinstance(v, bool) or v is None or isinstance(v, str):
        return v
    if isinstance(v, (int, Decimal, float)):
        return Decimal(str(v)).normalize()
    if isinstance(v, list):
        return [norm(x) for x in v]
    if isinstance(v, dict):
        return {k: norm(x) for k, x in v.items() if k != "__comments__"}
    return v


def accept_stats(name, X):
    a = b = 0
    for g, x in zip(G, X):
        if g == "ERR" and x != "ERR":
            a += 1
        elif g != "ERR" and x == "ERR":
            b += 1
    print(f"{name}: terraform rejects but accepts={a}  terraform accepts but rejects={b}")


accept_stats("hcl-rs", R)
accept_stats("python-hcl2", P)

# value diffs hcl-rs vs go
cnt = 0
attrs = 0
ex = {}
for d, g, r in zip(D, G, R):
    if g == "ERR" or r == "ERR":
        continue
    for k in g:
        attrs += 1
        if norm(g[k]) != norm(r.get(k)):
            cnt += 1
            line = [l for l in d.splitlines() if l.startswith(k + " =")]
            key = line[0][len(k) + 3:][:40] if line else "?"
            ex.setdefault(key, (g[k], r.get(k)))
print(f"hcl-rs value mismatch: {cnt}/{attrs} attrs, distinct exprs {len(ex)}")
for k, (a, b) in list(ex.items())[:25]:
    print("  ", repr(k), "go=", repr(a)[:60], "rs=", repr(b)[:60])

# python-hcl2 vs go on literal attrs
cnt = attrs = 0
ex = {}
for d, g, p in zip(D, G, P):
    if g == "ERR" or p == "ERR":
        continue
    for k in g:
        pv = p.get(k)
        if isinstance(pv, str) and pv.startswith("${"):
            continue
        if isinstance(pv, str) and len(pv) >= 2 and pv[0] == '"' and pv[-1] == '"':
            # python-hcl2 >= 7 keeps the quoted lexeme; consumers unquote with json-ish rules
            try:
                pv = json.loads(pv)
            except Exception:
                pv = pv[1:-1]
        attrs += 1
        if norm(g[k]) != norm(pv):
            cnt += 1
            line = [l for l in d.splitlines() if l.startswith(k + " =")]
            key = line[0][len(k) + 3:][:40] if line else "?"
            ex.setdefault(key, (g[k], pv))
print(f"python-hcl2 literal mismatch: {cnt}/{attrs} attrs, distinct exprs {len(ex)}")
for k, (a, b) in list(ex.items())[:25]:
    print("  ", repr(k), "go=", repr(a)[:60], "py=", repr(b)[:60])
