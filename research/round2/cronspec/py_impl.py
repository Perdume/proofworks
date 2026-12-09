import json, sys, time, datetime as dt
sys.path.insert(0, '/tmp/r2/py/lib')
from croniter import croniter
cases = [json.loads(l) for l in open('cases.jsonl')]
start = dt.datetime(2026, 1, 1, 0, 0, tzinfo=dt.timezone.utc)
res = []; t = time.time()
for c in cases:
    try:
        it = croniter(c['expr'], start); out = []
        for _ in range(len(c['ref'])): out.append(it.get_next(dt.datetime).strftime('%Y-%m-%dT%H:%M'))
    except Exception as e: out = 'ERR:' + type(e).__name__
    res.append(out)
print('croniter', f'{len(cases)/(time.time()-t):.0f} exprs/s', file=sys.stderr)
json.dump({'croniter': res}, open('out_py.json', 'w'))
