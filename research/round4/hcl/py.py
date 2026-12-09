import json
import sys
sys.path.insert(0, '/tmp/r2/py/lib')
import hcl2  # noqa: E402

docs = json.load(open('docs.json'))
out = []
for d in docs:
    try:
        out.append(hcl2.loads(d))
    except Exception:
        out.append('ERR')
json.dump({'python-hcl2 8.2.0 (checkov)': out}, open('o_py.json', 'w'), ensure_ascii=False)
