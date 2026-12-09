# Probe 12: a "fair" draw that anyone can re-run. Naive pick = random_byte % n is biased; rejection
# sampling over SHA-256 output is not. Commit (publish SHA-256 of the seed) before, reveal after.
import hashlib, collections
def naive(n, trials):
    c = collections.Counter()
    for i in range(trials): c[hashlib.sha256(b'seed%d' % i).digest()[0] % n] += 1
    return c
c = naive(100, 256000)
print('byte % 100 over 256,000 draws: entrants 0-55 get', round(sum(c[k] for k in range(56))/56), 'wins each, 56-99 get', round(sum(c[k] for k in range(56,100))/44), '(+50% for the low numbers)')
def pick(seed, n, counter):
    while True:
        h = hashlib.sha256(seed + counter.to_bytes(8, 'big')).digest(); counter += 1
        x = int.from_bytes(h[:8], 'big'); limit = (1 << 64) - (1 << 64) % n
        if x < limit: return x % n, counter
def shuffle(seed, items):
    items = list(items); ctr = 0
    for i in range(len(items) - 1, 0, -1):
        j, ctr = pick(seed, i + 1, ctr); items[i], items[j] = items[j], items[i]
    return items
seed = b'2026-12-09 apartment parking draw; public seed: KOSPI close 2,612.31'
commit = hashlib.sha256(seed).hexdigest()
order = shuffle(seed, [f'{d}동 {h}호' for d in (101, 102) for h in range(101, 106)])
print('commitment published before the draw:', commit[:16] + '…')
print('anyone re-running gets the same order:', order[:4], '…', order == shuffle(seed, [f'{d}동 {h}호' for d in (101, 102) for h in range(101, 106)]))
