#!/usr/bin/env python3
"""python-dotenv oracle. For each .env path on stdin, print one JSON line:
{"ok": {key: value}} with what load_dotenv() would put into a clean environment
(dotenv_values() minus keys whose value is None), or {"err": "..."}.
Run with PYTHONPATH pointing at a python-dotenv 1.2.4 install and a clean env."""
import json, logging, sys
logging.disable(logging.CRITICAL)
from dotenv import dotenv_values
import dotenv.version
assert dotenv.version.__version__ == "1.2.4", dotenv.version.__version__
out = sys.stdout
for line in sys.stdin:
    p = line.rstrip("\n")
    try:
        d = dotenv_values(dotenv_path=p)
        r = {"ok": {k: v for k, v in d.items() if v is not None}}
    except Exception as e:  # UnicodeDecodeError and friends
        r = {"err": type(e).__name__}
    out.write(json.dumps(r, sort_keys=True, ensure_ascii=True) + "\n")
