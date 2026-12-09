import json, sys
sys.path.insert(0, '/tmp/r2/py/lib')
import nodesemver, semantic_version as sv
pairs = json.load(open('cases.json'))['pairs']; out = {}
def ns(v, r):
    try: return nodesemver.satisfies(v, r, loose=False)
    except Exception: return 'ERR'
def npmspec(v, r):
    try: return sv.Version(v) in sv.NpmSpec(r)
    except Exception: return 'ERR'
out['python node-semver 0.9.2'] = [ns(v, r) for v, r in pairs]
out['python semantic_version NpmSpec'] = [npmspec(v, r) for v, r in pairs]
json.dump(out, open('o_py.json', 'w'))
