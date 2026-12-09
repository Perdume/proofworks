import json, random, struct
R = random.Random(13)
def num():
    k = R.random()
    if k < .3: return struct.unpack('<d', struct.pack('<Q', R.getrandbits(64)))[0]
    if k < .5: return R.choice([1e21, 1e20, 999999999999999999999.0, 1e-7, 1e-6, 1.5e-7, 9.999999999999999e20, 5e-324, 1.7976931348623157e308, -0.0, 2**53 + 2, 0.1, 1/3, 123456789012345680000.0, 4.35, 0.000001, 1e300, 2**-1074 * 3])
    if k < .7: return R.randint(-2**60, 2**60) * 1.0
    return R.uniform(-1e6, 1e6) * 10 ** R.randint(-30, 30)
KEYS = ['a', 'b', 'A', 'é', '\U0001F600', 'דּ', 'aa', '', '€', '1', '\U00010000', 'ö', 'z\u0000'[:1]]
def val(d=0):
    k = R.random()
    if d > 2 or k < .4: return num() if R.random() < .7 else R.choice(['x y', '\U0001F600', '\x1f', '"\\/', 'café', '\u007f', True, None])
    if k < .7: return {R.choice(KEYS) + R.choice(['', 'x', '\U0001F600']): val(d + 1) for _ in range(R.randint(1, 4))}
    return [val(d + 1) for _ in range(R.randint(0, 3))]
docs = []
for _ in range(3000):
    v = val()
    try: docs.append(json.dumps(v, ensure_ascii=False, allow_nan=False))
    except ValueError: pass
json.dump(docs, open('docs.json', 'w'), ensure_ascii=False); print(len(docs), 'docs')
