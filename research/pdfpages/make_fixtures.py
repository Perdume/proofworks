#!/usr/bin/env python3
"""Make the pdfpages fixtures and record what pypdf and poppler read in them.

  make_fixtures.py <out dir>          write the fixtures and the expectation files
  make_fixtures.py <out dir> --check  build them again in a temporary folder and check
                                      every oracle reading still matches (LibreOffice and
                                      reportlab output carry timestamps, so bytes are
                                      not compared)

PDF fixtures (committed under crates/pdfpages/tests/data):
  lo-portrait.pdf     LibreOffice headless (Writer, HTML import): 3 A4 pages, Korean and
                      English text, an external link and an internal link to page 1
  lo-landscape.pdf    LibreOffice: 2 A4 landscape pages, links both ways
  lo-image.pdf        LibreOffice: a page with a PNG and a JPEG at set sizes
  pypdf-mixed.pdf     pypdf: Letter, A4 landscape, /Rotate 90, a CropBox, /Rotate 270
  reportlab.pdf       reportlab (compressed): a JPEG drawn twice and a PNG on page 1, a
                      form XObject holding the JPEG drawn scaled on page 2
  xref-stream.pdf     by hand, PDF 1.5: objects in an object stream, a cross-reference
                      stream (Flate + PNG Up predictor), a two-level page tree with
                      inherited /MediaBox /Rotate /Resources
  hybrid.pdf          by hand: a classic table whose trailer has /XRefStm; the page tree
                      lives in an object stream the table leaves out
  incremental.pdf     by hand: 2 revisions, classic tables (page 2 rewritten, page 3 turned)
  incremental3-table.pdf  by hand: 3 revisions, classic tables (text changed, then a page
                      dropped from /Kids and its object freed)
  incremental3-xs.pdf by hand: 3 revisions, cross-reference streams with /Prev (text
                      changed, then a page added)
  linearized.pdf      by hand: linearized layout (first-page table at the start whose
                      /Prev is the main table at the end; a dummy `startxref 0`)
  pypdf-incremental.pdf  pypdf PdfWriter(src, incremental=True): page 1 turned, a page added
  filters.pdf         by hand: page 1's /Contents is an array of 5 streams (ASCII85 +
                      Flate chain, LZW, ASCIIHex, RunLength, Flate with PNG predictor);
                      page 2's one LZW stream with /EarlyChange 0
  named-dests.pdf     by hand: links to pages through a /Names /Dests tree, a /Dests
                      dictionary, a GoTo action with a named destination, and explicit ones
  bad-offsets.pdf     by hand: every xref offset off by 7 bytes
  encrypted.pdf       pypdf, RC4-128, user password 1234 (pypdf-mixed's pages)
  truncated.pdf       lo-portrait.pdf cut to 60 % of its bytes
  not-a-pdf.pdf       a text file

Picture fixtures for photos (Pillow): gray.jpg rgb.jpg cmyk.jpg (Adobe, inverted)
  rgb.png gray.png gray16.png palette.png, and refused: rgba.png trns.png interlaced.png

Expectation files:
  expect.tsv     one line per page of every readable PDF fixture:
                 file page rotate(pypdf) mediabox cropbox pdftotext;
                 one line per unreadable one: file - error pdfinfo's complaint
  revisions.tsv  file revision end pages(pypdf on bytes[:end])
"""
import base64, io, logging, os, subprocess, sys, tempfile, zlib

import pypdf
from PIL import Image

logging.getLogger('pypdf').setLevel(logging.ERROR)
from pypdf.generic import (DecodedStreamObject, DictionaryObject, NameObject,  # noqa: E402
                           RectangleObject)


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
LO_IMAGE = """<html><head><meta charset="utf-8"><style>@page { size: 210mm 297mm; margin: 20mm }</style></head><body>
<p>그림 문서 Pictures page</p>
<p><img src="pic.png" width="200" height="100"></p>
<p><img src="pic.jpg" width="160" height="120"></p>
</body></html>"""


