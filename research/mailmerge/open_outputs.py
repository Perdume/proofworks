#!/usr/bin/env python3
"""verify-full oracle: the files mailmerge writes, opened by other programs.

For every fixture scenario (crates/mailmerge/tests/data/<scenario>), with the scenario's
options, the mailmerge CLI writes the .xlsx and the CSV; then

  - openpyxl reads the "문구" sheet of the .xlsx: one row per person in expect.tsv order;
    "문구" equals the expected text, "받는 사람" the expected recipient, and for texts
    "바이트" is a number cell equal to the expected byte count and "종류" the SMS/LMS
    label; every other cell is a text cell; the header row is frozen and filtered;
  - LibreOffice (headless) converts the .xlsx to CSV as shown on screen: the "문구" and
    "받는 사람" columns equal expect.tsv character for character;
  - Python's csv module reads the CSV (utf-8-sig, CRLF): the same columns again;
  - every text message's byte count is what Python's cp949 codec gives (CP949 holds all
    its characters) or, for messages with characters it lacks, the plain "ASCII 1, else 2".

  open_outputs.py <mailmerge binary> <fixtures dir> <work dir>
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
checked = {'xlsx_openpyxl': 0, 'xlsx_libreoffice': 0, 'csv': 0, 'messages': 0}
KIND = {'sms': '단문(SMS)', 'lms': '장문(LMS)', 'too-long': '너무 긺'}


def fail(msg):
    sys.exit(f'mailmerge oracle: {msg}')


def unescape(s):
    out, it = [], iter(s)
    for c in it:
        if c != '\\':
            out.append(c)
            continue
        n = next(it, '\\')
        out.append({'n': '\n', 't': '\t'}.get(n, n))
    return ''.join(out)


def expected(d):
    with open(os.path.join(d, 'expect.tsv'), encoding='utf-8') as f:
        lines = f.read().rstrip('\n').split('\n')[1:]
    rows = []
    for line in lines:
        ln, to, kind, nbytes, rules, text = line.split('\t')
        rows.append({'line': int(ln), 'to': unescape(to), 'kind': kind, 'bytes': int(nbytes), 'text': unescape(text)})
    return rows


def column(grid, name):
    if name not in grid[0]:
        fail(f'no column {name} in {grid[0]}')
    c = grid[0].index(name)
    return [r[c] if c < len(r) else '' for r in grid[1:]]


def same(scenario, what, got, want):
    if got != want:
        for i, (a, b) in enumerate(zip(got, want)):
            if a != b:
                fail(f'{scenario}: {what} row {i + 2} is {a!r}, want {b!r}')
        fail(f'{scenario}: {what} has {len(got)} rows, want {len(want)}')


for scenario in sorted(os.listdir(fixtures)):
    d = os.path.join(fixtures, scenario)
    if not os.path.isfile(os.path.join(d, 'expect.tsv')):
        continue
    src = os.path.join(d, 'in', os.listdir(os.path.join(d, 'in'))[0])
    opts = json.load(open(os.path.join(d, 'opts.json'), encoding='utf-8'))
    sms = opts.get('channel', 'sms') == 'sms'
    want = expected(d)
    texts, tos = [w['text'] for w in want], [w['to'] for w in want]
    outs = {}
    for target in ('xlsx', 'csv'):
        out = os.path.join(work, f'{scenario}.{target}')
        r = subprocess.run([cli, 'make', '--opts', json.dumps(dict(opts, target=target), ensure_ascii=False), '-o', out, src],
                           capture_output=True)
        if r.returncode != 0:
            fail(f'{scenario} {target}: exit {r.returncode}: {r.stderr.decode()}')
        outs[target] = out

    # openpyxl: cells and their types
    wb = openpyxl.load_workbook(outs['xlsx'])
    ws = wb['문구']
    grid = [[c.value for c in row] for row in ws.iter_rows()]
    grid = [['' if v is None else v for v in r] for r in grid]
    same(scenario, 'openpyxl 문구', column(grid, '문구'), texts)
    same(scenario, 'openpyxl 받는 사람', column(grid, '받는 사람'), tos)
    if sms:
        same(scenario, 'openpyxl 바이트', column(grid, '바이트'), [w['bytes'] for w in want])
        same(scenario, 'openpyxl 종류', column(grid, '종류'), [KIND[w['kind']] for w in want])
    numbers = {grid[0].index('바이트')} if sms else set()
    for i, row in enumerate(grid[1:], start=2):
        for c, v in enumerate(row):
            if v != '' and (c in numbers) != isinstance(v, (int, float)):
                fail(f'{scenario}: openpyxl cell {grid[0][c]}{i} is {v!r} ({type(v).__name__})')
    if ws.freeze_panes != 'A2' or not ws.auto_filter.ref:
        fail(f'{scenario}: header row not frozen ({ws.freeze_panes}) or not filtered ({ws.auto_filter.ref})')
    checked['xlsx_openpyxl'] += 1

    # LibreOffice: the sheet as shown, tab separated, UTF-8
    if soffice:
        lo = os.path.join(work, 'lo-' + scenario)
        os.makedirs(lo, exist_ok=True)
        r = subprocess.run([soffice, '--headless', '--norestore', f'-env:UserInstallation=file://{work}/lo-profile',
                            '--convert-to', 'csv:Text - txt - csv (StarCalc):9,34,76,1,,0,false,true,false,false',
                            '--outdir', lo, outs['xlsx']], capture_output=True, timeout=180)
        conv = os.path.join(lo, scenario + '.csv')
        if not os.path.exists(conv):
            fail(f'{scenario}: LibreOffice did not convert: {r.stderr.decode()[-400:]}')
        shown = list(csv.reader(io.StringIO(open(conv, encoding='utf-8', newline='').read()), delimiter='\t'))
        same(scenario, 'LibreOffice 문구', column(shown, '문구'), texts)
        same(scenario, 'LibreOffice 받는 사람', column(shown, '받는 사람'), tos)
        checked['xlsx_libreoffice'] += 1

    # the CSV through Python's reader
    raw = open(outs['csv'], 'rb').read()
    if not raw.startswith(b'\xef\xbb\xbf') or not raw.endswith(b'\r\n'):
        fail(f'{scenario}: the CSV is not UTF-8 with BOM and CRLF')
    rows = list(csv.reader(io.StringIO(raw.decode('utf-8-sig'), newline='')))
    same(scenario, 'csv 문구', column(rows, '문구'), texts)
    same(scenario, 'csv 받는 사람', column(rows, '받는 사람'), tos)
    checked['csv'] += 1

    # byte counts against Python's codec
    if sms:
        for w in want:
            try:
                n = len(w['text'].encode('cp949'))
            except UnicodeEncodeError:
                n = sum(1 if ord(ch) < 0x80 else 2 for ch in w['text'])
            if n != w['bytes']:
                fail(f'{scenario} line {w["line"]}: {w["bytes"]} bytes, cp949 says {n}')
    checked['messages'] += len(want)

print(f"mailmerge oracle: {checked['xlsx_openpyxl']} workbooks read by openpyxl, {checked['xlsx_libreoffice']} shown by "
      f"LibreOffice, {checked['csv']} CSVs read by Python, {checked['messages']} messages"
      + ('' if soffice else ' (LibreOffice not found: skipped)'))
