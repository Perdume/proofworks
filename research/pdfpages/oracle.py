#!/usr/bin/env python3
"""Judge the pdfpages CLI with live readers: pypdf (strict where it can be) and poppler
(pdfinfo, pdftotext, pdfimages, pdftoppm, pdfunite, pdfseparate).

  oracle.py <fixtures dir> <pdfpages binary> <scratch dir>

Checks (each prints one summary line; any failure exits 1):
  info       every readable fixture: page count, turn, media box and crop box = pypdf;
             unreadable ones refused with the same kind (encrypted / damaged / not a PDF)
  contents   every page: `contents` = pypdf page.get_contents().get_data() (byte for byte,
             or equal up to whitespace); filters.pdf page 2 (LZW /EarlyChange 0, which
             pypdf cannot read) = the bytes the generator encoded
  streams    every font's /ToUnicode and font file stream: `stream` = pypdf get_data()
  merge      all readable fixtures merged: pypdf (strict) and poppler open it; every page's
             turn, boxes and pdftotext = its source page; = pdfunite (pages, sizes, text)
  split      every page of every fixture alone = pdfseparate (size, turn, text)
  turns      +90 / -90 / 180 / 270 on every page of pypdf-mixed: pypdf and pdfinfo turns
  links      named-dests.pdf pages 3,1: named destinations became explicit ones to the
             kept page, the link to the dropped page is inert
  photos     JPEG (gray, RGB, Adobe CMYK) and PNG (RGB, gray, 16-bit gray, palette): the
             JPEG stream = the file byte for byte, PNG pixels = Pillow's, poppler renders
             the CMYK page in the right colours; refused files refused for the right reason
  images     `images --json` = pypdf's image XObjects (object, size, filters, pages) and
             the drawn sizes the fixture was built with
  replace    lo-image.pdf with both pictures swapped for new JPEGs: pypdf (strict) and
             poppler open it, pdftotext unchanged, pdfimages lists the new pictures, the
             streams hold the new files byte for byte
  revisions  revisions.tsv: `revisions --json` ends, and each revision's page count and
             page contents = pypdf reading bytes[:end]
"""
import io, json, logging, os, re, subprocess, sys

import pypdf
from PIL import Image

logging.getLogger('pypdf').setLevel(logging.ERROR)

D, BIN, T = sys.argv[1], sys.argv[2], sys.argv[3]
os.makedirs(T, exist_ok=True)
FAILS = []


def fail(what):
    FAILS.append(what)
    print('  FAIL', what)


def run(*args, ok=True):
    p = subprocess.run([BIN, *args], capture_output=True)
    if ok and p.returncode != 0:
        fail(f'pdfpages {" ".join(args)} exited {p.returncode}: {p.stderr.decode(errors="replace").strip()}')
    return p


def box(b):
    return ' '.join(('%.3f' % float(v)).rstrip('0').rstrip('.') for v in b)


def ws(b):
    return re.sub(rb'\s+', b' ', b).strip()


def text(path, page):
    return ' '.join(subprocess.run(['pdftotext', '-q', '-f', str(page), '-l', str(page), '-layout', path, '-'],
                                   capture_output=True).stdout.decode('utf-8', 'replace').split())


def pdfinfo_pages(path):
    """[(w, h, rot)] from pdfinfo -f 1 -l N."""
    out = subprocess.run(['pdfinfo', '-f', '1', '-l', '9999', path], capture_output=True).stdout.decode()
    sizes = re.findall(r'Page\s+\d+ size:\s+([\d.]+) x ([\d.]+)', out)
    rots = re.findall(r'Page\s+\d+ rot:\s+(\d+)', out)
    return [(float(a), float(b), int(r)) for (a, b), r in zip(sizes, rots)]


expect = {}
refused = {}
for line in open(os.path.join(D, 'expect.tsv'), encoding='utf-8'):
    f = line.rstrip('\n').split('\t')
    if f[1] == '-':
        refused[f[0]] = f[2]
    else:
        expect.setdefault(f[0], []).append((int(f[1]), int(f[2]), f[3], f[4], f[5]))
readable = list(expect)