def libreoffice(tmp, name, html, files=()):
    for fname, data in files:
        with open(os.path.join(tmp, fname), 'wb') as f:
            f.write(data)
    src = os.path.join(tmp, name + '.html')
    with open(src, 'w', encoding='utf-8') as f:
        f.write(html)
    subprocess.run(['soffice', '--headless', '--convert-to', 'pdf:writer_pdf_Export', '--outdir', tmp, src],
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return open(os.path.join(tmp, name + '.pdf'), 'rb').read()


# ---------------------------------------------------------------- pictures
def gradient(mode, w, h):
    im = Image.new('RGB', (w, h))
    im.putdata([((x * 255) // max(w - 1, 1), (y * 255) // max(h - 1, 1), ((x + y) * 7) % 256)
                for y in range(h) for x in range(w)])
    return im if mode == 'RGB' else im.convert(mode)


def save(im, fmt, **kw):
    b = io.BytesIO()
    im.save(b, fmt, **kw)
    return b.getvalue()


def pictures():
    p = {}
    p['gray.jpg'] = save(gradient('L', 64, 48), 'JPEG', quality=90)
    p['rgb.jpg'] = save(gradient('RGB', 80, 60), 'JPEG', quality=90)
    cm = Image.new('CMYK', (40, 30), (20, 40, 60, 10))
    p['cmyk.jpg'] = save(cm, 'JPEG', quality=95)
    p['rgb.png'] = save(gradient('RGB', 33, 21), 'PNG')
    p['gray.png'] = save(gradient('L', 17, 9), 'PNG')
    g16 = Image.new('I;16', (12, 8))
    g16.putdata([(x * 5000 + y * 300) % 65536 for y in range(8) for x in range(12)])
    p['gray16.png'] = save(g16, 'PNG')
    p['palette.png'] = save(gradient('RGB', 20, 10).convert('P', palette=Image.ADAPTIVE, colors=16), 'PNG')
    p['rgba.png'] = save(gradient('RGB', 10, 10).convert('RGBA'), 'PNG')
    t = gradient('RGB', 10, 10).convert('P', palette=Image.ADAPTIVE, colors=8)
    p['trns.png'] = save(t, 'PNG', transparency=0)
    p['interlaced.png'] = interlaced_png()
    return p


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


def pypdf_incremental(src):
    w = pypdf.PdfWriter(io.BytesIO(src), incremental=True)
    w.pages[0].rotate(90)
    p = w.add_blank_page(300, 400)
    font = DictionaryObject({NameObject('/Type'): NameObject('/Font'), NameObject('/Subtype'): NameObject('/Type1'),
                             NameObject('/BaseFont'): NameObject('/Helvetica')})
    p[NameObject('/Resources')] = DictionaryObject({NameObject('/Font'): DictionaryObject({NameObject('/F1'): w._add_object(font)})})
    p[NameObject('/Contents')] = text_stream(w, 'PYPDF added page', 20, 300)
    b = io.BytesIO()
    w.write(b)
    return b.getvalue()


# ---------------------------------------------------------------- reportlab
def reportlab_pdf(tmp, pics):
    from reportlab.lib.utils import ImageReader
    from reportlab.pdfgen import canvas
    path = os.path.join(tmp, 'rl.pdf')
    c = canvas.Canvas(path, pagesize=(595, 842), pageCompression=1, invariant=1)
    jpg = ImageReader(io.BytesIO(pics['rgb.jpg']))
    png = ImageReader(io.BytesIO(pics['rgb.png']))
    c.setFont('Helvetica', 18)
    c.drawString(72, 780, 'REPORTLAB page 1 pictures')
    c.drawImage(jpg, 72, 500, width=200, height=150)
    c.drawImage(jpg, 300, 500, width=100, height=75)
    c.drawImage(png, 72, 300, width=99, height=63)
    c.showPage()
    c.beginForm('Fm')
    c.drawImage(jpg, 0, 0, width=160, height=120)
    c.endForm()
    c.setFont('Helvetica', 18)
    c.drawString(72, 780, 'REPORTLAB page 2 form')
    c.saveState()
    c.translate(100, 400)
    c.scale(0.5, 0.5)
    c.doForm('Fm')
    c.restoreState()
    c.showPage()
    c.save()
    return open(path, 'rb').read()


# ---------------------------------------------------------------- by hand
def obj_bytes(v):
    """Python value -> PDF syntax. str = name if it starts with '/', bytes = literal string,
    tuple ('R', n) = reference, ('H', bytes) = hex string, dict, list, int, float, bool, None."""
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
    if isinstance(v, tuple) and v[0] == 'H':
        return b'<' + v[1].hex().encode() + b'>'
    if isinstance(v, list):
        return b'[' + b' '.join(obj_bytes(x) for x in v) + b']'
    if isinstance(v, dict):
        return b'<<' + b''.join(k.encode() + b' ' + obj_bytes(x) + b' ' for k, x in v.items()) + b'>>'
    raise TypeError(v)


def content(text, y=700):
    return f'BT /F1 24 Tf 72 {y} Td ({text}) Tj ET'.encode()


FONT = {'/Type': '/Font', '/Subtype': '/Type1', '/BaseFont': '/Helvetica'}


def body(objs, out, off):
    """Append objects {num: dict | (dict, stream bytes)} to out, recording offsets."""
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


def table(entries):
    """Classic table text for {num: offset or None (free)}; subsections of runs."""
    nums = sorted(entries)
    out = bytearray(b'xref\n')
    i = 0
    while i < len(nums):
        j = i
        while j + 1 < len(nums) and nums[j + 1] == nums[j] + 1:
            j += 1
        out += b'%d %d\n' % (nums[i], j - i + 1)
        for n in nums[i:j + 1]:
            o = entries[n]
            out += b'0000000000 65535 f \n' if o is None else b'%010d 00000 n \n' % o
        i = j + 1
    return bytes(out)


def classic(objs, root, version=b'1.4', shift=0):
    out = bytearray(b'%PDF-' + version + b'\n%\xe2\xe3\xcf\xd3\n')
    off = {}
    body(objs, out, off)
    size = max(objs) + 1
    x = len(out)
    ent = {0: None}
    for n in range(1, size):
        ent[n] = off[n] + shift if n in off else None
    out += table(ent)
    out += b'trailer\n' + obj_bytes({'/Size': size, '/Root': ('R', root)}) + b'\nstartxref\n%d\n%%%%EOF\n' % x
    return bytes(out), off, size, x


def append_update(base, objs, prev, size, root=1, extra_free=()):
    """An incremental update with a classic table."""
    up = bytearray(base)
    off = {}
    body(objs, up, off)
    ent = {0: None}
    ent.update(off)
    for n in extra_free:
        ent[n] = None
    x = len(up)
    up += table(ent)
    up += b'trailer\n' + obj_bytes({'/Size': size, '/Root': ('R', root), '/Prev': prev}) + b'\nstartxref\n%d\n%%%%EOF\n' % x
    return bytes(up), x


def hand_incremental():
    res = {'/Font': {'/F1': ('R', 3)}}
    objs = {1: {'/Type': '/Catalog', '/Pages': ('R', 2)},
            2: {'/Type': '/Pages', '/Kids': [('R', 4), ('R', 5), ('R', 6)], '/Count': 3},
            3: FONT}
    for i, n in enumerate((4, 5, 6)):
        objs[n] = {'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 595, 842],
                   '/Resources': res, '/Contents': ('R', 7 + i)}
        objs[7 + i] = ({}, content(f'INC page {i + 1} original'))
    base, off, size, x = classic(objs, 1)
    upd = {10: ({}, content('INC page 2 updated')),
           5: {'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 595, 842], '/Resources': res, '/Contents': ('R', 10)},
           6: {'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 595, 842], '/Resources': res, '/Contents': ('R', 9),
               '/Rotate': 180}}
    return append_update(base, upd, x, 11)[0]


def hand_incremental3_table():
    res = {'/Font': {'/F1': ('R', 3)}}
    objs = {1: {'/Type': '/Catalog', '/Pages': ('R', 2)},
            2: {'/Type': '/Pages', '/Kids': [('R', 4), ('R', 5), ('R', 6)], '/Count': 3},
            3: FONT}
    for i, n in enumerate((4, 5, 6)):
        objs[n] = {'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 595, 842],
                   '/Resources': res, '/Contents': ('R', 7 + i)}
        objs[7 + i] = ({}, content(f'T3 page {i + 1} first'))
    r1, _, _, x1 = classic(objs, 1)
    r2, x2 = append_update(r1, {7: ({}, content('T3 page 1 second'))}, x1, 10)
    r3, _ = append_update(r2, {2: {'/Type': '/Pages', '/Kids': [('R', 4), ('R', 6)], '/Count': 2}}, x2, 10,
                          extra_free=(5,))
    return r3


def png_up(rows, width):
    out, prev = bytearray(), bytes(width)
    for r in rows:
        out.append(2)
        out += bytes((r[i] - prev[i]) & 0xff for i in range(width))
        prev = r
    return bytes(out)


def objstm(inner):
    head, data = [], bytearray()
    for n in sorted(inner):
        head.append(b'%d %d' % (n, len(data)))
        data += obj_bytes(inner[n]) + b'\n'
    first = b' '.join(head) + b'\n'
    z = zlib.compress(first + bytes(data))
    return {'/Type': '/ObjStm', '/N': len(inner), '/First': len(first), '/Filter': '/FlateDecode'}, z


def xref_stream_obj(n, entries, size, extra, w=(1, 4, 2)):
    """entries: {num: ('f',) | ('n', off) | ('o', stm, idx)} -> object bytes."""
    rows = []
    idx = []
    for k in sorted(entries):
        e = entries[k]
        if e[0] == 'f':
            t, a, b = 0, 0, 65535 if k == 0 else 0
        elif e[0] == 'n':
            t, a, b = 1, e[1], 0
        else:
            t, a, b = 2, e[1], e[2]
        rows.append(t.to_bytes(w[0], 'big') + a.to_bytes(w[1], 'big') + b.to_bytes(w[2], 'big'))
        idx.append(k)
    # /Index as runs
    index = []
    i = 0
    while i < len(idx):
        j = i
        while j + 1 < len(idx) and idx[j + 1] == idx[j] + 1:
            j += 1
        index += [idx[i], j - i + 1]
        i = j + 1
    data = zlib.compress(png_up(rows, sum(w)))
    d = dict({'/Type': '/XRef', '/Size': size, '/W': list(w), '/Index': index, '/Filter': '/FlateDecode',
              '/DecodeParms': {'/Predictor': 12, '/Columns': sum(w)}, '/Length': len(data)}, **extra)
    return b'%d 0 obj\n' % n + obj_bytes(d) + b'\nstream\n' + data + b'\nendstream\nendobj\n'


def hand_xref_stream():
    """PDF 1.5: objects 1-8 in object stream 9; content streams 10-12; xref stream 13."""
    inner = {
        1: {'/Type': '/Catalog', '/Pages': ('R', 2)},
        2: {'/Type': '/Pages', '/Kids': [('R', 3), ('R', 6)], '/Count': 3,
            '/MediaBox': [0, 0, 595, 842], '/Resources': {'/Font': {'/F1': ('R', 8)}}},
        3: {'/Type': '/Pages', '/Parent': ('R', 2), '/Kids': [('R', 4), ('R', 5)], '/Count': 2, '/Rotate': 90},
        4: {'/Type': '/Page', '/Parent': ('R', 3), '/Contents': ('R', 10)},
        5: {'/Type': '/Page', '/Parent': ('R', 3), '/Contents': ('R', 11), '/Rotate': 0},
        6: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 12), '/MediaBox': [0, 0, 420, 595]},
        7: {'/Producer': b'proofworks hand-made fixture'},
        8: FONT,
    }
    d, z = objstm(inner)
    out = bytearray(b'%PDF-1.5\n%\xe2\xe3\xcf\xd3\n')
    off = {}
    body({9: (d, z)}, out, off)
    body({10: ({'/Filter': '/FlateDecode'}, zlib.compress(content('XS page 1 inherits 90'))),
          11: ({'/Filter': '/FlateDecode'}, zlib.compress(content('XS page 2 own rotate 0'))),
          12: ({'/Filter': '/FlateDecode'}, zlib.compress(content('XS page 3 A5', 500)))}, out, off)
    ent = {0: ('f',)}
    for k, n in enumerate(sorted(inner)):
        ent[n] = ('o', 9, k)
    for n in (9, 10, 11, 12):
        ent[n] = ('n', off[n])
    x = len(out)
    ent[13] = ('n', x)
    out += xref_stream_obj(13, ent, 14, {'/Root': ('R', 1), '/Info': ('R', 7)})
    out += b'startxref\n%d\n%%%%EOF\n' % x
    return bytes(out)


def hand_hybrid():
    """Classic table for 1, 6-8; pages 2-5 in object stream 9 reached via /XRefStm 10."""
    inner = {
        2: {'/Type': '/Pages', '/Kids': [('R', 3), ('R', 4), ('R', 5)], '/Count': 3, '/MediaBox': [0, 0, 500, 700],
            '/Resources': {'/Font': {'/F1': ('R', 6)}}},
        3: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 7)},
        4: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 8), '/Rotate': 90},
        5: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 11), '/CropBox': [10, 10, 490, 690]},
    }
    d, z = objstm(inner)
    out = bytearray(b'%PDF-1.5\n%\xe2\xe3\xcf\xd3\n')
    off = {}
    body({1: {'/Type': '/Catalog', '/Pages': ('R', 2)}, 6: FONT,
          7: ({}, content('HY page 1', 600)), 8: ({}, content('HY page 2 turned', 600)),
          9: (d, z), 11: ({}, content('HY page 3 cropped', 600))}, out, off)
    ent = {0: ('f',)}
    for k, n in enumerate(sorted(inner)):
        ent[n] = ('o', 9, k)
    xs = len(out)
    out += xref_stream_obj(10, ent, 12, {})
    x = len(out)
    # the compressed objects 2-5 are left out of the table (poppler lets a free entry in
    # the table hide the stream's entry; pypdf and this engine fill it in either way)
    t = {0: None, 1: off[1], 6: off[6], 7: off[7], 8: off[8], 9: off[9], 10: xs, 11: off[11]}
    out += table(t)
    out += b'trailer\n' + obj_bytes({'/Size': 12, '/Root': ('R', 1), '/XRefStm': xs}) + b'\nstartxref\n%d\n%%%%EOF\n' % x
    return bytes(out)


