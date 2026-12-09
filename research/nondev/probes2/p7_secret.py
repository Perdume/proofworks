# Probe 7: GitHub classic token checksum (CRC-32 of the 30-char body, base62, 6 chars) separates real
# tokens from look-alikes (doc placeholders, truncated or edited tokens) that a prefix regex flags.
import random, re, zlib, string, time
A = string.digits + string.ascii_uppercase + string.ascii_lowercase
def b62(n, w=6):
    s = ''
    while n: n, r = divmod(n, 62); s = A[r] + s
    return s.rjust(w, '0')
def make():
    body = ''.join(random.choice(A) for _ in range(30)); return 'ghp_' + body + b62(zlib.crc32(body.encode()))
def valid(t):
    b = t[4:]; return len(b) == 36 and b62(zlib.crc32(b[:30].encode())) == b[30:]
rx = re.compile(r'ghp_[A-Za-z0-9]{36}')
real = [make() for _ in range(10000)]
fakes = ['ghp_' + 'x'*36, 'ghp_' + 'X'*36, 'ghp_' + '0'*36, 'ghp_1234567890abcdefghijklmnopqrstuvwxyz'] + \
        [''.join(random.choice(A) for _ in range(36)) for _ in range(100000)]
fakes = [f if f.startswith('ghp_') else 'ghp_' + f for f in fakes]
edited = [t[:-1] + random.choice([c for c in A if c != t[-1]]) for t in real[:10000]]
t0 = time.time()
print('real tokens flagged by regex:', sum(1 for t in real if rx.fullmatch(t)), '/ 10000; checksum-valid:', sum(map(valid, real)))
print('random/placeholder look-alikes flagged by regex:', sum(1 for t in fakes if rx.fullmatch(t)), f'/ {len(fakes)}; checksum-valid:', sum(map(valid, fakes)))
print('one-char-edited real tokens checksum-valid:', sum(map(valid, edited)), '/ 10000')
print(f'{(time.time()-t0)*1e6/ (len(real)+len(fakes)+len(edited)):.2f} us per token (Python)')
