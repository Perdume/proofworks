import json, random
R = random.Random(9)
def deb():
    up = R.choice('0123456789') + ''.join(R.choice('0123456789...~~++ab') for _ in range(R.randint(0, 6)))
    v = up
    if R.random() < .3: v = f'{R.randint(0, 2)}:' + v
    if R.random() < .5: v += '-' + ''.join(R.choice('0123456789.~+ub') for _ in range(R.randint(1, 4)))
    return v
def pep():
    v = '.'.join(R.choice(['0', '1', '2', '10', '01']) for _ in range(R.randint(1, 4)))
    if R.random() < .2: v = f'{R.randint(1, 2)}!' + v
    if R.random() < .4: v += R.choice(['a', 'b', 'rc', 'alpha', 'beta', 'c', 'pre', 'preview']) + str(R.randint(0, 2))
    if R.random() < .3: v += R.choice(['.post', '-', '.r', 'rev']) + str(R.randint(0, 2))
    if R.random() < .3: v += '.dev' + str(R.randint(0, 2))
    if R.random() < .2: v += '+' + R.choice(['abc', '1', 'a.1', '1.a', 'ubuntu-1', '01'])
    return v
def sem():
    v = '.'.join(str(R.choice([0, 1, 2, 10])) for _ in range(3))
    if R.random() < .6: v += '-' + '.'.join(R.choice(['alpha', 'beta', 'rc', '0', '1', '11', '2', 'a1', 'x-y', '-', 'A', 'Z']) for _ in range(R.randint(1, 3)))
    if R.random() < .2: v += '+' + R.choice(['b1', '001', 'x.y'])
    return v
out = {}
for name, g in [('deb', deb), ('pep440', pep), ('semver', sem)]:
    vs = sorted({g() for _ in range(400)})
    pairs = [(R.choice(vs), R.choice(vs)) for _ in range(4000)]
    out[name] = {'versions': vs, 'pairs': pairs}
json.dump(out, open('cases.json', 'w'))
print({k: len(v['versions']) for k, v in out.items()})
