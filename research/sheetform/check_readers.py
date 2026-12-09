#!/usr/bin/env python3
"""Read sheetform's outputs with other programs and compare with the expected tables.

  .xlsx  openpyxl 3.1 (cell values; the quantity column is a number, every other cell
         text), pandas read_excel(dtype=str), and LibreOffice headless exported to CSV
         "as shown" (so 06236 and 010-... must show with their zeros)
  .csv   Python csv and pandas read_csv, decoded as the recipe says (CP949 or UTF-8 with
         BOM); characters CP949 lacks are expected as '?'

usage: check_readers.py <dump dir> <fixtures dir>     (dump: SHEETFORM_DUMP of the tests)
Exit 0 when every reader gives every cell; a missing optional reader is reported, not failed.
SHEETFORM_NO_SOFFICE=1 leaves LibreOffice out (the quick gate).
"""
import csv, io, json, os, shutil, subprocess, sys, tempfile

dump, fixtures = sys.argv[1], sys.argv[2]
fails, checked, readers = [], 0, set()


def expected(name):
    rows = [l.rstrip('\n').split('\t') for l in open(os.path.join(fixtures, 'expected', name + '.tsv'), encoding='utf-8')]
    return rows


def cp949(s):
    return s.encode('cp949', errors='replace').decode('cp949')


def compare(name, reader, got, want):
    global checked
    readers.add(reader)
    got = [[('' if v is None else str(v)) for v in r] for r in got]
    for r in got:
        while len(r) > len(want[0]) and r[-1] == '':
            r.pop()
    for r in got:
        r += [''] * (len(want[0]) - len(r))
    if got != want:
        for i, (g, w) in enumerate(zip(got, want)):
            if g != w:
                fails.append(f'{name} [{reader}] row {i}: {g} != {w}')
                return
        fails.append(f'{name} [{reader}] {len(got)} rows, expected {len(want)}')
        return
    checked += sum(len(r) for r in want)


try:
    import openpyxl
except ImportError:
    openpyxl = None
try:
    import pandas
except ImportError:
    pandas = None
soffice = None if os.environ.get('SHEETFORM_NO_SOFFICE') else (shutil.which('soffice') or shutil.which('libreoffice'))

for f in sorted(os.listdir(dump)):
    name, ext = os.path.splitext(f)
    path = os.path.join(dump, f)
    plan = json.load(open(os.path.join(fixtures, 'recipes', name + '.json'), encoding='utf-8'))
    want = expected(name)
    if ext == '.xlsx':
        if openpyxl:
            wb = openpyxl.load_workbook(path)
            ws = wb.active
            if ws.title != plan['target']['sheet']:
                fails.append(f'{name} [openpyxl] sheet {ws.title!r}')
            rows = [list(r) for r in ws.iter_rows(values_only=True)]
            qty = want[0].index('내품수량') if '내품수량' in want[0] else None
            for r in rows[1:]:
                for i, v in enumerate(r):
                    if i == qty and v is not None and not isinstance(v, (int, float)):
                        fails.append(f'{name} [openpyxl] quantity {v!r} is not a number')
                    if i != qty and v is not None and not isinstance(v, str):
                        fails.append(f'{name} [openpyxl] {v!r} in column {want[0][i]} is not text')
            compare(name, 'openpyxl', [[(int(v) if isinstance(v, float) and v.is_integer() else v) for v in r] for r in rows], want)
        if pandas:
            df = pandas.read_excel(path, dtype=str, keep_default_na=False, header=None)
            compare(name, 'pandas', df.values.tolist(), want)
        if soffice:
            with tempfile.TemporaryDirectory() as t:
                prof = 'file://' + os.path.join(t, 'profile')
                subprocess.run([soffice, f'-env:UserInstallation={prof}', '--headless', '--convert-to', 'csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,true', '--outdir', t, path],
                               check=True, capture_output=True, timeout=120)
                out = os.path.join(t, name + '.csv')
                rows = list(csv.reader(io.StringIO(open(out, encoding='utf-8-sig').read())))
                compare(name, 'LibreOffice', rows, want)
    elif ext == '.csv':
        enc = 'cp949' if plan['target']['csv'] == 'cp949' else 'utf-8-sig'
        raw = open(path, 'rb').read()
        if enc == 'cp949' and raw.startswith(b'\xef\xbb\xbf'):
            fails.append(f'{name}: CP949 file starts with a UTF-8 BOM')
        if enc == 'utf-8-sig' and not raw.startswith(b'\xef\xbb\xbf'):
            fails.append(f'{name}: UTF-8 file without a BOM')
        w = [[cp949(v) for v in r] for r in want] if enc == 'cp949' else want
        compare(name, 'python csv', list(csv.reader(io.StringIO(raw.decode(enc), newline=''))), w)
        if pandas:
            df = pandas.read_csv(path, encoding=enc, dtype=str, keep_default_na=False, header=None)
            compare(name, 'pandas', df.values.tolist(), w)

missing = [n for n, ok in [('openpyxl', openpyxl), ('pandas', pandas), ('LibreOffice', soffice or os.environ.get('SHEETFORM_NO_SOFFICE'))] if not ok]
for f in fails:
    print('MISMATCH', f)
print(f"sheetform readers: {checked:,} cells read back as expected by {', '.join(sorted(readers))}"
      + (f"; not installed: {', '.join(missing)}" if missing else '') + (f'; {len(fails)} mismatches' if fails else ''))
sys.exit(1 if fails else 0)
