#!/usr/bin/env python3
"""Track B / tar-desync micro-PoC: grammar-aware tar header-chain differential fuzzer.
Each archive = REG(pre) + <one mutated unit> + REG(post) + EOF variant. Oracles: CPython tarfile,
Go archive/tar, node-tar, tar-rs, GNU tar -t. DESYNC = two non-erroring oracles list different members."""
import collections, json, os, random, subprocess, sys, tarfile, time
B, N, D = 512, int(sys.argv[1]) if len(sys.argv) > 1 else 2000, '/tmp/tarfz'
def hdr(nm, size, tf=b'0', link=b'', raw=None, signed=False, hi=False):
    h = bytearray(B); h[0:100] = nm.ljust(100, b'\0'); h[100:124] = b'0000644\0' + b'0000000\0' * 2
    h[124:136] = raw if raw is not None else b'%011o\0' % size; h[136:148] = b'00000000000\0'
    h[156:157] = tf; h[157:257] = link.ljust(100, b'\0'); h[257:265] = b'ustar\x0000'; h[148:156] = b' ' * 8
    if hi: h[297:301] = b'\xff\xfe\xe9\x80'                       # high bytes in gname: signed != unsigned csum
    h[148:156] = b'%06o\0 ' % (sum(b - 256 if b > 127 else b for b in h) if signed else sum(h)); return bytes(h)
pad = lambda d: d + b'\0' * (-len(d) % B)
def pax(kv):
    out = b''
    for k, v in kv:
        body = b' %s=%s\n' % (k, v); n = len(body) + 1
        while n != len(str(n)) + len(body): n = len(str(n)) + len(body)
        out += str(n).encode() + body
    return out
def unit(r, i):
    nm, data = b'f%d' % i, r.choice([b'A' * r.randrange(1, 700), hdr(b'SMUG%d' % i, 3) + pad(b'evil')])
    k = r.randrange(7); ps = r.choice([0, 512, len(data), len(data) + 512]); hs = r.choice([0, len(data)])
    if k == 0: return 'reg', hdr(nm, len(data)) + pad(data)
    if k == 1: p = pax([(b'size', b'%d' % ps)]); return f'pax-size ps={ps==len(data)} hs={hs==len(data)}', hdr(b'PaxH/' + nm, len(p), b'x') + pad(p) + hdr(nm, hs) + pad(data)
    if k == 2: tf = r.choice(b'LK'); ln = b'L' * 120 + nm; return f'gnu-{chr(tf)}', hdr(b'././@LongLink', len(ln) + 1, bytes([tf])) + pad(ln + b'\0') + hdr(nm, len(data), link=b'x') + pad(data)
    if k == 3:
        p, ln = pax([(b'size', b'%d' % ps)]), b'N' * 110 + nm
        return f'pax-then-gnuL', hdr(b'x', len(p), b'x') + pad(p) + hdr(b'././@LongLink', len(ln) + 1, b'L') + pad(ln + b'\0') + hdr(nm, len(data)) + pad(data)
    if k == 4: tf = r.choice(b'123456'); return f'type{chr(tf)}-nonzero-size', hdr(nm, len(data), bytes([tf]), link=b'tgt') + pad(data)
    if k == 5:
        j = r.randrange(5); raw = [b' %010o\0' % len(data), b'%012o' % len(data), b'\x80' + len(data).to_bytes(11, 'big'), b'%011o ' % len(data), b'%011o\0' % len(data) + b'7'][j][:12]
        return f'size-enc{j}', hdr(nm, 0, raw=raw.ljust(12, b'\0')) + pad(data)
    s = r.random() < .5; return f'csum signed={s}', hdr(nm, len(data), signed=s, hi=True) + pad(data)
EOFS = [b'\0' * 1024, b'\0' * 512, b'', b'\0' * 512 + hdr(b'AFTER_EOF', 0) + b'\0' * 1024]
def py(p):
    out = []
    try:
        with tarfile.open(p, 'r:') as t: out += [m.name.rstrip('/') for m in t]
    except Exception: out.append('!ERR')
    return out
def gnu(p):
    r = subprocess.run(['tar', '-tf', p, '--quoting-style=literal'], capture_output=True)
    return [l.rstrip('/') for l in r.stdout.decode('latin-1').splitlines()] + (['!ERR'] if r.returncode else [])
batch = lambda cmd, ps: [json.loads(l) for l in subprocess.run(cmd, input='\n'.join(ps) + '\n', capture_output=True, text=True).stdout.splitlines()]
if __name__ == '__main__':
    os.makedirs(D, exist_ok=True); r, paths, labels = random.Random(1), [], []
    for i in range(N):
        lab, u = unit(r, i); e = r.randrange(4); p = f'{D}/{i}.tar'; paths.append(p); labels.append(f'{lab} eof{e}')
        open(p, 'wb').write(hdr(b'pre', 4) + pad(b'pre!') + u + hdr(b'post', 4) + pad(b'post') + EOFS[e])
    res, tm = {}, {}
    for name, fn in [('python', lambda: [py(p) for p in paths]), ('gnu', lambda: [gnu(p) for p in paths]), ('go', lambda: batch(['/tmp/bin/tar-go'], paths)),
                     ('rust', lambda: batch(['/tmp/bin/tar-rs'], paths)), ('node', lambda: batch(['node', os.path.dirname(os.path.abspath(__file__)) + '/oracles/node/oracle.js'], paths))]:
        t = time.time(); res[name] = fn(); tm[name] = N / (time.time() - t)
    desync, cls, pairs = 0, collections.Counter(), collections.Counter()
    for i in range(N):
        ok = {o: tuple(res[o][i]) for o in res if '!ERR' not in res[o][i]}
        if len(set(ok.values())) > 1:
            desync += 1; grp = collections.defaultdict(list); [grp[v].append(o) for o, v in ok.items()]
            cls[(labels[i].split(' eof')[0], ' | '.join(sorted('+'.join(g) for g in grp.values())))] += 1
            if cls[(labels[i].split(' eof')[0], ' | '.join(sorted('+'.join(g) for g in grp.values())))] == 1: print('EXAMPLE', paths[i], labels[i], json.dumps(ok))
    print('throughput archives/s:', {k: round(v) for k, v in tm.items()})
    print(f'archives={N} desync={desync} ({100*desync/N:.1f}%) distinct (shape, split) classes={len(cls)}')
    for (lab, split), c in cls.most_common(): print(f'{c:5d}  {lab:28s} {split}')
