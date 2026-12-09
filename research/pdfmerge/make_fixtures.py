#!/usr/bin/env python3
"""Make the pdfmerge fixtures and record what poppler and pypdf read in them.

  make_fixtures.py <out dir>          write the fixtures and expect.tsv
  make_fixtures.py <out dir> --check  build them again in a temporary folder and
                                      check every oracle reading still matches
                                      expect.tsv (LibreOffice output carries a
                                      timestamp, so bytes are not compared)

Fixtures (all small, committed under crates/pdfmerge/tests/data):
  lo-portrait.pdf    LibreOffice headless (Writer, HTML import): 3 A4 pages, Korean
                     and English text, an external link and an internal link
                     whose destination is page 1
  lo-landscape.pdf   LibreOffice: 2 A4 landscape pages, links both ways
  pypdf-mixed.pdf    pypdf 6.17: Letter, A4 landscape by MediaBox, /Rotate 90,
                     a CropBox smaller than the MediaBox, /Rotate 270
  xref-stream.pdf    by hand, PDF 1.5: every non-stream object in an object
                     stream, a cross-reference stream (Flate, PNG Up predictor),
                     a two-level page tree with inherited /MediaBox /Rotate
                     /Resources
  incremental.pdf    by hand: a classic file plus an appended update (/Prev)
                     that rewrites page 2's text and turns page 3 by 180
  bad-offsets.pdf    by hand: every xref offset off by 7 bytes (readers must
                     scan for objects)
  encrypted.pdf      pypdf, RC4-128 with an open password
  truncated.pdf      lo-portrait.pdf cut to 60 % of its bytes
  not-a-pdf.pdf      a text file with a .pdf name

expect.tsv: one line per page of every readable fixture:
  file  page  rotate(pypdf)  mediabox(pypdf)  cropbox(pypdf)  pdftotext of the page
and one line per unreadable fixture: file  -  error  pdfinfo's complaint
"""
import io, logging, os, subprocess, sys, tempfile, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
import pypdf  # noqa: E402

logging.getLogger('pypdf').setLevel(logging.ERROR)
from pypdf.generic import (ArrayObject, DecodedStreamObject, DictionaryObject, FloatObject,  # noqa: E402
                           NameObject, NumberObject, RectangleObject)


# ---------------------------------------------------------------- LibreOffice
LO_PORTRAIT = """<html><head><meta charset="utf-8"><style>@page { size: 210mm 297mm; margin: 20mm }</style></head><body>
<p><a name="top"></a>세로 문서 1쪽 Portrait one <a href="https://example.com/">external link</a></p>
<p style="page-break-before: always">세로 문서 2쪽 Portrait two</p>
<p style="page-break-before: always">세로 문서 3쪽 Portrait three <a href="#top">back to page one</a></p>
</body></html>"""
LO_LANDSCAPE = """<html><head><meta charset="utf-8"><style>@page { size: 297mm 210mm; margin: 20mm }</style></head><body>
<p><a name="top"></a>가로 문서 1쪽 Landscape one <a href="#end">to page two</a></p>
<p style="page-break-before: always"><a name="end"></a>가로 문서 2쪽 Landscape two <a href="#top">back to page one</a></p>
</body></html>"""


