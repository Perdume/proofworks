#!/usr/bin/env python3
"""Archives in the shapes Korean users actually receive, each with the names
its author meant (expected.tsv: file, index, intended name or `-` for an entry
zipfix should drop). The shapes are rebuilt here byte by byte from what each
program is documented or observed to write; they are not captures.

  make_fixtures.py <outdir>

  mac-finder       Archive Utility: NFD UTF-8, no flag, data descriptors, UT/ux
                   extras, __MACOSX/._ AppleDouble, .DS_Store, version made by Unix
  windows-explorer Korean Windows "Send to > Compressed folder": CP949, no flag,
                   host FAT, Thumbs.db and desktop.ini picked up from the folder
  alzip-unicode    CP949 header name plus an Info-ZIP Unicode Path (0x7075) field
  sevenzip         UTF-8 with bit 11, host FAT (version made by 0x3F), NTFS extra
  flag-lies        bit 11 set over CP949 bytes (seen from old Korean tools)
  linux-infozip    Info-ZIP zip 3.0 on Linux: raw UTF-8 names, no flag
  encrypted        Info-ZIP `zip -P`: raw UTF-8 names, traditional PKWARE encryption
  hostile          ../ escapes, absolute and drive paths, backslashes, names
                   Windows refuses, NFD and NFC twins, case twins
  mixed            one archive with mac, Windows and flagged names together
  emoji            names CP949 cannot hold (for the --cp949 target)
"""
import os, shutil, struct, subprocess, sys, tempfile, unicodedata, zlib

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
expected = []

def nfd(s): return unicodedata.normalize('NFD', s).encode('utf-8')
def u8(s): return s.encode('utf-8')
def cp(s): return s.encode('cp949')

def build(path, entries, made_by=0x0314, descriptor=False):
    """entries: (name_bytes, data, flag, extra_local, extra_central, external_attr)."""
    o = bytearray(); cd = bytearray()
    for nb, data, flag, xl, xc, ext in entries:
        crc = zlib.crc32(data)
        method = 8 if len(data) > 64 else 0
        body = zlib.compress(data, 6)[2:-4] if method == 8 else data
        f = flag | (8 if descriptor else 0)
        off = len(o)
        lc, ls, lu = (0, 0, 0) if descriptor else (crc, len(body), len(data))
        o += struct.pack('<IHHHHHIIIHH', 0x04034b50, 20, f, method, 0x6000, 0x5c21, lc, ls, lu, len(nb), len(xl)) + nb + xl + body
        if descriptor:
            o += struct.pack('<IIII', 0x08074b50, crc, len(body), len(data))
        cd += struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, made_by, 20, f, method, 0x6000, 0x5c21, crc, len(body), len(data),
                          len(nb), len(xc), 0, 0, 0, ext, off) + nb + xc
    n = len(entries)
    open(os.path.join(out, path), 'wb').write(bytes(o + cd + struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, n, n, len(cd), len(o), 0)))

def expect(path, names):
    for i, n in enumerate(names):
        expected.append((path, i, n))

F, D = 0o100644 << 16, (0o040755 << 16) | 0x10
ut = struct.pack('<HHBI', 0x5455, 5, 1, 1767225600)
ux = struct.pack('<HHBBIBI', 0x7875, 11, 1, 4, 501, 4, 20)
doc = '분기별 매출 보고서 내용입니다. '.encode() * 20

# macOS Finder
mac = [('보고서/', b'', D), ('보고서/2026년 1분기 매출.xlsx', doc, F), ('보고서/회의록(최종).hwp', doc[:300], F),
       ('보고서/사진/가족 여행 🍊.jpg', bytes(range(256)) * 3, F), ('보고서/.DS_Store', b'\0\0\0\1Bud1' + bytes(40), F),
       ('__MACOSX/', b'', D), ('__MACOSX/보고서/', b'', D), ('__MACOSX/보고서/._2026년 1분기 매출.xlsx', b'\0\5\x16\7' + bytes(60), F)]
build('mac-finder.zip', [(nfd(n), d, 0, ut + ux, ut, e) for n, d, e in mac], 0x0315, descriptor=True)
expect('mac-finder.zip', ['보고서/', '보고서/2026년 1분기 매출.xlsx', '보고서/회의록(최종).hwp', '보고서/사진/가족 여행 🍊.jpg', '-', '-', '-', '-'])

# Korean Windows Explorer
win = [('계약서/', b'', 0x10), ('계약서/2026 용역 계약서.hwp', doc, 0x20), ('계약서/견적서_v2.xlsx', doc[:500], 0x20),
       ('계약서/Thumbs.db', bytes(80), 0x26), ('계약서/desktop.ini', b'[.ShellClassInfo]\r\n', 0x26), ('똠방각하.txt', b'x', 0x20)]
