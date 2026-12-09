import json, sys
sys.path.insert(0, '/tmp/r2/py/lib')
from kubernetes.utils.quantity import parse_quantity
qs = json.load(open('qs.json')); out = []
for s in qs:
    try: out.append(str(parse_quantity(s)))
    except Exception: out.append('ERR')
json.dump({'python kubernetes client parse_quantity': out}, open('o_py.json', 'w'))
