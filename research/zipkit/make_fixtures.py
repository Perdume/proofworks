#!/usr/bin/env python3
"""Real-writer ZIP fixtures for zipkit's reader and rewriter, with the facts a
reader must recover recorded in fixtures.tsv (from Python's zipfile, using the
raw name bytes).

  make_fixtures.py <outdir>

Writers: Python zipfile (plain, forced ZIP64, streamed with data descriptors,
archive comment), Info-ZIP zip 3.0 (raw UTF-8 names, no flag), Java
ZipOutputStream (UTF-8 + bit 11; MS949 names without flag), Go archive/zip,
and hand-built shapes: macOS Finder (NFD UTF-8, no flag, __MACOSX), Korean
Windows Explorer (CP949, no flag), Info-ZIP Unicode Path field (CP949 header
name + 0x7075 UTF-8), a self-extractor stub before the archive, and a data
descriptor without its signature.
"""
import io, os, shutil, struct, subprocess, sys, tempfile, unicodedata, zipfile, zlib

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
here = os.path.dirname(os.path.abspath(__file__))
made = []

def py_plain(path):
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('보고서/2026년 매출 정리.xlsx', b'PK fake xlsx ' * 50)
        z.writestr('readme.txt', b'hello ' * 40)
        z.writestr(zipfile.ZipInfo('빈 폴더/'), b'')
    made.append(path)

def py_zip64(path):
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED, allowZip64=True) as z:
        for i, n in enumerate(['a.txt', '나.txt', 'dir/다.bin']):
            zi = zipfile.ZipInfo(n, (2026, 1, 1, 0, 0, 0))
            zi.compress_type = zipfile.ZIP_DEFLATED
            with z.open(zi, 'w', force_zip64=True) as f:
                f.write(bytes([i]) * 3000)
    made.append(path)

class NoSeek(io.RawIOBase):
    def __init__(self, f): self.f = f
    def writable(self): return True
    def write(self, b): return self.f.write(b)
    def seekable(self): return False

def py_stream(path):
    with open(path, 'wb') as raw:
        with zipfile.ZipFile(NoSeek(raw), 'w', zipfile.ZIP_DEFLATED) as z:
            z.writestr('스트림/첫째.txt', '첫째 ' * 100)
            z.writestr('스트림/둘째.txt', b'\x00\x01' * 700)
            z.comment = '압축 설명'.encode('utf-8')
    made.append(path)

def infozip(path):
    d = tempfile.mkdtemp()
    os.makedirs(os.path.join(d, '보고서'))
    open(os.path.join(d, '보고서', '매출.txt'), 'w').write('매출 ' * 100)
    open(os.path.join(d, 'a.txt'), 'w').write('x')
    subprocess.run(['zip', '-q', '-X', '-r', os.path.abspath(path), '보고서', 'a.txt'], cwd=d, check=True,
                   env=dict(os.environ, LANG='C.UTF-8', LC_ALL='C.UTF-8'))
    shutil.rmtree(d)
    made.append(path)

def java(path, cs):
    subprocess.run(['java', os.path.join(here, 'fixtures', 'MakeZip.java'), os.path.abspath(path), cs, 'java'],
                   check=True, capture_output=True)
    made.append(path)

def golang(path):
    subprocess.run(['go', 'run', os.path.join(here, 'fixtures', 'makezip.go'), os.path.abspath(path)], check=True,
                   capture_output=True, env=dict(os.environ, GOFLAGS='-mod=mod', GO111MODULE='off'))
    made.append(path)

def build(entries, enc, flag, extra=lambda n, nb: b'', prefix=b'', descriptor=None):
    """Hand-built archive (stored entries). descriptor: None, 'sig' or 'nosig'."""
    out = bytearray(prefix); cd = bytearray()
    for name, data in entries:
        nb = enc(name); crc = zlib.crc32(data); ex = extra(name, nb)
        off = len(out) - len(prefix)
        f = flag | (8 if descriptor else 0)
        lc, ls, lu = (0, 0, 0) if descriptor else (crc, len(data), len(data))
        out += struct.pack('<IHHHHHIIIHH', 0x04034b50, 20, f, 0, 0x6000, 0x5c21, lc, ls, lu, len(nb), len(ex)) + nb + ex + data
        if descriptor == 'sig':
            out += struct.pack('<IIII', 0x08074b50, crc, len(data), len(data))
        elif descriptor == 'nosig':
            out += struct.pack('<III', crc, len(data), len(data))
        cd += struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 0x0314, 20, f, 0, 0x6000, 0x5c21, crc, len(data), len(data),
                          len(nb), len(ex), 0, 0, 0, 0o100644 << 16, off) + nb + ex
    n = len(entries)
    return bytes(out + cd + struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, n, n, len(cd), len(out) - len(prefix), 0))

files = [('보고서/2026년 매출 정리.xlsx', b'x' * 100), ('보고서/회의록_최종.hwp', b'y' * 50), ('사진/가족 여행.jpg', b'z' * 80)]

def mac(path):
    ents = files + [('__MACOSX/보고서/._2026년 매출 정리.xlsx', b'\x00\x05\x16\x07AppleDouble'), ('보고서/.DS_Store', b'\x00\x00\x00\x01Bud1')]
    open(path, 'wb').write(build(ents, lambda s: unicodedata.normalize('NFD', s).encode(), 0, descriptor='sig'))
    made.append(path)

def win(path):
    open(path, 'wb').write(build(files, lambda s: s.encode('cp949'), 0))
    made.append(path)

def unicode_path(path):
    def up(name, nb):
        u = name.encode('utf-8')
        return struct.pack('<HHBI', 0x7075, 5 + len(u), 1, zlib.crc32(nb)) + u
    open(path, 'wb').write(build(files, lambda s: s.encode('cp949'), 0, extra=up))
    made.append(path)

def sfx(path):
    open(path, 'wb').write(build(files, lambda s: s.encode('utf-8'), 0x800, prefix=b'MZ' + b'\x90' * 998))
    made.append(path)

def nosig(path):
    open(path, 'wb').write(build(files, lambda s: s.encode('utf-8'), 0x800, descriptor='nosig'))
    made.append(path)

py_plain(f'{out}/python-plain.zip')
py_zip64(f'{out}/python-zip64.zip')
py_stream(f'{out}/python-stream.zip')
infozip(f'{out}/infozip-utf8.zip')
java(f'{out}/java-utf8.zip', 'UTF-8')
java(f'{out}/java-ms949.zip', 'MS949')
golang(f'{out}/go.zip')
mac(f'{out}/mac-finder.zip')
win(f'{out}/windows-cp949.zip')
unicode_path(f'{out}/unicode-path.zip')
sfx(f'{out}/sfx-prefix.zip')
nosig(f'{out}/descriptor-nosig.zip')

with open(f'{out}/fixtures.tsv', 'w') as t:
    t.write('# file\tindex\tflags\tmethod\tcrc32\tsize\tname_hex\n')
    for p in made:
        with zipfile.ZipFile(p) as z:
            for i, zi in enumerate(z.infolist()):
                raw = zi.orig_filename.encode('utf-8' if zi.flag_bits & 0x800 else 'cp437')
                t.write(f'{os.path.basename(p)}\t{i}\t{zi.flag_bits:04x}\t{zi.compress_type}\t{zi.CRC:08x}\t{zi.file_size}\t{raw.hex()}\n')
            bad = z.testzip()
            assert bad is None, (p, bad)
print(f'{len(made)} fixtures written to {out}')
