# "Realistic" cron lines: shapes commonly written in crontabs / CI / k8s, values random
import json, random, sys, datetime as dt
sys.argv += ['0']; from gen_ref import fires, start  # reuse reference
R = random.Random(11)
def r(a, b): return R.randint(a, b)
SHAPES = [
 lambda: f'{r(0,59)} {r(0,23)} * * *', lambda: f'*/{R.choice([5,10,15,20,30])} * * * *',
 lambda: f'{r(0,59)} {r(0,23)} * * {r(1,5)}-{r(5,6)}', lambda: f'{r(0,59)} {r(0,23)} * * {r(0,7)}',
 lambda: f'{r(0,59)} {r(0,23)} {r(1,28)} * *', lambda: f'{r(0,59)} */{R.choice([2,3,4,6,12])} * * *',
 lambda: f'{r(0,59)} {r(0,23)} */{R.choice([2,3,7,10])} * *', lambda: f'{r(0,59)} {r(0,23)} * * */{R.choice([2,3])}',
 lambda: f'{r(0,59)} {r(0,23)} {r(1,7)}-{r(8,14)} * {r(0,6)}', lambda: f'{r(0,59)} {r(0,23)} {r(1,28)} * {r(1,5)}',
 lambda: f'0 {r(0,11)},{r(12,23)} * * {r(1,5)}', lambda: f'{r(0,59)} {r(0,23)} {r(1,31)} {r(1,12)} *',
 lambda: f'{r(0,59)} {r(0,23)} * * 1-5', lambda: f'{r(0,59)} {r(0,23)} 1 */{R.choice([2,3,6])} *',
 lambda: f'{r(0,59)} {r(9,17)} * * 0,6', lambda: f'{r(0,59)} {r(0,23)} * * 5-7',
]
with open('cases.jsonl', 'w') as o:
    for i in range(1600):
        e = SHAPES[i % len(SHAPES)]()
        o.write(json.dumps({'id': i, 'expr': e, 'ref': fires(e, start, 12)}) + '\n')
