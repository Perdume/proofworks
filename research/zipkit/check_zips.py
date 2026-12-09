#!/usr/bin/env python3
"""Read every archive zipkit wrote (tests/zip.rs with ZIPKIT_ZIPDUMP=<dir>)
with independent readers: Python zipfile (names, CRC via testzip, contents)
and Info-ZIP `unzip -t` / `unzip -Z1` (plus bsdtar and 7z when installed).
Each <name>.zip has a <name>.tsv: utf8-flag, name hex, CRC-32, size.

  check_zips.py <dir>
"""
import os, shutil, subprocess, sys, zipfile, zlib

d = sys.argv[1]
readers = ['python-zipfile', 'unzip']
for tool in ('bsdtar', '7z'):
    if shutil.which(tool):
        readers.append(tool)
n = entries = 0
for f in sorted(os.listdir(d)):
    if not f.endswith('.zip'):
        continue
    p = os.path.join(d, f)
    want = [l.split('\t') for l in open(p[:-4] + '.tsv').read().splitlines()]
    with zipfile.ZipFile(p) as z:
        infos = z.infolist()
        assert len(infos) == len(want), (f, len(infos), len(want))
        assert z.testzip() is None, f
        for zi, (utf8, h, crc, size) in zip(infos, want):
            name = bytes.fromhex(h)
            if utf8 == '1':
                assert zi.flag_bits & 0x800, (f, zi.filename)
                assert zi.filename == name.decode('utf-8'), (f, zi.filename)
            data = z.read(zi)
            assert f'{zlib.crc32(data):08x}' == crc and len(data) == int(size), (f, zi.filename)
            entries += 1
    r = subprocess.run(['unzip', '-tqq', p], capture_output=True)
    assert r.returncode == 0, (f, r.stdout, r.stderr)
    # Info-ZIP prints names as UTF-8 when bit 11 is set
    names = subprocess.run(['unzip', '-Z1', p], capture_output=True, env=dict(os.environ, LC_ALL='C.UTF-8')).stdout
    listed = names.decode('utf-8', 'replace').splitlines()
    for (utf8, h, _, _), got in zip(want, listed):
        if utf8 == '1':
            assert got == bytes.fromhex(h).decode('utf-8'), (f, got)
    if 'bsdtar' in readers:
        assert subprocess.run(['bsdtar', '-tf', p], capture_output=True).returncode == 0, f
    if '7z' in readers:
        assert subprocess.run(['7z', 't', p], capture_output=True).returncode == 0, f
    n += 1
print(f'zip readers ({", ".join(readers)}): {n} zipkit-written archives, {entries} entries, names and contents as intended')
