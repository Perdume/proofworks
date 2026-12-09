import random, sys
rnd = random.Random(7)
def cpy_enc(cps):
    s = "".join(chr(c) for c in cps)
    try: return s.encode('punycode').decode('ascii')
    except Exception as e: return "ERR:"+type(e).__name__
# generate random code-point sequences (BMP + some astral), compare CPython vs node
cases=[]
for _ in range(4000):
    n=rnd.randint(0,12)
    cps=[]
    for _ in range(n):
        r=rnd.random()
        if r<0.4: cps.append(rnd.randint(0x20,0x7e))     # ASCII
        elif r<0.85: cps.append(rnd.randint(0xa0,0xffff)) # BMP
        else: cps.append(rnd.randint(0x10000,0x10ffff))   # astral
        # avoid surrogates
        if 0xd800<=cps[-1]<=0xdfff: cps[-1]=0x41
    cases.append(cps)
import json
out=[(cps, cpy_enc(cps)) for cps in cases]
json.dump(out, open('/tmp/py38.json','w'))
print("wrote",len(out))