build('windows-explorer.zip', [(cp(n), d, 0, b'', b'', e) for n, d, e in win], 0x0014)
expect('windows-explorer.zip', ['계약서/', '계약서/2026 용역 계약서.hwp', '계약서/견적서_v2.xlsx', '-', '-', '똠방각하.txt'])

# ALZip / Bandizip style: CP949 + Unicode Path
def up(name):
    b = cp(name); u = u8(name)
    return struct.pack('<HHBI', 0x7075, 5 + len(u), 1, zlib.crc32(b)) + u
alz = ['자료/설명서.pdf', '자료/표지 그림.png', '자료/참고문헌 목록.txt']
build('alzip-unicode.zip', [(cp(n), doc, 0, up(n), up(n), 0x20) for n in alz], 0x0014)
expect('alzip-unicode.zip', alz)

# 7-Zip: UTF-8 + bit 11, host FAT, NTFS extra
ntfs = struct.pack('<HHIHHQQQ', 0x000A, 32, 0, 1, 24, 0, 0, 0)
sz = ['프로젝트/', '프로젝트/기획안 최종본.docx', '프로젝트/일정표.xlsx']
build('sevenzip.zip', [(u8(n), b'' if n.endswith('/') else doc, 0x800, ntfs, ntfs, 0x10 if n.endswith('/') else 0x20) for n in sz], 0x003F)
expect('sevenzip.zip', sz)

# bit 11 over CP949 bytes
fl = ['이력서.hwp', '자기소개서.docx']
build('flag-lies.zip', [(cp(n), doc, 0x800, b'', b'', 0x20) for n in fl], 0x0014)
expect('flag-lies.zip', fl)

# Info-ZIP on Linux (raw UTF-8), plain and encrypted
def infozip(path, names, password=None):
    d = tempfile.mkdtemp()
    for n in names:
        p = os.path.join(d, n)
        if n.endswith('/'):
            os.makedirs(p, exist_ok=True)
        else:
            os.makedirs(os.path.dirname(p) or d, exist_ok=True)
            open(p, 'wb').write(doc)
    cmd = ['zip', '-q', '-X', '-D'] + (['-P', password] if password else []) + [os.path.abspath(os.path.join(out, path))] + [n for n in names if not n.endswith('/')]
    subprocess.run(cmd, cwd=d, check=True, env=dict(os.environ, LC_ALL='C.UTF-8'))
    shutil.rmtree(d)
    expect(path, [n for n in names if not n.endswith('/')])
lin = ['문서/연구 노트.md', '문서/데이터.csv']
infozip('linux-infozip.zip', lin)
infozip('encrypted.zip', ['비밀/급여 명세서.xlsx', '비밀/인사 평가.hwp'], password='암호1234')

# hostile paths
host = [(u8('../../밖으로/나감.txt'), 0x800, '밖으로/나감.txt'), (u8('/절대/경로.txt'), 0x800, '절대/경로.txt'),
        (u8('C:\\윈도우\\경로.txt'), 0x800, '윈도우/경로.txt'), (u8('질문?별표*.txt'), 0x800, '질문？별표＊.txt'),
        (u8('CON.txt'), 0x800, '_CON.txt'), (u8('끝에 점.'), 0x800, '끝에 점'), (nfd('한글.txt'), 0x800, '한글.txt'),
        (u8('한글.txt'), 0x800, '한글 (2).txt'), (u8('Report.TXT'), 0, 'Report.TXT'), (u8('report.txt'), 0, 'report (2).txt'),
        (u8('../'), 0x800, '-')]
build('hostile.zip', [(nb, b'' if n == '-' else doc[:100], fl, b'', b'', 0x20) for nb, fl, n in host], 0x0314)
expect('hostile.zip', [n for _, _, n in host])

# mixed
mix = [(nfd('맥에서/사진.jpg'), 0, '맥에서/사진.jpg'), (cp('윈도우에서/문서.hwp'), 0, '윈도우에서/문서.hwp'),
       (u8('제대로/표.xlsx'), 0x800, '제대로/표.xlsx'), (b'readme.txt', 0, 'readme.txt')]
build('mixed.zip', [(nb, doc, f, b'', b'', F) for nb, f, _ in mix], 0x0314)
expect('mixed.zip', [n for _, _, n in mix])

# emoji and characters CP949 lacks
emo = ['여행 🍊 사진.jpg', '견적서—최종 ✔.xlsx', '①번 안건.txt', '뷁.txt']
build('emoji.zip', [(u8(n), doc, 0x800, b'', b'', F) for n in emo], 0x0314)
expect('emoji.zip', emo)

with open(os.path.join(out, 'expected.tsv'), 'w') as t:
    t.write('# file\tindex\tintended name (- = dropped)\n')
    for f, i, n in expected:
        t.write(f'{f}\t{i}\t{n}\n')
print(f'{len(set(f for f, _, _ in expected))} zipfix fixtures, {len(expected)} entries -> {out}')
