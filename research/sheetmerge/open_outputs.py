#!/usr/bin/env python3
"""verify-full oracle: the files sheetmerge writes, opened by other programs.

For every fixture scenario (crates/sheetmerge/tests/data/<scenario>), with the scenario's
options, the sheetmerge CLI writes the .xlsx and both CSVs; then

  - openpyxl reads sheet 1 of the .xlsx: every cell equals expect.tsv (text cells exactly,
    number cells as the same number), and leading-zero and 16-digit codes are text cells;
  - LibreOffice (headless) converts the .xlsx to CSV as shown on screen: every cell equals
    expect.tsv character for character (no 1.23E+15, no lost zeros, no dates);
  - Python's csv module reads the Excel CSV (utf-8-sig) and the legacy CSV (cp949): every
    cell equals expect.tsv (legacy: up to the characters CP949 cannot hold).

  open_outputs.py <sheetmerge binary> <fixtures dir> <work dir>
"""
import csv
import io
import json
import os
import shutil
import subprocess
import sys

import openpyxl

cli, fixtures, work = (os.path.abspath(a) for a in sys.argv[1:4])
os.makedirs(work, exist_ok=True)
soffice = shutil.which('soffice') or shutil.which('libreoffice')
checked = {'xlsx_openpyxl': 0, 'xlsx_libreoffice': 0, 'excel_csv': 0, 'legacy_csv': 0, 'cells': 0}


def fail(msg):
    sys.exit(f'sheetmerge oracle: {msg}')


def expect_rows(d):
    with open(os.path.join(d, 'expect.tsv'), encoding='utf-8') as f:
        return [line.rstrip('\n').split('\t') for line in f]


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
    opts = json.load(open(os.path.join(d, 'opts.json'), encoding='utf-8'))
    files = sorted(os.listdir(os.path.join(d, 'in')))
    paths = [os.path.join(d, 'in', f) for f in files]
    outs = {}
    for target in ('xlsx', 'excel-csv', 'legacy-csv'):
        o = os.path.join(work, f'{scenario}.{target}')
        r = subprocess.run([cli, 'merge', '--opts', json.dumps(dict(opts, target=target)), '-o', o] + paths,
                           capture_output=True)
        if r.returncode not in (0, 1):
            fail(f'{scenario} {target}: {r.stderr.decode()}')
        outs[target] = o

    # openpyxl
    xl = outs['xlsx'] + '.xlsx'
    shutil.copy(outs['xlsx'], xl)
    wb = openpyxl.load_workbook(xl)
    ws = wb.worksheets[0]
    if ws.title != '합친 표':
        fail(f'{scenario}: first sheet {ws.title}')
    got = []
    for row in ws.iter_rows(values_only=False):
        got.append(row)
    if len(got) != len(want):
        fail(f'{scenario}: openpyxl reads {len(got)} rows, want {len(want)}')
    for i, (row, w) in enumerate(zip(got, want)):
        w = w + [''] * (len(row) - len(w))
        for j, cell in enumerate(row):
            v, e = cell.value, w[j] if j < len(w) else ''
            if v is None:
                ok = e == ''
            elif isinstance(v, str):
                ok = v == e
            elif isinstance(v, (int, float)) and not isinstance(v, bool):
                padded = len(e.lstrip('-')) > 1 and e.lstrip('-')[0] == '0' and e.lstrip('-')[1].isdigit()
                ok = e != '' and not padded and float(e) == float(v)
            else:
                ok = False
            if not ok:
                fail(f'{scenario}: openpyxl cell {cell.coordinate} = {v!r}, want {e!r}')
            # codes stay text
            if e and e.isdigit() and (len(e) > 15 or (len(e) > 1 and e[0] == '0')) and not isinstance(v, str):
                fail(f'{scenario}: code {e} in {cell.coordinate} is not a text cell')
            checked['cells'] += 1
    checked['xlsx_openpyxl'] += 1

    # LibreOffice: the sheet as shown, tab separated, UTF-8
    if soffice:
        lo = os.path.join(work, 'lo-' + scenario)
        os.makedirs(lo, exist_ok=True)
        r = subprocess.run([soffice, '--headless', '--norestore', f'-env:UserInstallation=file://{work}/lo-profile',
                            '--convert-to', 'csv:Text - txt - csv (StarCalc):9,34,76,1,,0,false,true,false,false',
                            '--outdir', lo, xl], capture_output=True, timeout=180)
        conv = os.path.join(lo, os.path.basename(xl)[:-5] + '.csv')
        if not os.path.exists(conv):
            fail(f'{scenario}: LibreOffice did not convert: {r.stderr.decode()[-400:]}')
        shown = list(csv.reader(io.StringIO(open(conv, encoding='utf-8').read()), delimiter='\t'))
        if trim(shown) != trim(want):
            for i, (a, b) in enumerate(zip(trim(shown), trim(want))):
                if a != b:
                    fail(f'{scenario}: LibreOffice shows row {i + 1} as {a}, want {b}')
            fail(f'{scenario}: LibreOffice shows {len(shown)} rows, want {len(want)}')
        checked['xlsx_libreoffice'] += 1

    # CSVs through Python's reader
    rows = list(csv.reader(io.StringIO(open(outs['excel-csv'], encoding='utf-8-sig', newline='').read())))
    if rows != want:
        fail(f'{scenario}: Excel CSV reads back differently')
    checked['excel_csv'] += 1
    raw = open(outs['legacy-csv'], 'rb').read()
    rows = list(csv.reader(io.StringIO(raw.decode('cp949'), newline='')))
    for r, w in zip(rows, want):
        for a, b in zip(r, w):
            if a != b and b.encode('cp949', 'replace').decode('cp949') == b:
                fail(f'{scenario}: legacy CSV cell {a!r}, want {b!r}')
    if len(rows) != len(want):
        fail(f'{scenario}: legacy CSV has {len(rows)} rows, want {len(want)}')
    checked['legacy_csv'] += 1

print('sheetmerge oracle: ' + ', '.join(f'{k} {v}' for k, v in checked.items())
      + ('' if soffice else ' (LibreOffice not found: skipped)'))
