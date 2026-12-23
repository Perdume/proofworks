#!/usr/bin/env python3
"""Check a printed labelprint page against the engine's layout: every line of every label
starts within 1 mm of where the engine put it, sits on its line within 1 mm, and stays
inside its cell.

  pdfcheck.py LAYOUT.json PRINT.pdf [--quiet]

LAYOUT.json is what `labelprint layout --json` prints for the same list and options (one
JSON line with every box and line, in mm from the page's top left). PRINT.pdf is the page
as Chromium prints it (Playwright page.pdf with preferCSSPageSize: the @page size, no
margin). pdfplumber reads where every glyph landed.

Each glyph goes to the label whose cell holds its centre (a glyph outside every cell
fails), then to the line of that label whose middle is nearest. For every line:
  - the glyphs spell the line's text (spaces aside),
  - the first glyph starts within 1 mm of the line's left edge,
  - the glyphs' middle lies within 1 mm of the middle of the line's band (top .. top +
    font size),
  - every glyph lies inside the cell (a glyph's box may touch the edge, 0.05 mm).
The page count and the page size must match the layout (within 1 mm), and no label may
be one the engine reported as overflowing (the e2e lists have none).

Exit 0 when all hold (one summary line), 1 with the failures listed, 2 on a usage error.
"""
import json
import sys

import pdfplumber

MM = 25.4 / 72  # mm per PDF point
TOL = 1.0       # mm: position tolerance
EDGE = 0.05     # mm: a glyph's box may touch its cell's edge


def check(layout, pdf_path):
    t = layout['template']
    fails = []
    worst = {'dx': 0.0, 'dy': 0.0, 'margin': float('inf')}
    lines_seen = glyphs_seen = 0

    def fail(msg):
        fails.append(msg)

    over = [b for b in layout['boxes'] if b['overflow']]
    if over:
        fail(f"{len(over)} labels are reported as overflowing (row {over[0]['row']} first)")
    with pdfplumber.open(pdf_path) as pdf:
        if len(pdf.pages) != layout['pages']:
            fail(f"{len(pdf.pages)} pages printed, the layout has {layout['pages']}")
        for pi, page in enumerate(pdf.pages[:layout['pages']]):
            w, h = float(page.width) * MM, float(page.height) * MM
            if abs(w - t['page_w']) > TOL or abs(h - t['page_h']) > TOL:
                fail(f"page {pi + 1}: {w:.2f} x {h:.2f} mm, the layout says {t['page_w']} x {t['page_h']} mm")
            lines = []
            for b in layout['boxes']:
                if b['page'] != pi:
                    continue
                for ln in b['lines']:
                    size = ln['pt'] * MM
                    y = b['y'] + ln['y']
                    lines.append({'box': b, 'text': ln['text'], 'x': b['x'] + ln['x'], 'y': y, 'size': size,
                                  'mid': y + size / 2, 'glyphs': []})
            for c in page.chars:
                if not c['text'].strip():
                    continue
                x0, x1 = float(c['x0']) * MM, float(c['x1']) * MM
                top, bottom = float(c['top']) * MM, float(c['bottom']) * MM
                cx, cy = (x0 + x1) / 2, (top + bottom) / 2
                home = [L for L in lines
                        if L['box']['x'] <= cx <= L['box']['x'] + L['box']['w'] and L['box']['y'] <= cy <= L['box']['y'] + L['box']['h']]
                if not home:
                    fail(f"page {pi + 1}: glyph {c['text']!r} at ({x0:.2f}, {top:.2f}) mm lies outside every label")
                    continue
                min(home, key=lambda L: abs(L['mid'] - cy))['glyphs'].append((x0, x1, top, bottom, c['text']))
            for L in lines:
                b = L['box']
                where = f"page {pi + 1}, row {b['row']}, line {L['text']!r}"
                gs = sorted(L['glyphs'])
                got = ''.join(g[4] for g in gs).replace(' ', '')
                want = ''.join(L['text'].split())
                if got != want:
                    fail(f"{where}: the PDF has {got!r} there")
                    continue
                if not gs:
                    continue
                lines_seen += 1
                glyphs_seen += len(gs)
                dx = gs[0][0] - L['x']
                dy = (min(g[2] for g in gs) + max(g[3] for g in gs)) / 2 - L['mid']
                worst['dx'] = max(worst['dx'], abs(dx))
                worst['dy'] = max(worst['dy'], abs(dy))
                if abs(dx) > TOL:
                    fail(f"{where}: starts {dx:+.2f} mm from where the engine put it")
                if abs(dy) > TOL:
                    fail(f"{where}: sits {dy:+.2f} mm off its line")
                for x0, x1, top, bottom, ch in gs:
                    m = min(x0 - b['x'], b['x'] + b['w'] - x1, top - b['y'], b['y'] + b['h'] - bottom)
                    worst['margin'] = min(worst['margin'], m)
                    if m < -EDGE:
                        fail(f"{where}: glyph {ch!r} sticks {-m:.2f} mm out of its cell")
    return fails, lines_seen, glyphs_seen, worst


def main():
    args = [a for a in sys.argv[1:] if a != '--quiet']
    if len(args) != 2:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    with open(args[0], encoding='utf-8') as f:
        layout = json.loads(f.read())
    fails, lines, glyphs, worst = check(layout, args[1])
    name = layout['template']['id']
    if fails:
        for msg in fails[:30]:
            print(f"pdfcheck {name}: {msg}")
        if len(fails) > 30:
            print(f"pdfcheck {name}: ... {len(fails) - 30} more")
        sys.exit(1)
    if lines == 0:
        print(f"pdfcheck {name}: no text found in the PDF")
        sys.exit(1)
    if '--quiet' not in sys.argv:
        print(f"pdfcheck {name}: {layout['pages']} pages, {len(layout['boxes'])} labels, {lines} lines, {glyphs} glyphs where the "
              f"engine put them (start within {worst['dx']:.2f} mm, line within {worst['dy']:.2f} mm, "
              f"every glyph inside its cell, closest {worst['margin']:.2f} mm from an edge)")


main()