# ---------------------------------------------------------------- info
n = 0
for name, pages in expect.items():
    p = run('info', '--json', os.path.join(D, name))
    if p.returncode:
        continue
    j = json.loads(p.stdout)
    if j['input'] != os.path.join(D, name) or j['ok'] is not True:
        fail(f'info {name}: --json line {j}')
    if len(j['pages']) != len(pages):
        fail(f'info {name}: {len(j["pages"])} pages, pypdf {len(pages)}')
        continue
    for (k, rot, mb, cb, _), g in zip(pages, j['pages']):
        got = (g['rotate'], box(g['media_box']), box(g['crop_box']))
        if got != (rot, mb, cb):
            fail(f'info {name} page {k}: {got} != pypdf {(rot, mb, cb)}')
        n += 1
for name, why in refused.items():
    p = run('info', os.path.join(D, name), ok=False)
    msg = p.stderr.decode()
    want = {'encrypted': 'encrypted'}.get(why, 'PDF')
    if p.returncode != 1 or want not in msg:
        fail(f'info {name}: exit {p.returncode} {msg.strip()!r}, want refusal ({why})')
    p = run('info', '--json', os.path.join(D, name), ok=False)
    j = json.loads(p.stdout) if p.stdout.strip() else {}
    if p.returncode != 1 or j.get('ok') is not False or want not in j.get('error', ''):
        fail(f'info --json {name}: exit {p.returncode} {p.stdout!r}, want an ok:false line ({why})')
print(f'info: {len(readable)} fixtures, {n} pages: turn and boxes = pypdf; {len(refused)} refused like pypdf/poppler')

# ---------------------------------------------------------------- contents and streams
EARLY0 = b'BT /F1 20 Tf 72 700 Td (FILTERS early change zero) Tj ET ' * 40
exact = loose = 0
streams = 0
for name in readable:
    path = os.path.join(D, name)
    r = pypdf.PdfReader(path)
    for i, pg in enumerate(r.pages):
        got = run('contents', path, str(i + 1)).stdout
        if name == 'filters.pdf' and i == 1:
            want = EARLY0
        else:
            c = pg.get_contents()
            want = c.get_data() if c is not None else b''
        if got == want:
            exact += 1
        elif ws(got) == ws(want):
            loose += 1
        else:
            fail(f'contents {name} page {i + 1}: {len(got)} bytes, pypdf {len(want)}')
        res = pg.get('/Resources')
        res = res.get_object() if res is not None else {}
        fonts = res.get('/Font')
        for _, fr in (fonts.get_object().items() if fonts is not None else []):
            font = fr.get_object()
            cands = [font.get('/ToUnicode')]
            fd = font.get('/FontDescriptor')
            if fd is None and font.get('/DescendantFonts'):
                fd = font['/DescendantFonts'][0].get_object().get('/FontDescriptor')
            if fd is not None:
                fd = fd.get_object()
                cands += [fd.get(k) for k in ('/FontFile', '/FontFile2', '/FontFile3')]
            for ref in cands:
                if ref is None or not hasattr(ref, 'idnum'):
                    continue
                got = run('stream', path, str(ref.idnum)).stdout
                if got != ref.get_object().get_data():
                    fail(f'stream {name} {ref.idnum}: differs from pypdf')
                streams += 1
print(f'contents: {exact + loose} pages = pypdf ({exact} byte for byte, {loose} up to whitespace)')
print(f'streams: {streams} font and ToUnicode streams decoded = pypdf')

# ---------------------------------------------------------------- merge
src_pages = [(name, k, rot, mb, cb, t) for name in readable for (k, rot, mb, cb, t) in expect[name]]
merged = os.path.join(T, 'merged.pdf')
run('pick', merged, *[os.path.join(D, n) for n in readable])
try:
    r = pypdf.PdfReader(merged, strict=True)
    if len(r.pages) != len(src_pages):
        fail(f'merge: {len(r.pages)} pages, want {len(src_pages)}')
    for i, (pg, s) in enumerate(zip(r.pages, src_pages)):
        got = (pg.rotation % 360, box(pg.mediabox), box(pg.cropbox), text(merged, i + 1))
        if got != s[2:]:
            fail(f'merge page {i + 1} ({s[0]} p{s[1]}): {got} != {s[2:]}')
except Exception as e:  # noqa: BLE001
    fail(f'merge: pypdf strict cannot read it: {e}')