def hand_incremental3_xs():
    """Revision 1: xref stream. 2: page 1's text changed. 3: a page added."""
    inner = {1: {'/Type': '/Catalog', '/Pages': ('R', 2)},
             2: {'/Type': '/Pages', '/Kids': [('R', 3), ('R', 4)], '/Count': 2, '/MediaBox': [0, 0, 595, 842],
                 '/Resources': {'/Font': {'/F1': ('R', 5)}}},
             3: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 7)},
             4: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 8)},
             5: FONT}
    d, z = objstm(inner)
    out = bytearray(b'%PDF-1.5\n%\xe2\xe3\xcf\xd3\n')
    off = {}
    body({6: (d, z), 7: ({'/Filter': '/FlateDecode'}, zlib.compress(content('XS3 page 1 first'))),
          8: ({'/Filter': '/FlateDecode'}, zlib.compress(content('XS3 page 2 first')))}, out, off)
    ent = {0: ('f',)}
    for k, n in enumerate(sorted(inner)):
        ent[n] = ('o', 6, k)
    for n in (6, 7, 8):
        ent[n] = ('n', off[n])
    x1 = len(out)
    ent[9] = ('n', x1)
    out += xref_stream_obj(9, ent, 10, {'/Root': ('R', 1)})
    out += b'startxref\n%d\n%%%%EOF\n' % x1
    # revision 2: new content for page 1 (object 7 replaced)
    off = {}
    body({7: ({'/Filter': '/FlateDecode'}, zlib.compress(content('XS3 page 1 second')))}, out, off)
    x2 = len(out)
    out += xref_stream_obj(10, {7: ('n', off[7]), 10: ('n', x2)}, 11, {'/Root': ('R', 1), '/Prev': x1})
    out += b'startxref\n%d\n%%%%EOF\n' % x2
    # revision 3: a third page (new page tree root in a new object stream)
    inner3 = {2: {'/Type': '/Pages', '/Kids': [('R', 3), ('R', 4), ('R', 12)], '/Count': 3, '/MediaBox': [0, 0, 595, 842],
                  '/Resources': {'/Font': {'/F1': ('R', 5)}}},
              12: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 13), '/MediaBox': [0, 0, 300, 300]}}
    d, z = objstm(inner3)
    off = {}
    body({11: (d, z), 13: ({}, content('XS3 page 3 third', 200))}, out, off)
    x3 = len(out)
    out += xref_stream_obj(14, {2: ('o', 11, 0), 12: ('o', 11, 1), 11: ('n', off[11]), 13: ('n', off[13]),
                                14: ('n', x3)}, 15, {'/Root': ('R', 1), '/Prev': x2})
    out += b'startxref\n%d\n%%%%EOF\n' % x3
    return bytes(out)


