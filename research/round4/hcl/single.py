"""Per-construct acceptance: each expression alone as `a = <expr>` in each parser.
Run with the interpreter that has the parser under test; prints JSON list of rejected exprs."""
import json, sys, importlib.util
spec = importlib.util.spec_from_file_location("gen_lists", "/tmp/probe_r4/hcl/lists.py")
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
import hcl2
bad = []
for e in m.STR + m.NUM + m.HERE + m.OTHER:
    try:
        hcl2.loads(f"a = {e}\n")
    except Exception:
        bad.append(e)
print(json.dumps(bad))
