#!/usr/bin/env python3
"""ZIP64 beyond 4 GiB (verify-full). Builds a sparse archive whose first entry
is 4.1 GiB of stored zeros (a hole on disk) and whose second entry starts past
the 4 GiB mark, so sizes and an offset need ZIP64 fields. Then:

  1. zipkit lists both entries with the right sizes, offset and names;
  2. zipkit rewrites the names (streaming copy, no 4 GiB buffer);
  3. Python zipfile and Info-ZIP unzip read the rewritten archive, and
     Python checks both entries' CRC-32 by reading them through.

  zip64_big.py <zipkit binary> <workdir>
"""
import os, struct, subprocess, sys, zipfile, zlib

zk, work = sys.argv[1], sys.argv[2]
os.makedirs(work, exist_ok=True)
src, dst, plan = (os.path.join(work, n) for n in ('big.zip', 'big-fixed.zip', 'plan.tsv'))
BIG = 4 * 1024**3 + 100 * 1024**2
crc = 0
zero = bytes(1 << 24)
for _ in range(BIG // len(zero)):
    crc = zlib.crc32(zero, crc)
crc = zlib.crc32(bytes(BIG % len(zero)), crc)
small = '작은 파일 '.encode() * 10
n1 = '큰파일.bin'.encode('cp949')                     # a CP949 name, flag clear, as Korean Windows writes
n2 = '보고서.txt'.encode('utf-8')                     # flagged UTF-8
with open(src, 'wb') as f:
    z64 = struct.pack('<HHQQ', 1, 16, BIG, BIG)
    f.write(struct.pack('<IHHHHHIIIHH', 0x04034b50, 45, 0, 0, 0, 0x5c21, crc, 0xFFFFFFFF, 0xFFFFFFFF, len(n1), len(z64)) + n1 + z64)
    f.seek(BIG, 1)
    off2 = f.tell()
    f.write(struct.pack('<IHHHHHIIIHH', 0x04034b50, 20, 0x800, 0, 0, 0x5c21, zlib.crc32(small), len(small), len(small), len(n2), 0) + n2 + small)
    cd_off = f.tell()
    cd = struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 0x0014, 45, 0, 0, 0, 0x5c21, crc, 0xFFFFFFFF, 0xFFFFFFFF, len(n1), 20, 0, 0, 0, 0x20, 0) + n1 + struct.pack('<HHQQ', 1, 16, BIG, BIG)
    e2 = struct.pack('<HHQ', 1, 8, off2)
    cd += struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 0x0314, 45, 0x800, 0, 0, 0x5c21, zlib.crc32(small), len(small), len(small), len(n2), len(e2), 0, 0, 0, 0o100644 << 16, 0xFFFFFFFF) + n2 + e2
    f.write(cd)
    zoff = f.tell()
    f.write(struct.pack('<IQHHIIQQQQ', 0x06064b50, 44, 45, 45, 0, 0, 2, 2, len(cd), cd_off))
    f.write(struct.pack('<IIQI', 0x07064b50, 0, zoff, 1))
    f.write(struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, 0xFFFF, 0xFFFF, 0xFFFFFFFF, 0xFFFFFFFF, 0))
size = os.path.getsize(src)
used = os.stat(src).st_blocks * 512
print(f'zip64: source {size / 1024**3:.2f} GiB ({used / 1024**2:.1f} MiB on disk, sparse)')
lst = subprocess.run([zk, 'list', src], capture_output=True, check=True).stdout.decode().splitlines()
assert lst[0].startswith('# entries=2 zip64=true'), lst[0]
row = lst[1].split('\t')
assert int(row[3]) == BIG and int(row[4]) == BIG and row[5] == f'{crc:08x}' and row[6] == n1.hex(), row
assert lst[2].split('\t')[6] == n2.hex()
open(plan, 'w').write(f"0\tutf8:{'큰파일.bin'.encode().hex()}\n1\tkeep\n")
subprocess.run([zk, 'rewrite', src, dst, plan], check=True)
with zipfile.ZipFile(dst) as z:
    names = [i.filename for i in z.infolist()]
    assert names == ['큰파일.bin', '보고서.txt'], names
    assert z.infolist()[1].header_offset > 0xFFFFFFFF
    for zi in z.infolist():
        with z.open(zi) as r:          # reading to the end checks the CRC-32
            while r.read(1 << 24):
                pass
listed = subprocess.run(['unzip', '-Z1', dst], capture_output=True, env=dict(os.environ, LC_ALL='C.UTF-8')).stdout.decode().splitlines()
assert listed == ['큰파일.bin', '보고서.txt'], listed
assert subprocess.run(['unzip', '-tqq', dst], capture_output=True).returncode == 0
print(f'zip64: 4.1 GiB entry + entry past 4 GiB: listed, renamed by streaming rewrite, read back by Python zipfile (CRC ok) and Info-ZIP unzip -t')
os.remove(src); os.remove(dst)