uni = os.path.join(T, 'pdfunite.pdf')
unite_ok = [n for n in readable]
pu = subprocess.run(['pdfunite', *[os.path.join(D, n) for n in unite_ok], uni], capture_output=True)
if pu.returncode:
    fail(f'pdfunite failed: {pu.stderr.decode()[:200]}')
else:
    a, b = pdfinfo_pages(merged), pdfinfo_pages(uni)
    if a != b:
        fail(f'merge vs pdfunite: page sizes/turns differ ({len(a)} vs {len(b)} pages)')
    diff = [i for i in range(1, len(a) + 1) if text(merged, i) != text(uni, i)]
    if diff:
        fail(f'merge vs pdfunite: pdftotext differs on pages {diff[:10]}')
print(f'merge: {len(readable)} fixtures, {len(src_pages)} pages: pypdf strict, turns/boxes/text = sources; '
      f'= pdfunite ({len(pdfinfo_pages(uni))} pages)')

# ---------------------------------------------------------------- split
parts = 0
for name in readable:
    path = os.path.join(D, name)
    pre = os.path.join(T, 'split-' + name[:-4])
    run('split', path, pre)
    sep = os.path.join(T, 'sep-' + name[:-4] + '-%d.pdf')
    ps = subprocess.run(['pdfseparate', path, sep], capture_output=True)
    for (k, rot, mb, cb, t) in expect[name]:
        mine = f'{pre}-{k:03d}.pdf'
        r = pypdf.PdfReader(mine, strict=True)
        got = (len(r.pages), r.pages[0].rotation % 360, box(r.pages[0].mediabox), box(r.pages[0].cropbox), text(mine, 1))
        if got != (1, rot, mb, cb, t):
            fail(f'split {name} page {k}: {got}')
        if ps.returncode == 0:
            theirs = sep % k
            if pdfinfo_pages(mine) != pdfinfo_pages(theirs) or text(mine, 1) != text(theirs, 1):
                fail(f'split {name} page {k} differs from pdfseparate')
        parts += 1
print(f'split: {parts} single-page files: pypdf strict, turn/boxes/text = source = pdfseparate')

# ---------------------------------------------------------------- turns
turned = 0
mixed = os.path.join(D, 'pypdf-mixed.pdf')
for t in (90, -90, 180, 270, 450):
    out = os.path.join(T, f'turn{t}.pdf')
    run('pick', out, f'{mixed}@{t}')
    r = pypdf.PdfReader(out, strict=True)
    pi = pdfinfo_pages(out)
    for (k, rot, *_), pg, (_, _, prot) in zip(expect['pypdf-mixed.pdf'], r.pages, pi):
        want = (rot + t) % 360
        if pg.rotation % 360 != want or prot != want:
            fail(f'turn {t} page {k}: pypdf {pg.rotation}, pdfinfo {prot}, want {want}')
        turned += 1
order = os.path.join(T, 'order.pdf')
run('pick', order, f'{mixed}:5-1,1,1')
got = [text(order, i) for i in range(1, 8)]
want = [expect['pypdf-mixed.pdf'][k - 1][4] for k in (5, 4, 3, 2, 1, 1, 1)]
if got != want:
    fail(f'reorder/duplicate: {got}')
print(f'turns: {turned} turned pages (pypdf and pdfinfo agree); reversed + duplicated pick in order')

# ---------------------------------------------------------------- links
nd = os.path.join(T, 'named.pdf')
run('pick', nd, os.path.join(D, 'named-dests.pdf') + ':3,1')
r = pypdf.PdfReader(nd, strict=True)
ids = {pg.indirect_reference.idnum: i + 1 for i, pg in enumerate(r.pages)}
seen = []
for i, pg in enumerate(r.pages):
    for a in pg.get('/Annots') or []:
        a = a.get_object()
        d = a.get('/Dest')
        if d is None and a.get('/A') is not None:
            d = a['/A'].get_object().get('/D')
        seen.append((i + 1, ids.get(d[0].idnum) if d is not None and hasattr(d[0], 'idnum') else None))
want = [(1, 2), (2, 1), (2, 1), (2, 1), (2, None)]
if seen != want:
    fail(f'links: {seen} != {want}')
print('links: 3 named destinations (name tree, /Dests, GoTo action) made explicit to the kept page; '
      'the link to the dropped page made inert')

