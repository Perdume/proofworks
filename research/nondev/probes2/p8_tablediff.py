# Probe 8: keyed diff of two 50,000-row x 8-column tables (old/new staff list): rows added, removed,
# changed cells. Baseline speed in Python dicts; what a VLOOKUP-per-column approach has to do instead.
import random, time
random.seed(5)
def row(i): return [f'E{i:06d}', f'이름{i}', random.choice(['인사','재무','영업','개발']), f'010-{random.randrange(1000,9999)}-{random.randrange(1000,9999)}', str(random.randrange(3000,9000)*10000), random.choice(['정규','계약']), f'2020-0{random.randrange(1,9)}-1{random.randrange(0,9)}', '']
old = [row(i) for i in range(50000)]
new = [r[:] for r in old if random.random() > .01]
for r in random.sample(new, 2000): r[random.randrange(1, 8)] += '*'
new += [row(i) for i in range(50000, 50600)]
random.shuffle(new)
t = time.time()
o = {r[0]: r for r in old}; n = {r[0]: r for r in new}
added = [k for k in n if k not in o]; removed = [k for k in o if k not in n]
changed = [(k, c) for k in n if k in o for c in range(8) if n[k][c] != o[k][c]]
dt = time.time() - t
print(f'added {len(added)}, removed {len(removed)}, changed cells {len(changed)} in rows {len(set(k for k,_ in changed))}; {dt*1000:.0f} ms')
print(f'a VLOOKUP-per-column check would be {len(new)*7:,} lookups and still miss removed rows without a second pass')
