#!/usr/bin/env python3
"""Read every archive zipfix fixed (tests/fix.rs with ZIPFIX_DUMP=<dir>) with
independent readers and require the names its authors meant.

  check_readers.py <dir>

Each <name>.zip has <name>.names: first line the target (utf8 or cp949),
then the intended names in order. Readers:
  - Python zipfile (UTF-8 target: as is; CP949 target: metadata_encoding='cp949'),
    names and testzip (CRC) for unencrypted archives;
  - Info-ZIP unzip -Z1 (UTF-8 target in a UTF-8 locale; CP949 target with -O cp949)
    and unzip -t (with the fixture password for encrypted ones);
  - bsdtar and 7z when installed (names, UTF-8 target).
"""
import os, shutil, subprocess, sys, zipfile

d = sys.argv[1]
PASSWORD = '암호1234'
env = dict(os.environ, LC_ALL='C.UTF-8')
extra = [t for t in ('bsdtar', '7z') if shutil.which(t)]
n = names = 0
for f in sorted(os.listdir(d)):
    if not f.endswith('.zip'):
        continue
    p = os.path.join(d, f)
    lines = open(p[:-4] + '.names', encoding='utf-8').read().split('\n')
    target, want = lines[0], [l for l in lines[1:] if l]
    kw = {'metadata_encoding': 'cp949'} if target == 'cp949' else {}
    with zipfile.ZipFile(p, **kw) as z:
        got = [i.filename for i in z.infolist()]
        assert got == want, (f, 'python', got, want)
        if not any(i.flag_bits & 1 for i in z.infolist()):
            assert z.testzip() is None, f
    cmd = ['unzip', '-Z1'] + (['-O', 'cp949'] if target == 'cp949' else []) + [p]
    got = subprocess.run(cmd, capture_output=True, env=env).stdout.decode('utf-8', 'replace').splitlines()
    assert got == want, (f, 'unzip', got, want)
    t = subprocess.run(['unzip', '-tqq', '-P', PASSWORD, p], capture_output=True, env=env)
    assert t.returncode == 0, (f, t.stdout, t.stderr)
    if target == 'utf8':
        if 'bsdtar' in extra:
            got = subprocess.run(['bsdtar', '-tf', p], capture_output=True, env=env).stdout.decode().splitlines()
            assert got == want, (f, 'bsdtar', got)
        if '7z' in extra:
            assert subprocess.run(['7z', 't', '-p' + PASSWORD, p], capture_output=True).returncode == 0, (f, '7z')
    n += 1
    names += len(want)
readers = ', '.join(['python-zipfile', 'unzip'] + extra)
print(f'zipfix readers ({readers}): {n} fixed archives, {names} names exactly as intended, CRC and passwords ok')

# Before fixing: how many intended names the same readers show for the original fixtures.
if len(sys.argv) > 2:
    fx = sys.argv[2]
    exp = {}
    for l in open(os.path.join(fx, 'expected.tsv'), encoding='utf-8').read().splitlines():
        if l.startswith('#'):
            continue
        f, i, name = l.split('\t', 2)
        exp.setdefault(f, []).append(name)
    tot = py_ok = uz_ok = 0
    refused = []
    for f, names in sorted(exp.items()):
        p = os.path.join(fx, f)
        try:
            with zipfile.ZipFile(p) as z:
                py = [i.filename for i in z.infolist()]
        except Exception as e:          # bit 11 over CP949 bytes: Python cannot open the archive
            py = []
            refused.append(f'{f} ({type(e).__name__})')
        uz = subprocess.run(['unzip', '-Z1', p], capture_output=True, env=env).stdout.decode('utf-8', 'replace').splitlines()
        for k, name in enumerate(names):
            if name == '-':
                continue
            tot += 1
            py_ok += k < len(py) and py[k] == name
            uz_ok += k < len(uz) and uz[k] == name
    print(f'before fixing, the same fixtures: python-zipfile shows {py_ok}/{tot} intended names, unzip {uz_ok}/{tot}'
          + (f'; python-zipfile cannot open {", ".join(refused)}' if refused else ''))
