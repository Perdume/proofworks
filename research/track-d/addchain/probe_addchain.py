# Probe D3: randomized sliding-window addition chains for crypto exponents vs addchain (Go) / best known.
import math, random, sys, time
P = {"curve25519_p": 2**255-19, "p256_p": 2**256-2**224+2**192+2**96-1, "p384_p": 2**384-2**128-2**96+2**32-1,
     "secp256k1_p": 2**256-2**32-977, "curve25519_l": 2**252+27742317777372353535851937790883648493,
     "p256_n": 0xFFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551,
     "p384_n": 0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFC7634D81F4372DDF581A0DB248B0A77AECEC196ACCC52973,
     "secp256k1_n": 0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEBAAEDCE6AF48A03BBFD25E8CD0364141}
REF = {"curve25519_p": (266, 265), "p256_p": (266, 266), "p384_p": (397, 396), "secp256k1_p": (269, 269),
       "curve25519_l": (283, 284), "p256_n": (294, 292), "p384_n": (434, 433), "secp256k1_n": (293, 290)}
def dict_chain(vals):  # greedy addition sequence: chain containing every value in vals
    ch = [1]; have = {1}
    for t in sorted(vals):
        while t not in have:
            r = t - max(c for c in ch if c <= t); a = max(c for c in ch if c <= r) if r else ch[-1]
            nxt = ch[-1] + a if ch[-1] + a <= t else t
            if nxt - a not in have and nxt not in have: a = max(c for c in ch if c <= nxt - 1); nxt = ch[-1] + a
            ch.append(nxt); have.add(nxt)
    return ch
def chain_for(e, rnd, W):  # random window partition (MSB->LSB), windows are odd values <= W bits
    b = bin(e)[2:]; i = 0; wins = []
    while i < len(b):
        if b[i] == '0': i += 1; continue
        w = W if rnd.random() < 0.85 else rnd.randint(1, W); j = min(len(b), i + w)
        while b[j-1] == '0': j -= 1
        wins.append((i, j, int(b[i:j], 2))); i = j
    ch = dict_chain({v for _, _, v in wins}); x = wins[0][2]; pos = wins[0][1]
    for (i, j, v) in wins[1:]:
        for _ in range(j - pos): ch.append(x * 2 if ch[-1] != x * 2 else x * 2); x *= 2
        x += v; ch.append(x); pos = j
    for _ in range(len(b) - pos): x *= 2; ch.append(x)
    assert x == e; return ch
def valid(ch):  # every element is the sum of two earlier ones
    s = set([ch[0]]); ok = ch[0] == 1
    for c in ch[1:]: ok &= any((c - a) in s for a in s); s.add(c)
    return ok
budget = float(sys.argv[1]) if len(sys.argv) > 1 else 10
for name, p in P.items():
    e = p - 2; rnd = random.Random(1); best = None; evals = 0; t0 = time.time()
    while time.time() - t0 < budget:
        ch = chain_for(e, rnd, rnd.randint(3, 6)); evals += 1
        if best is None or len(ch) < len(best): best = ch
    lb = math.ceil(math.log2(e) + math.log2(bin(e).count('1')) - 2.13)  # Schonhage lower bound
    L = len(best) - 1; a, k = REF[name]
    print(f"{name:13s} bits={e.bit_length()} wt={bin(e).count('1'):3d} probe={L} addchain={a} best_known={k} "
          f"gap_to_best={L-k:+d} schonhage_LB={lb} valid={valid(best)} evals={evals} ({evals/budget:.0f}/s)", flush=True)