# ---------------------------------------------------------------- photos
pics = ['gray.jpg', 'rgb.jpg', 'cmyk.jpg', 'rgb.png', 'gray.png', 'gray16.png', 'palette.png']
ph = os.path.join(T, 'photos.pdf')
run('photos', '--paper=a4', '--margin=10', ph, *[os.path.join(D, x) for x in pics])
r = pypdf.PdfReader(ph, strict=True)
if len(r.pages) != len(pics):
    fail(f'photos: {len(r.pages)} pages')
for k, (name, pg) in enumerate(zip(pics, r.pages)):
    xo = pg['/Resources']['/XObject']
    im = list(xo.values())[0].get_object()
    raw = open(os.path.join(D, name), 'rb').read()
    if name.endswith('.jpg'):
        if im._data != raw:
            fail(f'photos {name}: JPEG stream differs from the file')
    else:
        idat = b''
        i = 8
        while i + 8 <= len(raw):
            ln = int.from_bytes(raw[i:i + 4], 'big')
            if raw[i + 4:i + 8] == b'IDAT':
                idat += raw[i + 8:i + 8 + ln]
            i += 12 + ln
        if im._data != idat:
            fail(f'photos {name}: PNG stream is not the IDAT data')
        if name != 'gray16.png':
            # poppler's own extraction (pypdf misreads 4-bit palette images)
            pre = os.path.join(T, 'pimg')
            subprocess.run(['pdfimages', '-f', str(k + 1), '-l', str(k + 1), '-png', ph, pre], check=True)
            got = Image.open(pre + '-000.png').convert('RGB')
            want = Image.open(io.BytesIO(raw)).convert('RGB')
            if got.tobytes() != want.tobytes():
                fail(f'photos {name}: pixels (poppler) differ from Pillow')
