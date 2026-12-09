import json, sys, datetime as dt
sys.path.insert(0, '/tmp/r2/py/lib'); from croniter import croniter; from zoneinfo import ZoneInfo
Z = ZoneInfo('America/New_York'); E = json.load(open('exprs.json')); out = {}
for tag, s in [('spring', dt.datetime(2026, 3, 7, 23, 0, tzinfo=Z)), ('fall', dt.datetime(2026, 10, 31, 23, 0, tzinfo=Z))]:
    for e in E:
        it = croniter(e, s); r = []
        while True:
            t = it.get_next(dt.datetime)
            if t > s + dt.timedelta(hours=7): break
            r.append(t.astimezone(dt.timezone.utc).strftime('%dT%H:%MZ'))
        out[f'{tag} {e}'] = r
json.dump({'croniter': out}, open('o_py.json', 'w'))
