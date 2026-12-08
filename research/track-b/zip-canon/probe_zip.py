#!/usr/bin/env python3
"""Track B / zip-canon micro-PoC: differential probe over the ZIP "central directory vs local header vs EOCD"
semantic gaps (cf. USENIX Security '25 "My ZIP isn't your ZIP"). Oracles: CPython zipfile, Go archive/zip,
Rust zip, node yauzl, Info-ZIP `unzip -Z1`. DESYNC = two non-erroring oracles report different member sets."""
import collections, json, os, struct, subprocess, sys, time, zipfile
D, N = '/tmp/zipfz', int(sys.argv[1]) if len(sys.argv) > 1 else 2000
def lfh(name, data, meth=0):  # local file header + data (no data descriptor)
    nm = name.encode()
    return struct.pack('<IHHHHHIIIHH', 0x04034b50, 20, 0, meth, 0, 0, 0, len(data), len(data), len(nm), 0) + nm + data
def cen(name, off, data, meth=0):  # central directory record
    nm = name.encode()
    return struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 20, 20, 0, meth, 0, 0, 0, len(data), len(data),
                       len(nm), 0, 0, 0, 0, 0, off) + nm
def eocd(nrec, cdsize, cdoff, comment=b''):
    return struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, nrec, nrec, cdsize, cdoff, len(comment)) + comment
def build(k, i):
    a, b = f'good{i}.txt', f'EVIL{i}.sh'
    if k == 0:  # baseline: one honest entry
        body = lfh(a, b'ok'); cd = cen(a, 0, b'ok'); return body + cd + eocd(1, len(cd), len(body))
    if k == 1:  # LFH name != CD name (classic parser split: trust-LFH vs trust-CD)
        body = lfh(a, b'ok'); cd = cen(b, 0, b'ok'); return body + cd + eocd(1, len(cd), len(body))
    if k == 2:  # extra LFH not in CD (scanner sees it, CD-only parser does not)
        l1 = lfh(a, b'ok'); l2 = lfh(b, b'evil'); cd = cen(a, 0, b'ok'); return l1 + l2 + cd + eocd(1, len(cd), len(l1 + l2))
    if k == 3:  # CD lists entry with no matching LFH
        body = lfh(a, b'ok'); cd = cen(a, 0, b'ok') + cen(b, 999, b'evil'); return body + cd + eocd(2, len(cd), len(body))
    if k == 4:  # EOCD comment that itself contains a second, different EOCD (last-EOCD scanners differ)
        body = lfh(a, b'ok'); cd = cen(a, 0, b'ok'); e1 = eocd(1, len(cd), len(body)); inner = eocd(0, 0, 0)
        return body + cd + eocd(1, len(cd), len(body), comment=inner)
    if k == 5:  # prepended junk before first LFH; offsets point past the junk (polyglot-style)
        junk = b'#!/junk\n' * 4; body = lfh(a, b'ok'); cd = cen(a, len(junk), b'ok')
        return junk + body + cd + eocd(1, len(cd), len(junk) + len(body))
    if k == 6:  # two EOCDs back to back with different counts
        body = lfh(a, b'ok'); cd = cen(a, 0, b'ok'); return body + cd + eocd(1, len(cd), len(body)) + eocd(0, 0, 0)
    # k == 7: nrec in EOCD disagrees with number of CD records present
    l1 = lfh(a, b'ok'); l2 = lfh(b, b'evil'); cd = cen(a, 0, b'ok') + cen(b, len(l1), b'evil')
    return l1 + l2 + cd + eocd(1, len(cd), len(l1 + l2))
def py(p):
    try:
        with zipfile.ZipFile(p) as z: return z.namelist()
    except Exception: return ['!ERR']
def unzip(p):
    r = subprocess.run(['unzip', '-Z1', p], capture_output=True, text=True)
    return r.stdout.splitlines() + (['!ERR'] if r.returncode not in (0, 1) else [])
def stream(p):  # streaming view: scan local file headers front-to-back (what a streaming scanner/AV sees)
    d = open(p, 'rb').read(); out = []; i = 0
    while i + 30 <= len(d):
        if d[i:i + 4] != b'PK\x03\x04': break
        n, m, csz = struct.unpack('<HH', d[i + 26:i + 30])[0], struct.unpack('<H', d[i + 28:i + 30])[0], struct.unpack('<I', d[i + 18:i + 22])[0]
        name = d[i + 30:i + 30 + n].decode('latin-1'); out.append(name); i += 30 + n + m + csz
    return out
batch = lambda cmd, ps: [json.loads(l) for l in subprocess.run(cmd, input='\n'.join(ps) + '\n', capture_output=True, text=True).stdout.splitlines()]
if __name__ == '__main__':
    os.makedirs(D, exist_ok=True); paths, labels = [], []
    names = ['baseline', 'LFH!=CD-name', 'extra-LFH-not-in-CD', 'CD-entry-no-LFH', 'EOCD-in-comment', 'prepended-junk', 'double-EOCD', 'EOCD-count-mismatch']
    for i in range(N):
        k = i % 8; p = f'{D}/{i}.zip'; open(p, 'wb').write(build(k, i)); paths.append(p); labels.append(names[k])
    res, tm = {}, {}
    here = os.path.dirname(os.path.abspath(__file__)) + '/oracles'
    for name, fn in [('cd-python', lambda: [py(p) for p in paths]), ('unzip', lambda: [unzip(p) for p in paths]),
                     ('cd-go', lambda: batch(['/tmp/bin/zip-go'], paths)), ('cd-rust', lambda: batch(['/tmp/bin/zip-rs'], paths)),
                     ('cd-yauzl', lambda: batch(['node', here + '/node/oracle.js'], paths)), ('stream-lfh', lambda: [stream(p) for p in paths])]:
        t = time.time(); res[name] = fn(); tm[name] = N / (time.time() - t)
    desync, cls = 0, collections.Counter()
    seen = set()
    for i in range(N):
        ok = {o: tuple(res[o][i]) for o in res if '!ERR' not in res[o][i]}
        if len(set(ok.values())) > 1:
            desync += 1; grp = collections.defaultdict(list); [grp[v].append(o) for o, v in ok.items()]
            import re
            norm = lambda v: '[' + ','.join(re.sub(r'\d+', 'N', x) for x in v) + ']'
            key = (labels[i], ' vs '.join(sorted('+'.join(sorted(g)) + '=' + norm(v) for v, g in grp.items())))
            cls[key] += 1
            if key not in seen: seen.add(key); print('EX', labels[i], json.dumps(ok))
    print('throughput zips/s:', {k: round(v) for k, v in tm.items()})
    print(f'zips={N} desync={desync} ({100*desync/N:.1f}%) classes={len(cls)}')
    for (lab, split), c in cls.most_common(): print(f'{c:5d}  {lab:22s} {split}')
