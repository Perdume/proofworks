import json, sys
sys.path.insert(0, '/tmp/r2/py/lib'); import jcs, canonicaljson
docs = json.load(open('docs.json')); out = {'python jcs 0.3.0': [], 'python canonicaljson 2.0 (Matrix, not JCS)': []}
for d in docs:
    v = json.loads(d)
    try: out['python jcs 0.3.0'].append(jcs.canonicalize(v).decode())
    except Exception as e: out['python jcs 0.3.0'].append('ERR')
    try: out['python canonicaljson 2.0 (Matrix, not JCS)'].append(canonicaljson.encode_canonical_json(v).decode())
    except Exception: out['python canonicaljson 2.0 (Matrix, not JCS)'].append('ERR')
json.dump(out, open('o_py.json', 'w'), ensure_ascii=False)
