#!/usr/bin/env python3
"""Open every PDF pdfmerge wrote with pypdf and poppler, and compare with
poppler's own pdfunite and pdfseparate on the same inputs.

usage: check_readers.py <dump dir> <fixtures dir>

<dump dir> comes from `PDFMERGE_DUMP=<dir> cargo test -p pdfmerge`:
manifest.tsv lists each output and its cards (fixture:page@turn, 1-based page).
For every output page, against the source page it came from:
  pypdf    page count; /Rotate = source /Rotate + turn (mod 360); media box; crop box
  poppler  pdfinfo page count, per-page size and rot (source rot + turn);
           pdftotext of the page = pdftotext of the source page
Then:
  merge-all.pdf (every page of the six readable fixtures, in order) against
  `pdfunite` of the same six files: page count and pdftotext of every page;
  separate-<fixture>-<k>.pdf against `pdfseparate <fixture>`: file count and
  pdftotext of every file.
"""
import os, re, subprocess, sys, tempfile

import logging

import pypdf

logging.getLogger('pypdf').setLevel(logging.ERROR)
dump, fixtures = sys.argv[1], sys.argv[2]
READABLE = ['lo-portrait.pdf', 'lo-landscape.pdf', 'pypdf-mixed.pdf', 'xref-stream.pdf', 'incremental.pdf', 'bad-offsets.pdf']
fails = []


def text_pages(path):
    """pdftotext of every page (form feeds split pages), whitespace folded."""
    out = subprocess.run(['pdftotext', '-q', path, '-'], capture_output=True, check=True).stdout.decode('utf-8')
    pages = out.split('\f')
    if pages and pages[-1].strip() == '':
        pages = pages[:-1]
    return [' '.join(p.split()) for p in pages]


def poppler_pages(path):
    """[(size text, rot)] per page from pdfinfo."""
    r = subprocess.run(['pdfinfo', '-f', '1', '-l', '100000', path], capture_output=True)
    if r.returncode != 0:
        raise RuntimeError(r.stderr.decode(errors='replace').strip())
    txt = r.stdout.decode()
    sizes = dict((int(n), s.strip()) for n, s in re.findall(r'^Page\s+(\d+) size:\s+(.*)$', txt, re.M))
    rots = dict((int(n), int(v)) for n, v in re.findall(r'^Page\s+(\d+) rot:\s+(-?\d+)', txt, re.M))
    n = int(re.search(r'^Pages:\s+(\d+)', txt, re.M).group(1))
    return n, [(sizes.get(i), rots.get(i)) for i in range(1, n + 1)]


def box(b):
    return tuple(round(float(v), 3) for v in b)


class Source:
    def __init__(self, name):
        path = os.path.join(fixtures, name)
        r = pypdf.PdfReader(path)
        self.pypdf = [(p.rotation % 360, box(p.mediabox), box(p.cropbox)) for p in r.pages]
        n, self.poppler = poppler_pages(path)
        self.text = text_pages(path)
        assert n == len(self.pypdf) == len(self.text), name


src = {n: Source(n) for n in READABLE}
manifest = [l.split('\t') for l in open(os.path.join(dump, 'manifest.tsv'), encoding='utf-8').read().splitlines() if l]
pages_checked = 0
for name, cards in manifest:
    path = os.path.join(dump, name)
    want = []
    for c in cards.split(','):
        f, rest = c.split(':')
        p, t = rest.split('@')
        want.append((f, int(p) - 1, int(t)))
    try:
        r = pypdf.PdfReader(path, strict=True)
        pages = r.pages
        n, pop = poppler_pages(path)
        texts = text_pages(path)
    except Exception as e:  # noqa: BLE001
        fails.append(f'{name}: does not open: {e}')
        continue
    if not (len(pages) == n == len(want)):
        fails.append(f'{name}: pages pypdf {len(pages)}, poppler {n}, expected {len(want)}')
        continue
    for i, (f, p, t) in enumerate(want):
        s = src[f]
        rot, media, crop = s.pypdf[p]
        got = pages[i]
        if got.rotation % 360 != (rot + t) % 360:
            fails.append(f'{name} page {i + 1}: pypdf rotation {got.rotation}, expected {(rot + t) % 360}')
        if box(got.mediabox) != media or box(got.cropbox) != crop:
            fails.append(f'{name} page {i + 1}: pypdf boxes {box(got.mediabox)} {box(got.cropbox)}, source {media} {crop}')
        size, prot = s.poppler[p]
        if pop[i][0] != size or pop[i][1] != (prot + t) % 360:
            fails.append(f'{name} page {i + 1}: poppler {pop[i]}, expected ({size}, {(prot + t) % 360})')
        if i >= len(texts) or texts[i] != s.text[p]:
            fails.append(f'{name} page {i + 1}: pdftotext {texts[i] if i < len(texts) else None!r}, source {s.text[p]!r}')
        pages_checked += 1

with tempfile.TemporaryDirectory() as tmp:
    unite = os.path.join(tmp, 'unite.pdf')
    subprocess.run(['pdfunite'] + [os.path.join(fixtures, f) for f in READABLE] + [unite], check=True, capture_output=True)
    a, b = text_pages(unite), text_pages(os.path.join(dump, 'merge-all.pdf'))
    if poppler_pages(unite)[0] != poppler_pages(os.path.join(dump, 'merge-all.pdf'))[0] or a != b:
        fails.append(f'merge-all.pdf differs from pdfunite: {len(b)} vs {len(a)} pages')
    separated = 0
    for f in READABLE:
        d = os.path.join(tmp, f)
        os.makedirs(d)
        subprocess.run(['pdfseparate', os.path.join(fixtures, f), os.path.join(d, '%d.pdf')], check=True, capture_output=True)
        theirs = sorted(os.listdir(d), key=lambda x: int(x.split('.')[0]))
        ours = sorted([x for x in os.listdir(dump) if x.startswith('separate-' + f[:-4] + '-')], key=lambda x: int(x.rsplit('-', 1)[1].split('.')[0]))
        if len(theirs) != len(ours):
            fails.append(f'{f}: pdfseparate wrote {len(theirs)} files, pdfmerge {len(ours)}')
            continue
        for x, y in zip(theirs, ours):
            if text_pages(os.path.join(d, x)) != text_pages(os.path.join(dump, y)) or poppler_pages(os.path.join(d, x))[0] != 1:
                fails.append(f'{f}: {y} differs from pdfseparate {x}')
            separated += 1

if fails:
    print('\n'.join(fails[:40]))
    sys.exit(f'pdfmerge readers: {len(fails)} mismatches')
print(f'readers: {len(manifest)} outputs ({pages_checked} pages) open in pypdf {pypdf.__version__} (strict) and poppler with the '
      f'expected turn, boxes, size and text of their source page; merge-all = pdfunite (18 pages, same text); '
      f'{separated} single-page splits = pdfseparate (same count, same text)')