def libreoffice(tmp, name, html):
    src = os.path.join(tmp, name + '.html')
    with open(src, 'w', encoding='utf-8') as f:
        f.write(html)
    subprocess.run(['soffice', '--headless', '--convert-to', 'pdf:writer_pdf_Export', '--outdir', tmp, src],
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return open(os.path.join(tmp, name + '.pdf'), 'rb').read()


# ---------------------------------------------------------------- pypdf
def text_stream(writer, text, x=72, y=700):
    s = DecodedStreamObject()
    s.set_data(f'BT /F1 24 Tf {x} {y} Td ({text}) Tj ET'.encode())
    return writer._add_object(s)


def pypdf_mixed():
    w = pypdf.PdfWriter()
    font = w._add_object(DictionaryObject({NameObject('/Type'): NameObject('/Font'),
                                           NameObject('/Subtype'): NameObject('/Type1'),
                                           NameObject('/BaseFont'): NameObject('/Helvetica')}))
    pages = [('PYPDF page 1 Letter', (612, 792), 0, None),
             ('PYPDF page 2 A4 wide', (842, 595), 0, None),
             ('PYPDF page 3 turned 90', (612, 792), 90, None),
             ('PYPDF page 4 cropped', (612, 792), 0, (36, 36, 576, 756)),
             ('PYPDF page 5 turned 270', (595, 842), 270, None)]
    for text, (wd, ht), rot, crop in pages:
        p = w.add_blank_page(wd, ht)
        p[NameObject('/Resources')] = DictionaryObject({NameObject('/Font'): DictionaryObject({NameObject('/F1'): font})})
        p[NameObject('/Contents')] = text_stream(w, text, 72, ht - 120)
        if rot:
            p.rotate(rot)
        if crop:
            p.cropbox = RectangleObject(crop)
    b = io.BytesIO()
    w.write(b)
    return b.getvalue()


def pypdf_encrypted(plain):
    r = pypdf.PdfReader(io.BytesIO(plain))
    w = pypdf.PdfWriter()
    for p in r.pages:
        w.add_page(p)
    w.encrypt(user_password='1234', owner_password='owner', algorithm='RC4-128')
    b = io.BytesIO()
    w.write(b)
    return b.getvalue()


# ---------------------------------------------------------------- by hand
def obj_bytes(v):
    """Python value -> PDF syntax. str = name if it starts with '/', bytes = literal string,
    tuple ('R', n) = reference, dict, list, int, float, bool, None."""
    if v is None:
        return b'null'
    if v is True:
        return b'true'
    if v is False:
        return b'false'
    if isinstance(v, int):
        return str(v).encode()
    if isinstance(v, float):
        return (('%.4f' % v).rstrip('0').rstrip('.')).encode()
    if isinstance(v, str):
        return v.encode()
    if isinstance(v, bytes):
        return b'(' + v.replace(b'\\', b'\\\\').replace(b'(', b'\\(').replace(b')', b'\\)') + b')'
    if isinstance(v, tuple) and v[0] == 'R':
        return b'%d 0 R' % v[1]
    if isinstance(v, list):
        return b'[' + b' '.join(obj_bytes(x) for x in v) + b']'
    if isinstance(v, dict):
        return b'<<' + b''.join(k.encode() + b' ' + obj_bytes(x) + b' ' for k, x in v.items()) + b'>>'
    raise TypeError(v)


def content(text, y=700):
    return f'BT /F1 24 Tf 72 {y} Td ({text}) Tj ET'.encode()


def classic(objs, root, version=b'1.4', shift=0):
    """objs: {num: dict or (dict, stream bytes)}. Classic xref; offsets moved by `shift`."""
    out = bytearray(b'%PDF-' + version + b'\n%\xe2\xe3\xcf\xd3\n')
    off = {}
    for n in sorted(objs):
        off[n] = len(out)
        out += b'%d 0 obj\n' % n
        o = objs[n]
        if isinstance(o, tuple):
            d, data = o
            d = dict(d, **{'/Length': len(data)})
            out += obj_bytes(d) + b'\nstream\n' + data + b'\nendstream'
        else:
            out += obj_bytes(o)
        out += b'\nendobj\n'
    size = max(objs) + 1
    x = len(out)
    out += b'xref\n0 %d\n0000000000 65535 f \n' % size
    for n in range(1, size):
        out += (b'%010d 00000 n \n' % (off[n] + shift)) if n in off else b'0000000000 65535 f \n'
    out += b'trailer\n' + obj_bytes({'/Size': size, '/Root': ('R', root)}) + b'\nstartxref\n%d\n%%%%EOF\n' % x
    return bytes(out), off, size, x


def hand_incremental():
    font = {'/Type': '/Font', '/Subtype': '/Type1', '/BaseFont': '/Helvetica'}
    res = {'/Font': {'/F1': ('R', 3)}}
    objs = {1: {'/Type': '/Catalog', '/Pages': ('R', 2)},
            2: {'/Type': '/Pages', '/Kids': [('R', 4), ('R', 5), ('R', 6)], '/Count': 3},
            3: font}
    for i, n in enumerate((4, 5, 6)):
        objs[n] = {'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 595, 842],
                   '/Resources': res, '/Contents': ('R', 7 + i)}
        objs[7 + i] = ({}, content(f'INC page {i + 1} original'))
    base, off, size, x = classic(objs, 1)
    # update: page 2 gets new contents (obj 10), page 3 (obj 6) gets /Rotate 180
    up = bytearray(base)
    noff = {}
    noff[10] = len(up)
    data = content('INC page 2 updated')
    up += b'10 0 obj\n' + obj_bytes({'/Length': len(data)}) + b'\nstream\n' + data + b'\nendstream\nendobj\n'
    noff[5] = len(up)
    up += b'5 0 obj\n' + obj_bytes({'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 595, 842],
                                    '/Resources': res, '/Contents': ('R', 10)}) + b'\nendobj\n'
    noff[6] = len(up)
    up += b'6 0 obj\n' + obj_bytes({'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 595, 842],
                                    '/Resources': res, '/Contents': ('R', 9), '/Rotate': 180}) + b'\nendobj\n'
    nx = len(up)
    up += b'xref\n0 1\n0000000000 65535 f \n5 2\n'
    up += b'%010d 00000 n \n%010d 00000 n \n' % (noff[5], noff[6])
    up += b'10 1\n%010d 00000 n \n' % noff[10]
    up += b'trailer\n' + obj_bytes({'/Size': 11, '/Root': ('R', 1), '/Prev': x}) + b'\nstartxref\n%d\n%%%%EOF\n' % nx
    return bytes(up)


def hand_bad_offsets():
    font = {'/Type': '/Font', '/Subtype': '/Type1', '/BaseFont': '/Helvetica'}
    objs = {1: {'/Type': '/Catalog', '/Pages': ('R', 2)},
            2: {'/Type': '/Pages', '/Kids': [('R', 4), ('R', 5)], '/Count': 2},
            3: font,
            4: {'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 612, 792],
                '/Resources': {'/Font': {'/F1': ('R', 3)}}, '/Contents': ('R', 6)},
            5: {'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 612, 792],
                '/Resources': {'/Font': {'/F1': ('R', 3)}}, '/Contents': ('R', 7)},
            6: ({}, content('BAD page 1')),
            7: ({}, content('BAD page 2'))}
    return classic(objs, 1, shift=7)[0]


def png_up(rows, width):
    """PNG predictor 12 (Up) on fixed-width rows, as xref streams use."""
    out, prev = bytearray(), bytes(width)
    for r in rows:
        out.append(2)
        out += bytes((r[i] - prev[i]) & 0xff for i in range(width))
        prev = r
    return bytes(out)


def hand_xref_stream():
    """PDF 1.5: objects 1-8 live in object stream 9; content streams 10-12; xref stream 13."""
    font = {'/Type': '/Font', '/Subtype': '/Type1', '/BaseFont': '/Helvetica'}
    inner = {
        1: {'/Type': '/Catalog', '/Pages': ('R', 2)},
        2: {'/Type': '/Pages', '/Kids': [('R', 3), ('R', 6)], '/Count': 3,
            '/MediaBox': [0, 0, 595, 842], '/Resources': {'/Font': {'/F1': ('R', 8)}}},
        3: {'/Type': '/Pages', '/Parent': ('R', 2), '/Kids': [('R', 4), ('R', 5)], '/Count': 2, '/Rotate': 90},
        4: {'/Type': '/Page', '/Parent': ('R', 3), '/Contents': ('R', 10)},
        5: {'/Type': '/Page', '/Parent': ('R', 3), '/Contents': ('R', 11), '/Rotate': 0},
        6: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 12), '/MediaBox': [0, 0, 420, 595]},
        7: {'/Producer': b'proofworks hand-made fixture'},
        8: font,
    }
    head, body = [], bytearray()
    for n in sorted(inner):
        head.append(b'%d %d' % (n, len(body)))
        body += obj_bytes(inner[n]) + b'\n'
    first = b' '.join(head) + b'\n'
    objstm = zlib.compress(first + bytes(body))
    out = bytearray(b'%PDF-1.5\n%\xe2\xe3\xcf\xd3\n')
    off = {}
    off[9] = len(out)
    out += b'9 0 obj\n' + obj_bytes({'/Type': '/ObjStm', '/N': len(inner), '/First': len(first),
                                     '/Filter': '/FlateDecode', '/Length': len(objstm)}) + b'\nstream\n' + objstm + b'\nendstream\nendobj\n'
    for i, (n, t) in enumerate([(10, 'XS page 1 inherits 90'), (11, 'XS page 2 own rotate 0'), (12, 'XS page 3 A5')]):
        off[n] = len(out)
        d = zlib.compress(content(t, 500 if n == 12 else 700))
        out += b'%d 0 obj\n' % n + obj_bytes({'/Filter': '/FlateDecode', '/Length': len(d)}) + b'\nstream\n' + d + b'\nendstream\nendobj\n'
    off[13] = len(out)
    rows = [bytes([0, 0, 0, 0xff, 0xff])]  # type 0, next free 0, gen 65535
    for n in range(1, 14):
        if n in inner:
            idx = sorted(inner).index(n)
            rows.append(bytes([2, 0, 9, 0, idx]))
        else:
            o = off[n]
            rows.append(bytes([1, o >> 8, o & 0xff, 0, 0]))
    data = zlib.compress(png_up(rows, 5))
    out += b'13 0 obj\n' + obj_bytes({'/Type': '/XRef', '/Size': 14, '/W': [1, 2, 2], '/Root': ('R', 1), '/Info': ('R', 7),
                                      '/Filter': '/FlateDecode', '/DecodeParms': {'/Predictor': 12, '/Columns': 5},
                                      '/Length': len(data)}) + b'\nstream\n' + data + b'\nendstream\nendobj\n'
    out += b'startxref\n%d\n%%%%EOF\n' % off[13]
    return bytes(out)