def hand_linearized():
    """A linearized layout as Acrobat writes it: the linearization dictionary and the
    first page's objects (4-8) with their own table at the start, whose /Prev is the
    main table (objects 0-3, one subsection) at the end; the first part ends with a
    dummy `startxref 0`, the last `startxref` points at the first-page table."""
    first = {5: {'/Type': '/Catalog', '/Pages': ('R', 6)},
             6: {'/Type': '/Pages', '/Kids': [('R', 7), ('R', 1)], '/Count': 2},
             7: {'/Type': '/Page', '/Parent': ('R', 6), '/MediaBox': [0, 0, 595, 842],
                 '/Resources': {'/Font': {'/F1': ('R', 3)}}, '/Contents': ('R', 8)},
             8: ({}, content('LIN page 1'))}
    rest = {1: {'/Type': '/Page', '/Parent': ('R', 6), '/MediaBox': [0, 0, 595, 842],
                '/Resources': {'/Font': {'/F1': ('R', 3)}}, '/Contents': ('R', 2)},
            2: ({}, content('LIN page 2')),
            3: FONT}
    # passes until every number written equals the offset it names
    L = T = E = main = 0
    for _ in range(4):
        out = bytearray(b'%PDF-1.4\n%\xe2\xe3\xcf\xd3\n')
        off = {4: len(out)}
        out += b'4 0 obj\n' + obj_bytes({'/Linearized': 1, '/L': L, '/H': [0, 0], '/O': 7, '/E': E, '/N': 2,
                                         '/T': T}) + b'\nendobj\n'
        x1 = len(out)
        out += table({n: 10 ** 9 for n in range(4, 9)})  # placeholder of the right width
        out += b'trailer\n' + obj_bytes({'/Size': 9, '/Prev': main, '/Root': ('R', 5)}) + b'\nstartxref\n0\n%%EOF\n'
        body(first, out, off)
        E = len(out)
        body(rest, out, off)
        main = len(out)
        tbl = table({0: None, 1: off[1], 2: off[2], 3: off[3]})
        T = main + tbl.index(b'\n0000000000 65535 f')
        out += tbl
        out += b'trailer\n' + obj_bytes({'/Size': 4}) + b'\nstartxref\n%d\n%%%%EOF\n' % x1
        L = len(out)
        real = table({n: off[n] for n in range(4, 9)})
        out[x1:x1 + len(real)] = real
    return bytes(out)


