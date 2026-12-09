# Probe 3: (a) a zip as macOS Finder writes it (UTF-8 NFD names, flag bit 11 clear, __MACOSX/ and ._ files)
# and (b) one as Korean Windows Explorer writes it (CP949 names, flag clear). How do readers list them?
# Then rewrite names only (NFC UTF-8 + bit 11, junk dropped) and check data bytes/CRC are untouched.
import struct, zlib, unicodedata, zipfile, subprocess, time, os, random
def build(entries, enc_name, flag):
    out = bytearray(); cd = bytearray()
    for name, data in entries:
        nb = enc_name(name); crc = zlib.crc32(data)
        off = len(out)
        out += struct.pack('<IHHHHHIIIHH', 0x04034b50, 20, flag, 0, 0, 0x21, crc, len(data), len(data), len(nb), 0) + nb + data
        cd += struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 0x031e, 20, flag, 0, 0, 0x21, crc, len(data), len(data), len(nb), 0, 0, 0, 0, 0o100644 << 16, off) + nb
    n = len(entries)
    return bytes(out + cd + struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, n, n, len(cd), len(out), 0))
files = [('보고서/2026년 매출 정리.xlsx', b'x'*100), ('보고서/회의록_최종.hwp', b'y'*50), ('사진/가족 여행 🍊.jpg', b'z'*80)]
mac = files + [('__MACOSX/보고서/._2026년 매출 정리.xlsx', b'AppleDouble'), ('보고서/.DS_Store', b'ds')]
open('mac.zip','wb').write(build(mac, lambda s: unicodedata.normalize('NFD', s).encode('utf-8'), 0))
win = [(n, d) for n, d in files if '🍊' not in n] + [('사진/가족 여행.jpg', b'z'*80)]
open('win.zip','wb').write(build(win, lambda s: s.encode('cp949'), 0))
def py_names(p): return [i.filename for i in zipfile.ZipFile(p).infolist()]
def unzip_names(p):
    r = subprocess.run(['unzip','-Z1',p], capture_output=True); return r.stdout.decode('utf-8','replace').splitlines()
for p in ['mac.zip','win.zip']:
    print(p, 'python zipfile:', py_names(p)[:2]); print(p, 'Info-ZIP unzip:', unzip_names(p)[:2])
    ok = [n for n in py_names(p) if unicodedata.is_normalized('NFC', n) and n in [f[0] for f in files] + ['사진/가족 여행.jpg']]
    print(p, 'names readable as intended NFC by python zipfile:', len(ok), '/', len(py_names(p)))
# --- rewrite: names only ---
def fix(src):
    b = open(src,'rb').read(); e = b.rindex(b'PK\x05\x06')
    _,_,_,_,n,cdsize,cdoff,_ = struct.unpack('<IHHHHIIH', b[e:e+22])
    p = cdoff; ents = []
    for _ in range(n):
        h = struct.unpack('<IHHHHHHIIIHHHHHII', b[p:p+46]); nl,el,cl = h[10],h[11],h[12]
        raw = b[p+46:p+46+nl]; flag = h[3]
        if flag & 0x800: name = raw.decode('utf-8')
        else:
            try: name = raw.decode('utf-8')
            except UnicodeDecodeError: name = raw.decode('cp949')
        name = unicodedata.normalize('NFC', name)
        ents.append((h, name, b[p+46+nl:p+46+nl+el], b[p+46+nl+el:p+46+nl+el+cl]))
        p += 46+nl+el+cl
    out = bytearray(); cd = bytearray(); kept = 0
    for h, name, extra, comment in ents:
        base = name.rsplit('/',1)[-1]
        if name.startswith('__MACOSX/') or base == '.DS_Store' or base.startswith('._'): continue
        lo = h[16]; lh = struct.unpack('<IHHHHHIIIHH', b[lo:lo+30])
        data = b[lo+30+lh[9]+lh[10]: lo+30+lh[9]+lh[10]+h[8]]
        nb = name.encode('utf-8'); off = len(out)
        out += struct.pack('<IHHHHHIIIHH', lh[0], lh[1], lh[2]|0x800, *lh[3:9], len(nb), 0) + nb + data
        hh = list(h); hh[3] |= 0x800; hh[10] = len(nb); hh[11] = 0; hh[12] = 0; hh[16] = off
        cd += struct.pack('<IHHHHHHIIIHHHHHII', *hh) + nb; kept += 1
    return bytes(out + cd + struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, kept, kept, len(cd), len(out), 0))
for p in ['mac.zip','win.zip']:
    open('fixed-'+p,'wb').write(fix(p))
    z = zipfile.ZipFile('fixed-'+p); bad = z.testzip()
    print('fixed-'+p, 'python:', py_names('fixed-'+p), 'unzip:', unzip_names('fixed-'+p)[:1], 'crc test:', 'ok' if bad is None else bad)
# throughput of a names-only rewrite on a 1,000-entry, ~200 MB archive
big = [(f'폴더{i//100}/파일 {i}번 보고서.pdf', os.urandom(200_000)) for i in range(1000)]
open('big.zip','wb').write(build(big, lambda s: unicodedata.normalize('NFD', s).encode('utf-8'), 0))
t = time.time(); fx = fix('big.zip'); dt = time.time()-t
print(f'big.zip {os.path.getsize("big.zip")/1e6:.0f} MB, 1000 entries: names-only rewrite {dt*1000:.0f} ms in Python ({os.path.getsize("big.zip")/1e6/dt:.0f} MB/s); testzip:', zipfile.ZipFile(__import__("io").BytesIO(fx)).testzip())
