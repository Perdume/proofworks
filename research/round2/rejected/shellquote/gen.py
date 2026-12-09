import json, random
R = random.Random(5)
A = list("qz =~#!$`'\"\\*?[]{}(),;&|<>^%@:-+\t\n\r") + ['\x01', '\x7f', '\u00a0', '\u2028', 'é', '\u3000']
S = ['', '-', '~', '#', '!', '=', 'q=z', '{q,z}', '$q', "'", '"', '\\', '\n', '\u00a0']
with open('strings.json', 'w') as o:
    xs = S + [''.join(R.choice(A) for _ in range(R.randint(1, 8))) for _ in range(3000)]
    json.dump(xs, o)