def interlaced_png(w=10, h=10):
    """An Adam7-interlaced RGB PNG (Pillow does not write them)."""
    import struct
    px = [[((x * 25) % 256, (y * 25) % 256, 128) for x in range(w)] for y in range(h)]
    passes = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]
    raw = bytearray()
    for x0, y0, dx, dy in passes:
        for y in range(y0, h, dy):
            xs = list(range(x0, w, dx))
            if not xs:
                continue
            raw.append(0)
            for x in xs:
                raw += bytes(px[y][x])

    def chunk(t, d):
        return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 1))
            + chunk(b'IDAT', zlib.compress(bytes(raw))) + chunk(b'IEND', b''))


def a85(data):
    return base64.a85encode(data) + b'~>'


def lzw_encode(data, early=1):
    out_bits = []
    width = 9
    table = {bytes([i]): i for i in range(256)}
    nxt = 258

    def emit(code):
        out_bits.append((code, width))
    emit(256)
    w = b''
    for c in data:
        wc = w + bytes([c])
        if wc in table:
            w = wc
            continue
        emit(table[w])
        if nxt < 4096:
            table[wc] = nxt
            nxt += 1
            if nxt + early > (1 << width) and width < 12:
                width += 1
        w = bytes([c])
    if w:
        emit(table[w])
    emit(257)
    acc, n, out = 0, 0, bytearray()
    for code, wd in out_bits:
        acc = (acc << wd) | code
        n += wd
        while n >= 8:
            out.append((acc >> (n - 8)) & 0xff)
            n -= 8
    if n:
        out.append((acc << (8 - n)) & 0xff)
    return bytes(out)


