# Random Vixie-cron expressions + reference fire times from cronie's parse/match rules
# (entry.c get_range: *, */s, n, n-m, n-m/s; DOW 0-7, x-0 => x-7; cron.c: AND if DOM or DOW starts with '*', else OR)
import json, random, sys, datetime as dt
R = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 0)
F = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)]
def elem(lo, hi):
    k = R.random()
    if k < .15: return '*'
    if k < .3: return f'*/{R.randint(1, hi - lo + 2)}'
    a = R.randint(lo, hi)
    if k < .6: return str(a)
    b = R.randint(a, hi)
    if k < .85: return f'{a}-{b}'
    return f'{a}-{b}/{R.randint(1, max(1, b - a + 1))}'
def field(i):
    lo, hi = F[i]
    if i in (0, 1) and R.random() < .5: return str(R.randint(lo, hi))  # keep fire sets sparse-ish
    return ','.join(elem(lo, hi) for _ in range(R.choice([1, 1, 1, 2, 3])))
def bits(s, lo, hi):
    out = set()
    for e in s.split(','):
        rng, _, st = e.partition('/'); st = int(st) if st else 1
        if rng == '*': a, b = lo, hi
        elif '-' in rng: a, b = map(int, rng.split('-'))
        else: a = b = int(rng)
        out |= set(range(a, b + 1, st))
    return out
def fires(expr, start, n):
    f = expr.split(); m, h, dom, mon, dow = (bits(f[i], *F[i]) for i in range(5))
    if 0 in dow or 7 in dow: dow |= {0, 7}
    star = f[2].startswith('*') or f[4].startswith('*')
    res = []; d = start.date()
    for _ in range(366 * 8):
        wd = (d.weekday() + 1) % 7  # Sunday = 0
        okd = (d.day in dom and wd in dow) if star else (d.day in dom or wd in dow)
        if d.month in mon and okd:
            for hh in sorted(h):
                for mm in sorted(m):
                    t = dt.datetime(d.year, d.month, d.day, hh, mm)
                    if t > start: res.append(t.strftime('%Y-%m-%dT%H:%M')); 
                    if len(res) == n: return res
        d += dt.timedelta(days=1)
    return res
start = dt.datetime(2026, 1, 1, 0, 0)
if __name__ != "__main__": pass
if __name__ == '__main__':
  with open('cases.jsonl', 'w') as o:
    for i in range(int(sys.argv[1])):
        e = ' '.join(field(j) for j in range(5))
        o.write(json.dumps({'id': i, 'expr': e, 'ref': fires(e, start, 12)}) + '\n')
