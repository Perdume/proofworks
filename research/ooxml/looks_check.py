#!/usr/bin/env python3
"""Cell looks (fill, bold, text format) as openpyxl and LibreOffice read them.

usage: looks_check.py DIR   (DIR holds the parts written by `cargo run --example looks`)
"""
import os, shutil, subprocess, sys, tempfile, zipfile
import openpyxl

RGB = {0: None, 1: 'FFC6EFCE', 2: 'FFFFC7CE', 3: 'FFFFEB9C'}

def check(ws, who):
    bad = []
    for row in ws.iter_rows(min_row=2):
        fill, bold, text, value = row
        want_fill = RGB[int(fill.value)]
        got_fill = fill.fill.fgColor.rgb if fill.fill.fill_type == 'solid' else None
        for c in row:
            got = c.fill.fgColor.rgb if c.fill.fill_type == 'solid' else None
            if got != want_fill:
                bad.append(f'{who} {c.coordinate}: fill {got} want {want_fill}')
            if bool(c.font.b) != (bold.value == '1'):
                bad.append(f'{who} {c.coordinate}: bold {c.font.b}')
        if text.value == '1':
            if value.value != '007' or value.number_format != '@':
                bad.append(f'{who} {value.coordinate}: text {value.value!r} {value.number_format}')
        elif value.value != 12.5 or value.number_format != '0.0':
            bad.append(f'{who} {value.coordinate}: number {value.value!r} {value.number_format}')
    return bad

def main():
    src = sys.argv[1]
    tmp = tempfile.mkdtemp()
    x = os.path.join(tmp, 'looks.xlsx')
    with zipfile.ZipFile(x, 'w', zipfile.ZIP_DEFLATED) as z:
        for root, _, files in os.walk(src):
            for f in sorted(files):
                p = os.path.join(root, f)
                z.write(p, os.path.relpath(p, src).replace(os.sep, '/'))
    bad = check(openpyxl.load_workbook(x).active, 'openpyxl')
    if shutil.which('soffice'):
        out = os.path.join(tmp, 'lo')
        subprocess.run(['soffice', '--headless', '--norestore', '--convert-to', 'xlsx', '--outdir', out, x], check=True, capture_output=True)
        bad += check(openpyxl.load_workbook(os.path.join(out, 'looks.xlsx')).active, 'LibreOffice')
    for b in bad:
        print(b)
    print(f'looks: 16 combinations of fill, bold and text format read back by openpyxl'
          f'{" and through a LibreOffice re-save" if shutil.which("soffice") else ""}: {len(bad)} wrong')
    return 1 if bad else 0

sys.exit(main())