def rle(data):
    out = bytearray()
    i = 0
    while i < len(data):
        j = i
        while j < len(data) and j - i < 128 and data[j] == data[i]:
            j += 1
        if j - i >= 2:
            out += bytes([257 - (j - i), data[i]])
            i = j
            continue
        j = i
        while j < len(data) and j - i < 128 and not (j + 1 < len(data) and data[j + 1] == data[j]):
            j += 1
        j = max(j, i + 1)
        out += bytes([j - i - 1]) + data[i:j]
        i = j
    return bytes(out + b'\x80')


def png_sub(data, columns):
    out = bytearray()
    for r in range(0, len(data), columns):
        row = data[r:r + columns]
        out.append(1)
        out += bytes((row[i] - (row[i - 1] if i else 0)) & 0xff for i in range(len(row)))
    return bytes(out)


def hand_filters():
    parts = [b'BT /F1 20 Tf 72 700 Td (FILTERS ascii85 flate) Tj ET',
             b'BT /F1 20 Tf 72 650 Td (FILTERS lzw) Tj ET',
             b'BT /F1 20 Tf 72 600 Td (FILTERS hex) Tj ET',
             b'BT /F1 20 Tf 72 550 Td (FILTERS runlength aaaaaaaa) Tj ET',
             b'BT /F1 20 Tf 72 500 Td (FILTERS flate predictor) Tj ET']
    s = {10: ({'/Filter': ['/ASCII85Decode', '/FlateDecode']}, a85(zlib.compress(parts[0]))),
         11: ({'/Filter': '/LZWDecode'}, lzw_encode(parts[1] * 3)),
         12: ({'/Filter': '/ASCIIHexDecode'}, parts[2].hex().encode() + b'>'),
         13: ({'/Filter': ['/RunLengthDecode']}, rle(parts[3])),
         14: ({'/Filter': '/FlateDecode', '/DecodeParms': {'/Predictor': 11, '/Columns': 8}},
              zlib.compress(png_sub(parts[4] + b' ' * (-len(parts[4]) % 8), 8))),
         15: ({'/Filter': '/LZWDecode', '/DecodeParms': {'/EarlyChange': 0}},
              lzw_encode(b'BT /F1 20 Tf 72 700 Td (FILTERS early change zero) Tj ET ' * 40, early=0))}
    objs = {1: {'/Type': '/Catalog', '/Pages': ('R', 2)},
            2: {'/Type': '/Pages', '/Kids': [('R', 3), ('R', 4)], '/Count': 2, '/MediaBox': [0, 0, 595, 842],
                '/Resources': {'/Font': {'/F1': ('R', 5)}}},
            3: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': [('R', 10), ('R', 11), ('R', 12), ('R', 13), ('R', 14)]},
            4: {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 15)},
            5: FONT}
    objs.update(s)
    return classic(objs, 1)[0]


