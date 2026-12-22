#!/usr/bin/env python3
"""verify-full oracle: the files apidata writes, opened by other programs.

For every fixture scenario (crates/apidata/tests/data/<scenario>), with the scenario's
options, the apidata CLI writes the .xlsx and the CSV; then

  - openpyxl reads the first sheet (데이터) of the .xlsx: every cell equals expect.tsv (text
    cells exactly, number cells as the same number), a column the generator calls a number
    holds number cells and every other column text cells (leading zeros, codes and long
    numbers stay text); the second sheet (정보) names every input file;
  - LibreOffice (headless) converts the .xlsx to CSV as shown on screen: every cell equals
    expect.tsv character for character (no 1.23E+15, no lost zeros, no dates);
  - Python's csv module reads the CSV (utf-8-sig): every cell equals expect.tsv.

  open_outputs.py <apidata binary> <fixtures dir> <work dir>
"""
import csv
import io
import json
import os
import re
import shutil
import subprocess
import sys

import openpyxl

cli, fixtures, work = (os.path.abspath(a) for a in sys.argv[1:4])
os.makedirs(work, exist_ok=True)
soffice = shutil.which('soffice') or shutil.which('libreoffice')
checked = {'xlsx_openpyxl': 0, 'xlsx_libreoffice': 0, 'csv': 0, 'cells': 0, 'number_cells': 0}


def fail(msg):
    sys.exit(f'apidata oracle: {msg}')


def unescape(s):
    out, i = [], 0
    while i < len(s):
        c = s[i]
        if c == '\\':
            out.append({'n': '\n', 't': '\t', 'r': '\r', '\\': '\\'}[s[i + 1]])
            i += 2
        else:
            out.append(c)
            i += 1
    return ''.join(out)


def expect_rows(d):
    with open(os.path.join(d, 'expect.tsv'), encoding='utf-8', newline='') as f:
        return [[unescape(c) for c in line.rstrip('\n').split('\t')] for line in f.read().split('\n')[:-1]]


def is_number(s):
    return re.fullmatch(r'-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?', s) is not None


def trim(rows):
    out = []
    for r in rows:
        r = list(r)
        while r and r[-1] == '':
            r.pop()
        out.append(r)
    return out


for scenario in sorted(os.listdir(fixtures)):
    d = os.path.join(fixtures, scenario)
    if not os.path.exists(os.path.join(d, 'expect.tsv')):
        continue
    want = expect_rows(d)
    meta = json.load(open(os.path.join(d, 'expect.json'), encoding='utf-8'))
    kinds = [meta['kinds'][name] for name in want[0]]
    opts = json.load(open(os.path.join(d, 'opts.json'), encoding='utf-8'))
    src = os.path.join(d, 'in')
    files = sorted(os.listdir(src))
    outs = {}
    for target in ('xlsx', 'csv'):
        o = os.path.join(work, f'{scenario}.{target}')
        r = subprocess.run([cli, 'convert', '--opts', json.dumps(dict(opts, target=target)), '-o', o] + files,
                           cwd=src, capture_output=True)
        if r.returncode not in (0, 1) or not os.path.exists(o):
            fail(f'{scenario} {target}: {r.stderr.decode()}')
        outs[target] = o

    # openpyxl
    wb = openpyxl.load_workbook(outs['xlsx'])
    ws = wb.worksheets[0]
    if ws.title != '데이터' or len(wb.worksheets) != 2 or wb.worksheets[1].title != '정보':
        fail(f'{scenario}: sheets {wb.sheetnames}')
    info = '\n'.join(str(c) for row in wb.worksheets[1].iter_rows(values_only=True) for c in row if c is not None)
    for f in files:
        if f not in info:
            fail(f'{scenario}: the 정보 sheet does not name {f}')
    got = list(ws.iter_rows(values_only=False))
    if len(got) != len(want):
        fail(f'{scenario}: openpyxl reads {len(got)} rows, want {len(want)}')
    for i, (row, w) in enumerate(zip(got, want)):
        for j, cell in enumerate(row):
            v, e = cell.value, w[j] if j < len(w) else ''
            if v is None:
                ok = e == ''
            elif isinstance(v, str):
                # a number column keeps a placeholder such as '-' (no measurement) as text
                ok = v == e and (i == 0 or kinds[j] == 'text' or not is_number(e))
            elif isinstance(v, (int, float)) and not isinstance(v, bool):
                ok = i > 0 and kinds[j] == 'number' and e != '' and float(e) == float(v)
                checked['number_cells'] += ok
            else:
                ok = False
            if not ok:
                fail(f'{scenario}: openpyxl cell {cell.coordinate} = {v!r}, want {e!r} ({kinds[j]})')
            checked['cells'] += 1
    checked['xlsx_openpyxl'] += 1

    # LibreOffice: the sheet as shown, tab separated, UTF-8
    if soffice:
        lo = os.path.join(work, 'lo-' + scenario)
        os.makedirs(lo, exist_ok=True)
        xl = outs['xlsx'] + '.xlsx'
        shutil.copy(outs['xlsx'], xl)
        r = subprocess.run([soffice, '--headless', '--norestore', f'-env:UserInstallation=file://{work}/lo-profile',
                            '--convert-to', 'csv:Text - txt - csv (StarCalc):9,34,76,1,,0,false,true,false,false',
                            '--outdir', lo, xl], capture_output=True, timeout=180)
        conv = os.path.join(lo, os.path.basename(xl)[:-5] + '.csv')
        if not os.path.exists(conv):
            fail(f'{scenario}: LibreOffice did not convert: {r.stderr.decode()[-400:]}')
        shown = list(csv.reader(io.StringIO(open(conv, encoding='utf-8', newline='').read()), delimiter='\t'))
        # LibreOffice writes a line break inside a cell as LF
        expect_shown = [[c.replace('\r\n', '\n') for c in r] for r in want]
        if trim(shown) != trim(expect_shown):
            for i, (a, b) in enumerate(zip(trim(shown), trim(expect_shown))):
                if a != b:
                    fail(f'{scenario}: LibreOffice shows row {i + 1} as {a}, want {b}')
            fail(f'{scenario}: LibreOffice shows {len(shown)} rows, want {len(want)}')
        checked['xlsx_libreoffice'] += 1

    # the CSV through Python's reader
    raw = open(outs['csv'], 'rb').read()
    if not raw.startswith(b'\xef\xbb\xbf'):
        fail(f'{scenario}: the CSV has no byte order mark')
    rows = list(csv.reader(io.StringIO(raw.decode('utf-8-sig'), newline='')))
    if rows != want:
        for i, (a, b) in enumerate(zip(rows, want)):
            if a != b:
                fail(f'{scenario}: CSV row {i + 1} reads {a}, want {b}')
        fail(f'{scenario}: CSV has {len(rows)} rows, want {len(want)}')
    checked['csv'] += 1

print('apidata oracle: ' + ', '.join(f'{k} {v}' for k, v in checked.items())
      + ('' if soffice else ' (LibreOffice not found: skipped)'))
