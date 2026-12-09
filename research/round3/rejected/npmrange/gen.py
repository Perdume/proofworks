# npm range strings x versions; oracle = node-semver satisfies() (npm itself)
import json, random
R = random.Random(21)
N = ['0', '1', '2']
def ver(partial=True):
    k = R.choice([1, 2, 3, 3, 3]) if partial else 3
    parts = [R.choice(N + (['x', '*', 'X'] if partial and R.random() < .2 else [])) for _ in range(k)]
    v = '.'.join(parts)
    if k == 3 and R.random() < .35 and 'x' not in v and '*' not in v and 'X' not in v:
        v += '-' + R.choice(['alpha', 'beta.1', 'rc.0', '0', 'alpha.2'])
    return v
def comp():
    k = R.random()
    if k < .2: return ver()
    if k < .35: return R.choice(['^', '~']) + ver()
    if k < .45: return f'{ver()} - {ver()}'
    if k < .5: return R.choice(['*', '', 'x'])
    return R.choice(['<', '<=', '>', '>=', '=']) + ver()
def rng(): return ' || '.join(' '.join(comp() for _ in range(R.choice([1, 1, 2]))) for _ in range(R.choice([1, 1, 2])))
ranges = sorted({rng() for _ in range(700)})
vers = sorted({ver(False) for _ in range(200)})
pairs = [(R.choice(vers), R.choice(ranges)) for _ in range(6000)]
json.dump({'pairs': pairs}, open('cases.json', 'w'))
print(len(ranges), 'ranges', len(vers), 'versions', len(pairs), 'pairs')
