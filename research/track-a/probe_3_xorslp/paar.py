# Probe 3a: XOR count of the RS(10,4) Cauchy bitmatrix (GF(2^8), poly 0x11d): naive vs Paar greedy CSE,
# plus randomized-restart Paar to measure how much search moves the count. Writes the best schedule.
import random, time, sys, functools
def gmul(a, b):
    r = 0
    while b:
        if b & 1: r ^= a
        a = (a << 1) ^ (0x11d if a & 0x80 else 0); b >>= 1
    return r
inv = {a: next(b for b in range(1, 256) if gmul(a, b) == 1) for a in range(1, 256)}
K, M = 10, 4
C = [[inv[(K + i) ^ j] for j in range(K)] for i in range(M)]          # Cauchy: 1/(x_i + y_j)
rows = []                                                              # 32 output bits over 80 input bits
for i in range(M):
    for bit in range(8):
        rows.append({8 * j + c for j in range(K) for c in range(8) if (gmul(C[i][j], 1 << c) >> bit) & 1})
naive = sum(len(r) - 1 for r in rows)
def paar(rows, rng=None):
    rows = [set(r) for r in rows]; nxt = 80; sched = []
    while True:
        cnt = {}
        for r in rows:
            s = sorted(r)
            for a in range(len(s)):
                for b in range(a + 1, len(s)): cnt[s[a], s[b]] = cnt.get((s[a], s[b]), 0) + 1
        if not cnt or max(cnt.values()) < 2: break
        best = max(cnt.values()); cands = [p for p, c in cnt.items() if c == best]
        a, b = rng.choice(cands) if rng else cands[0]
        sched.append((nxt, a, b))
        for r in rows:
            if a in r and b in r: r -= {a, b}; r.add(nxt)
        nxt += 1
    return len(sched) + sum(len(r) - 1 for r in rows), sched, rows
t = time.time(); det, sched, out = paar(rows); td = time.time() - t
print(f"RS(10,4) Cauchy bitmatrix 32x80: ones={sum(map(len, rows))} naive_xors={naive} paar_xors={det} "
      f"({100 * det / naive:.1f}% of naive) in {td:.2f}s")
rng = random.Random(1); best = det; runs = 0; t = time.time()
while time.time() - t < float(sys.argv[1] if len(sys.argv) > 1 else 60):
    c, s, o = paar(rows, rng); runs += 1
    if c < best: best, sched, out = c, s, o
print(f"randomized Paar: {runs} restarts in {time.time() - t:.0f}s ({runs / (time.time() - t):.1f}/s) -> best {best} xors "
      f"({100 * best / naive:.1f}% of naive)")
expand = {i: {i} for i in range(80)}                                   # check: schedule reproduces every row
for d, a, b in sched: expand[d] = expand[a] ^ expand[b]
assert all(functools.reduce(set.__xor__, [expand[x] for x in o], set()) == r for o, r in zip(out, rows))
with open("schedule.txt", "w") as f:                                   # temp ops, then 32 output rows
    f.write(f"{len(sched)}\n" + "".join(f"{d} {a} {b}\n" for d, a, b in sched))
    f.write("".join(" ".join(map(str, sorted(r))) + "\n" for r in out))
