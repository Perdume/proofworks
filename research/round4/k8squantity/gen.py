import json, random
R = random.Random(31)
SUF = ['', '', 'Ki', 'Mi', 'Gi', 'Ti', 'Pi', 'Ei', 'n', 'u', 'm', 'k', 'M', 'G', 'T', 'P', 'E', 'e3', 'E-2', 'e+1', 'e0', 'K', 'mi', 'Gb', 'i', 'e']
def num():
    k = R.random()
    if k < .5: s = str(R.choice([0, 1, 2, 5, 10, 100, 128, 250, 512, 1000, 1024, 1500, 999999999, 12345678901234567890]))
    elif k < .8: s = f'{R.randint(0, 999)}.{R.choice(["5", "25", "125", "0", "1", "001", "333333333333333333"])}'
    else: s = R.choice(['.5', '5.', '0.0001', '00012', '1_000', ' 1', '', '+1', '-1', '1.5.5'])
    if R.random() < .15: s = R.choice(['+', '-']) + s
    return s
qs = sorted({num() + R.choice(SUF) for _ in range(4000)})
json.dump(qs, open('qs.json', 'w')); print(len(qs), 'quantity strings')