# ---------------------------------------------------------------- readings
def pdftotext_pages(path, n):
    return [subprocess.run(['pdftotext', '-q', '-f', str(i), '-l', str(i), '-layout', path, '-'],
                           capture_output=True, check=True).stdout.decode('utf-8') for i in range(1, n + 1)]


def box(b):
    return ' '.join(('%.3f' % float(v)).rstrip('0').rstrip('.') for v in b)


def readings(d, name):
    path = os.path.join(d, name)
    try:
        r = pypdf.PdfReader(path)
        if r.is_encrypted:
            raise ValueError('encrypted')
        pages = r.pages
        n = len(pages)
    except Exception as e:  # noqa: BLE001
        info = subprocess.run(['pdfinfo', path], capture_output=True)
        why = 'encrypted' if 'encrypted' in str(e).lower() else 'unreadable'
        msg = (info.stderr.decode(errors='replace').strip().splitlines() or ['ok'])[-1]
        if why == 'encrypted':
            msg = 'Encrypted: yes' if b'Encrypted:      yes' in info.stdout else msg
        return [f'{name}\t-\t{why}\t{msg}']
    texts = pdftotext_pages(path, n)
    rows = []
    for i, p in enumerate(pages):
        t = ' '.join(texts[i].split())
        rows.append(f'{name}\t{i + 1}\t{p.rotation % 360}\t{box(p.mediabox)}\t{box(p.cropbox)}\t{t}')
    return rows


