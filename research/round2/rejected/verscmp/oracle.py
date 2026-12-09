import json, sys
d = json.load(open('cases.json')); res = {}
sys.path.insert(0, '/tmp/r2/py/lib')
from packaging.version import Version, InvalidVersion
def pc(a, b):
    try: A, B = Version(a), Version(b)
    except InvalidVersion: return 'ERR'
    return (A > B) - (A < B)
res['pep440/packaging(oracle)'] = [pc(a, b) for a, b in d['pep440']['pairs']]
json.dump(res, open('o_py.json', 'w'))