def hand_named_dests():
    res = {'/Font': {'/F1': ('R', 4)}}
    objs = {1: {'/Type': '/Catalog', '/Pages': ('R', 2), '/Dests': ('R', 3),
                '/Names': {'/Dests': ('R', 20)}},
            2: {'/Type': '/Pages', '/Kids': [('R', 5), ('R', 6), ('R', 7)], '/Count': 3, '/MediaBox': [0, 0, 595, 842],
                '/Resources': res},
            3: {'/old3': [('R', 7), '/Fit']},
            4: FONT,
            20: {'/Kids': [('R', 21)]},
            21: {'/Limits': [b'p1', b'p3'], '/Names': [b'p1', ('R', 22), b'p3', {'/D': [('R', 7), '/XYZ', 0, 842, None]}]},
            22: [('R', 5), '/Fit']}
    annots = [
        {'/Type': '/Annot', '/Subtype': '/Link', '/Rect': [72, 690, 300, 720], '/Dest': b'p3'},
        {'/Type': '/Annot', '/Subtype': '/Link', '/Rect': [72, 640, 300, 670], '/Dest': '/old3'},
        {'/Type': '/Annot', '/Subtype': '/Link', '/Rect': [72, 590, 300, 620], '/A': {'/S': '/GoTo', '/D': b'p3'}},
        {'/Type': '/Annot', '/Subtype': '/Link', '/Rect': [72, 540, 300, 570], '/Dest': [('R', 6), '/Fit']},
    ]
    objs[5] = {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 8), '/Annots': [('R', 30 + i) for i in range(4)]}
    objs[6] = {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 9)}
    objs[7] = {'/Type': '/Page', '/Parent': ('R', 2), '/Contents': ('R', 10),
               '/Annots': [{'/Type': '/Annot', '/Subtype': '/Link', '/Rect': [72, 690, 300, 720], '/Dest': b'p1'}]}
    for i, a in enumerate(annots):
        objs[30 + i] = a
    objs[8] = ({}, content('NAMED page 1 links'))
    objs[9] = ({}, content('NAMED page 2'))
    objs[10] = ({}, content('NAMED page 3 back'))
    return classic(objs, 1)[0]


def hand_bad_offsets():
    objs = {1: {'/Type': '/Catalog', '/Pages': ('R', 2)},
            2: {'/Type': '/Pages', '/Kids': [('R', 4), ('R', 5)], '/Count': 2},
            3: FONT,
            4: {'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 612, 792],
                '/Resources': {'/Font': {'/F1': ('R', 3)}}, '/Contents': ('R', 6)},
            5: {'/Type': '/Page', '/Parent': ('R', 2), '/MediaBox': [0, 0, 612, 792],
                '/Resources': {'/Font': {'/F1': ('R', 3)}}, '/Contents': ('R', 7)},
            6: ({}, content('BAD page 1')),
            7: ({}, content('BAD page 2'))}
    return classic(objs, 1, shift=7)[0]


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


def eof_ends(data):
    """Revision ends as pypdf would cut them: after each %%EOF that a startxref chain reaches.
    Computed independently of the engine: the end of each update is the byte before the
    next update's first object, i.e. every %%EOF followed (after its line end) by more
    bytes that start a new body, plus the file end."""
    ends = []
    i = 0
    while True:
        p = data.find(b'%%EOF', i)
        if p < 0:
            break
        e = p + 5
        if data[e:e + 1] == b'\r':
            e += 1
        if data[e:e + 1] == b'\n':
            e += 1
        ends.append(e)
        i = e
    return ends


REVISIONS = {  # file: the %%EOF markers that end a revision (1-based), the rest are not revisions
    'incremental.pdf': [1, 2], 'incremental3-table.pdf': [1, 2, 3], 'incremental3-xs.pdf': [1, 2, 3],
    'linearized.pdf': [2], 'pypdf-incremental.pdf': [1, 2], 'xref-stream.pdf': [1], 'lo-portrait.pdf': [1],
}


