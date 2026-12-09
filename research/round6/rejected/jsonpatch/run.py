"""Run the json-patch-tests suite through python jsonpatch. Each test has
doc, patch, and either expected (result) or error. We record PASS if the impl's
behavior matches the suite's expectation, else the discrepancy."""
import json, sys
sys.path.insert(0, "/tmp/r2/py/lib")
import jsonpatch

tests = []
for f in ("tests.json", "spec_tests.json"):
    for t in json.load(open("/tmp/probe_r6/jsonpatch/" + f)):
        if isinstance(t, dict) and "doc" in t and "patch" in t and not t.get("disabled"):
            tests.append(t)

out = []
for t in tests:
    expect_err = "error" in t
    try:
        res = jsonpatch.apply_patch(t["doc"], t["patch"])
        got = ("ok", res)
    except Exception as e:
        got = ("err", type(e).__name__)
    if expect_err:
        ok = got[0] == "err"
    else:
        ok = got[0] == "ok" and got[1] == t.get("expected", t["doc"]) if "expected" in t else got[0] == "ok"
        if "expected" not in t:
            ok = got[0] == "ok"
        else:
            ok = got[0] == "ok" and got[1] == t["expected"]
    out.append({"ok": ok, "expect_err": expect_err, "got": got[0],
                "comment": t.get("comment", "")[:50]})
json.dump({"total": len(tests), "results": out}, open("/tmp/probe_r6/jsonpatch/o_py.json", "w"))
fails = [o for o in out if not o["ok"]]
print(f"python jsonpatch: {len(out)-len(fails)}/{len(out)} match suite; {len(fails)} divergent")
for o in fails[:20]:
    print(f"  expect_err={o['expect_err']} got={o['got']}  {o['comment']}")
