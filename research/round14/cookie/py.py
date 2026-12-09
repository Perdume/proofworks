import json
from http.cookies import SimpleCookie
import http.cookies as hc

cases = json.load(open("/tmp/probe_r14/cookie/cases.json"))
cookie_out = []
for s in cases["cookie"]:
    try:
        c = SimpleCookie()
        c.load(s)
        cookie_out.append({k: c[k].value for k in c})
    except Exception as e:
        cookie_out.append("ERR:" + type(e).__name__)
setc_out = []
for s in cases["setcookie"]:
    try:
        c = SimpleCookie()
        c.load(s)
        d = {}
        for k in c:
            d[k] = {"value": c[k].value}
            for a in ("path", "domain", "secure", "httponly", "max-age", "samesite", "expires"):
                if c[k][a]:
                    d[k][a] = c[k][a]
        setc_out.append(d)
    except Exception as e:
        setc_out.append("ERR:" + type(e).__name__)
json.dump({"cookie": cookie_out, "setcookie": setc_out},
          open("/tmp/probe_r14/cookie/o_py.json", "w"))
print("py done")