def revision_rows(d):
    rows = []
    for name, which in REVISIONS.items():
        data = open(os.path.join(d, name), 'rb').read()
        ends = eof_ends(data)
        for k, w in enumerate(which):
            end = ends[w - 1]
            r = pypdf.PdfReader(io.BytesIO(data[:end]))
            rows.append(f'{name}\t{k + 1}\t{end}\t{len(r.pages)}')
    return rows


PDFS = ['lo-portrait.pdf', 'lo-landscape.pdf', 'lo-image.pdf', 'pypdf-mixed.pdf', 'reportlab.pdf',
        'xref-stream.pdf', 'hybrid.pdf', 'incremental.pdf', 'incremental3-table.pdf', 'incremental3-xs.pdf',
        'linearized.pdf', 'pypdf-incremental.pdf', 'filters.pdf', 'named-dests.pdf', 'bad-offsets.pdf',
        'encrypted.pdf', 'truncated.pdf', 'not-a-pdf.pdf']


def build(out):
    os.makedirs(out, exist_ok=True)
    pics = pictures()
    with tempfile.TemporaryDirectory() as tmp:
        files = {
            'lo-portrait.pdf': libreoffice(tmp, 'lo-portrait', LO_PORTRAIT),
            'lo-landscape.pdf': libreoffice(tmp, 'lo-landscape', LO_LANDSCAPE),
            'lo-image.pdf': libreoffice(tmp, 'lo-image', LO_IMAGE,
                                        [('pic.png', pics['rgb.png']), ('pic.jpg', pics['rgb.jpg'])]),
            'reportlab.pdf': reportlab_pdf(tmp, pics),
        }
    files['pypdf-mixed.pdf'] = pypdf_mixed()
    files['xref-stream.pdf'] = hand_xref_stream()
    files['hybrid.pdf'] = hand_hybrid()
    files['incremental.pdf'] = hand_incremental()
    files['incremental3-table.pdf'] = hand_incremental3_table()
    files['incremental3-xs.pdf'] = hand_incremental3_xs()
    files['linearized.pdf'] = hand_linearized()
    files['pypdf-incremental.pdf'] = pypdf_incremental(files['pypdf-mixed.pdf'])
    files['filters.pdf'] = hand_filters()
    files['named-dests.pdf'] = hand_named_dests()
    files['bad-offsets.pdf'] = hand_bad_offsets()
    files['encrypted.pdf'] = pypdf_encrypted(files['pypdf-mixed.pdf'])
    files['truncated.pdf'] = files['lo-portrait.pdf'][:len(files['lo-portrait.pdf']) * 6 // 10]
    files['not-a-pdf.pdf'] = '이것은 PDF가 아닙니다. This is a plain text file.\n'.encode()
    files.update(pics)
    for k, v in files.items():
        with open(os.path.join(out, k), 'wb') as f:
            f.write(v)
    rows = []
    for k in PDFS:
        rows += readings(out, k)
    return '\n'.join(rows) + '\n', '\n'.join(revision_rows(out)) + '\n'


def main():
    out = sys.argv[1]
    if '--check' in sys.argv:
        with tempfile.TemporaryDirectory() as tmp:
            got, got_r = build(tmp)
        bad = False
        for fname, g in (('expect.tsv', got), ('revisions.tsv', got_r)):
            want = open(os.path.join(out, fname), encoding='utf-8').read()
            if fname == 'revisions.tsv':
                # LibreOffice output length varies with its timestamp: compare page counts only
                want = '\n'.join('\t'.join(c for i, c in enumerate(l.split('\t')) if i != 2) for l in want.splitlines())
                g = '\n'.join('\t'.join(c for i, c in enumerate(l.split('\t')) if i != 2) for l in g.splitlines())
            if g != want:
                import difflib
                sys.stdout.writelines(difflib.unified_diff(want.splitlines(True), g.splitlines(True), fname, 'rebuilt'))
                bad = True
        if bad:
            sys.exit('pdfpages fixtures: a fresh build reads differently from the recorded expectations')
        print(f'pdfpages fixtures: rebuilt {len(PDFS)} PDFs (LibreOffice {lo_version()}, pypdf {pypdf.__version__}); '
              f'every pypdf/poppler reading matches expect.tsv and revisions.tsv')
        return
    text, revs = build(out)
    with open(os.path.join(out, 'expect.tsv'), 'w', encoding='utf-8') as f:
        f.write(text)
    with open(os.path.join(out, 'revisions.tsv'), 'w', encoding='utf-8') as f:
        f.write(revs)
    print(text)
    print(revs)


def lo_version():
    v = subprocess.run(['soffice', '--version'], capture_output=True).stdout.decode().split()
    return v[1] if len(v) > 1 else '?'


if __name__ == '__main__':
    main()