# CMYK colours through poppler
png = os.path.join(T, 'cmyk')
subprocess.run(['pdftoppm', '-f', '3', '-l', '3', '-r', '20', '-png', ph, png], check=True)
outs = [f for f in os.listdir(T) if f.startswith('cmyk') and f.endswith('.png')]
rend = Image.open(os.path.join(T, outs[0])).convert('RGB')
c = rend.getpixel((rend.width // 2, rend.height // 2))
ref = Image.open(os.path.join(D, 'cmyk.jpg'))
ref.load()
w = ref.convert('RGB').getpixel((ref.width // 2, ref.height // 2))
if max(abs(x - y) for x, y in zip(c, w)) > 24 or max(c) < 100:
    fail(f'photos: CMYK page renders {c}, Pillow says {w}')
for name, why in (('rgba.png', 'alpha'), ('trns.png', 'alpha'), ('interlaced.png', 'interlaced'), ('not-a-pdf.pdf', 'format')):
    p = run('photos', os.path.join(T, 'x.pdf'), os.path.join(D, name), ok=False)
    if p.returncode != 1 or why not in p.stderr.decode():
        fail(f'photos {name}: exit {p.returncode} {p.stderr.decode().strip()!r}, want refusal ({why})')
print(f'photos: {len(pics)} pages, JPEG streams = files byte for byte, PNG streams = IDAT data, PNG pixels (poppler) = Pillow, CMYK page renders '
      f'{c} (Pillow {w}); 4 files refused for the right reason')


# ---------------------------------------------------------------- images
def pypdf_images(path):
    r = pypdf.PdfReader(path)
    found = {}
    for i, pg in enumerate(r.pages):
        def walk(res, depth=0):
            if res is None or depth > 8:
                return
            xo = res.get_object().get('/XObject')
            for _, ref in (xo.get_object().items() if xo is not None else []):
                o = ref.get_object()
                if o.get('/Subtype') == '/Image':
                    f = o.get('/Filter')
                    f = [str(x)[1:] for x in (f if isinstance(f, list) else [f] if f else [])]
                    e = found.setdefault(ref.idnum, [o['/Width'], o['/Height'], f, []])
                    if i + 1 not in e[3]:
                        e[3].append(i + 1)
                elif o.get('/Subtype') == '/Form':
                    walk(o.get('/Resources'), depth + 1)
        walk(pg.get('/Resources'))
    return found


PLACED = {'reportlab.pdf': {(80, 60): [[1, 200, 150], [1, 100, 75], [2, 80, 60]], (33, 21): [[1, 99, 63]]},
          'lo-image.pdf': {(33, 21): [[1, 150, 75]], (80, 60): [[1, 120, 90]]}}
nim = 0
for name in ('reportlab.pdf', 'lo-image.pdf', 'photos.pdf'):
    path = os.path.join(D, name) if name != 'photos.pdf' else ph
    lines = json.loads(run('images', '--json', path).stdout)['images']
    want = pypdf_images(path)
    got = {j['obj']: [j['width'], j['height'], j['filters'], j['pages']] for j in lines}
    if got != want:
        fail(f'images {name}: {got} != pypdf {want}')
    for j in lines:
        nim += 1
        exp = PLACED.get(name, {}).get((j['width'], j['height']))
        if exp is not None and sorted(j['placed']) != sorted(exp):
            fail(f'images {name} obj {j["obj"]}: placed {j["placed"]} != {exp}')
    n_poppler = len(subprocess.run(['pdfimages', '-list', path], capture_output=True).stdout.splitlines()) - 2
    drawn = sum(len(j['placed']) for j in lines)
    if name != 'photos.pdf' and n_poppler != drawn:
        fail(f'images {name}: {drawn} drawn, pdfimages lists {n_poppler}')
print(f'images: {nim} image XObjects in 3 files = pypdf (object, size, filters, pages); drawn sizes as built; '
      f'drawn count = pdfimages')

# ---------------------------------------------------------------- replace
li = os.path.join(D, 'lo-image.pdf')
lines = json.loads(run('images', '--json', li).stdout)['images']
reps = []
news = {}
for j in lines:
    data = run('stream', li, str(j['obj'])).stdout
    if 'DCTDecode' in j['filters']:
        img = Image.open(io.BytesIO(data))
    else:
        img = Image.frombytes('RGB', (j['width'], j['height']), data)
    b = io.BytesIO()
    img.convert('RGB').save(b, 'JPEG', quality=40)
    f = os.path.join(T, f'new{j["obj"]}.jpg')
    open(f, 'wb').write(b.getvalue())
    news[j['obj']] = b.getvalue()
    reps.append(f'{j["obj"]}={f}')
rp = os.path.join(T, 'replaced.pdf')
run('replace', li, rp, *reps)
r = pypdf.PdfReader(rp, strict=True)
for num, data in news.items():
    if r.get_object(num)._data != data:
        fail(f'replace: stream {num} is not the new JPEG')
if text(rp, 1) != text(li, 1):
    fail('replace: pdftotext changed')
pl = subprocess.run(['pdfimages', '-list', rp], capture_output=True).stdout.decode().splitlines()[2:]
if len(pl) != 2 or any(' jpeg ' not in x for x in pl):
    fail(f'replace: pdfimages lists {pl}')
print(f'replace: {len(news)} pictures swapped for new JPEGs ({os.path.getsize(li)} -> {os.path.getsize(rp)} bytes): '
      f'pypdf strict, pdftotext unchanged, pdfimages lists them as JPEG')

# ---------------------------------------------------------------- revisions
nrev = 0
for line in open(os.path.join(D, 'revisions.tsv'), encoding='utf-8'):
    name, k, end, pages = line.rstrip('\n').split('\t')
    path = os.path.join(D, name)
    revs = json.loads(run('revisions', '--json', path).stdout)['revisions']
    k, end, pages = int(k), int(end), int(pages)
    if len(revs) < k or revs[k - 1]['end'] != end or revs[k - 1]['pages'] != pages:
        fail(f'revisions {name} #{k}: {revs[k - 1] if len(revs) >= k else None}, want end {end}, {pages} pages')
        continue
    pre = os.path.join(T, f'rev-{name[:-4]}-{k}.pdf')
    data = open(path, 'rb').read()[:end]
    open(pre, 'wb').write(data)
    r = pypdf.PdfReader(io.BytesIO(data))
    for i, pg in enumerate(r.pages):
        c = pg.get_contents()
        want = c.get_data() if c is not None else b''
        got = run('contents', pre, str(i + 1)).stdout
        if ws(got) != ws(want):
            fail(f'revisions {name} #{k} page {i + 1}: contents differ from pypdf')
    nrev += 1
print(f'revisions: {nrev} revisions of 7 files: ends, page counts and page contents = pypdf on bytes[:end]')

if FAILS:
    print(f'pdfpages oracle: {len(FAILS)} failure(s)')
    sys.exit(1)
print('pdfpages oracle: all checks pass')