FIXTURES = ['lo-portrait.pdf', 'lo-landscape.pdf', 'pypdf-mixed.pdf', 'xref-stream.pdf', 'incremental.pdf',
            'bad-offsets.pdf', 'encrypted.pdf', 'truncated.pdf', 'not-a-pdf.pdf']


def build(out):
    os.makedirs(out, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        files = {
            'lo-portrait.pdf': libreoffice(tmp, 'lo-portrait', LO_PORTRAIT),
            'lo-landscape.pdf': libreoffice(tmp, 'lo-landscape', LO_LANDSCAPE),
        }
    files['pypdf-mixed.pdf'] = pypdf_mixed()
    files['xref-stream.pdf'] = hand_xref_stream()
    files['incremental.pdf'] = hand_incremental()
    files['bad-offsets.pdf'] = hand_bad_offsets()
    files['encrypted.pdf'] = pypdf_encrypted(files['pypdf-mixed.pdf'])
    files['truncated.pdf'] = files['lo-portrait.pdf'][:len(files['lo-portrait.pdf']) * 6 // 10]
    files['not-a-pdf.pdf'] = '이것은 PDF가 아닙니다. This is a plain text file.\n'.encode()
    for k, v in files.items():
        with open(os.path.join(out, k), 'wb') as f:
            f.write(v)
    rows = []
    for k in FIXTURES:
        rows += readings(out, k)
    return '\n'.join(rows) + '\n'


def main():
    out = sys.argv[1]
    if '--check' in sys.argv:
        with tempfile.TemporaryDirectory() as tmp:
            got = build(tmp)
        want = open(os.path.join(out, 'expect.tsv'), encoding='utf-8').read()
        if got != want:
            import difflib
            sys.stdout.writelines(difflib.unified_diff(want.splitlines(True), got.splitlines(True), 'expect.tsv', 'rebuilt'))
            sys.exit('pdfmerge fixtures: a fresh build reads differently from expect.tsv')
        print(f'pdfmerge fixtures: rebuilt {len(FIXTURES)} fixtures (LibreOffice {lo_version()}, pypdf {pypdf.__version__}); '
              f'every pypdf/poppler reading matches expect.tsv')
        return
    text = build(out)
    with open(os.path.join(out, 'expect.tsv'), 'w', encoding='utf-8') as f:
        f.write(text)
    print(text)


def lo_version():
    v = subprocess.run(['soffice', '--version'], capture_output=True).stdout.decode().split()
    return v[1] if len(v) > 1 else '?'


if __name__ == '__main__':
    main()
