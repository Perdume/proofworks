# advisory / package.json style ranges (GHSA "vulnerable_version_range" shapes + common dependency specs)
import json, random
R = random.Random(5)
def v(pre=.25):
    s = f'{R.randint(0, 3)}.{R.randint(0, 12)}.{R.randint(0, 12)}'
    return s + (R.choice(['-alpha.1', '-beta', '-rc.2', '-0', '-next.3']) if R.random() < pre else '')
SH = [lambda: f'< {v()}', lambda: f'<= {v()}', lambda: f'>= {v()}, < {v()}'.replace(',', ''), lambda: f'>= {v()} < {v()}',
      lambda: f'>={v()} <{v()}', lambda: f'^{v(.1)}', lambda: f'~{v(.1)}', lambda: f'{R.randint(0,3)}.x', lambda: f'{R.randint(0,3)}.{R.randint(0,9)}.x',
      lambda: f'>= {v()} <= {v()}', lambda: f'= {v()}', lambda: f'{v()}', lambda: f'<{v()} || >={v()} <{v()}', lambda: f'*', lambda: f'>{v()}',
      lambda: f'^{R.randint(0,3)}.{R.randint(0,9)}', lambda: f'~{R.randint(0,3)}', lambda: f'{v(0)} - {v(0)}']
ranges = [SH[i % len(SH)]() for i in range(900)]
vers = sorted({v(.3) for _ in range(300)})
pairs = [(R.choice(vers), R.choice(ranges)) for _ in range(8000)]
json.dump({'pairs': pairs}, open('cases.json', 'w'))
